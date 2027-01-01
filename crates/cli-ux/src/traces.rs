//! What a bounded search and a replay found (PDR-026): evidence of its own
//! kind, never added to the clauses an acceptance verified. That a search
//! found nothing holds for the model and its bounds; that an implementation
//! got through a trace holds for that trace.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use storage::WorkspaceError;

use crate::check_reuse::evidence_path;
use crate::gate::{sha256_file, EvidenceFile};
use crate::intent_artifacts::{version_of, Snapshot};

const EXPLORATION: &str = "intent.exploration";
const REPLAY: &str = "intent.replay";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exploration {
    pub file: String,
    pub verdict: String,
    pub counterexamples: u32,
    /// Clauses left out on purpose, to see whether the search notices.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Replay {
    pub file: String,
    pub rule: String,
    pub verdict: String,
}

/// Searches and replays a check reported.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Traces {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub explorations: Vec<Exploration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replays: Vec<Replay>,
    /// The artifacts themselves, with every step.
    pub files: Vec<EvidenceFile>,
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("?").to_string()
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// The searches and replays written into `dir` since `before`; an error when
/// one is of a version popsicle does not know.
pub fn traces_in(dir: &Path, before: &Snapshot) -> Result<Option<Traces>, String> {
    let mut out = Traces::default();
    for path in Snapshot::of(dir).written_since(before) {
        let artifact: Option<Value> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let Some(artifact) = artifact else { continue };
        let kind = text(&artifact["kind"]);
        if kind != EXPLORATION && kind != REPLAY {
            continue;
        }
        version_of(&artifact, &kind).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = text(&artifact["file"]);
        if kind == EXPLORATION {
            out.explorations.push(Exploration {
                file,
                verdict: text(&artifact["verdict"]),
                counterexamples: list(&artifact["counterexamples"]).len() as u32,
                without: list(&artifact["without"]).iter().map(text).collect(),
            });
        } else {
            out.replays
                .extend(list(&artifact["replays"]).iter().map(|r| Replay {
                    file: file.clone(),
                    rule: text(&r["rule"]),
                    verdict: text(&r["verdict"]),
                }));
        }
        let sha256 = sha256_file(&path).unwrap_or_default();
        out.files.push(EvidenceFile {
            path: path.display().to_string(),
            sha256,
        });
    }
    Ok((!out.files.is_empty()).then_some(out))
}

impl Traces {
    /// Why the check does not pass.
    ///
    /// `cli-ux/coordination#AcceptTraces`.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for e in &self.explorations {
            let why = match e.verdict.as_str() {
                "none-found" => continue,
                // Looked for on purpose: finding it shows the search works.
                "violated" if !e.without.is_empty() => continue,
                "violated" => format!("{} counterexample(s)", e.counterexamples),
                other => format!("the search ended as {other}"),
            };
            out.push(format!("{}: {why}", e.file));
        }
        for r in &self.replays {
            let why = match r.verdict.as_str() {
                "not-reproduced" => continue,
                "reproduced" => "the implementation goes wrong the same way".to_string(),
                other => format!("the replay ended as {other}"),
            };
            out.push(format!("{} {}: {why}", r.file, r.rule));
        }
        out
    }

    pub fn summary(&self) -> String {
        let clean = |n: usize, what: &str| match n {
            0 => None,
            n => Some(format!("{n} {what}")),
        };
        let parts = [
            clean(self.explorations.len(), "bounded search(es)"),
            clean(self.replays.len(), "replayed trace(s)"),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }
}

/// Searches and replays of a product's requirements, the nearest commit's
/// first, each with where it comes from.
pub fn of_product(root: &Path, state: &Path, product: &str) -> Result<Value, WorkspaceError> {
    let prefix = format!("products/{product}/");
    let judge = crate::check_reuse::Judge::open(root, state);
    let (mut searches, mut replays): (Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new());
    for (run_id, record) in crate::quality::history(root, state, |c| c.traces.is_some()) {
        let misfits = judge.misfits(&run_id, &record);
        let source = json!({
            "run_id": run_id,
            "check": record.check,
            "commit": record.commit,
            "at": storage::time::rfc3339(record.finished_at as i64),
            "current": misfits.is_empty(),
            "why": misfits.iter().map(|m| &m.text).collect::<Vec<_>>(),
            "reasons": misfits,
        });
        for file in record.traces.iter().flat_map(|t| &t.files) {
            let path = evidence_path(root, state, &run_id, &file.path);
            if sha256_file(&path).as_deref() != Some(&*file.sha256) {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap_or_default();
            let Ok(mut artifact) = serde_json::from_slice::<Value>(&bytes) else {
                continue;
            };
            let named = text(&artifact["file"]);
            let named = named
                .strip_prefix(&format!("{}/", root.display()))
                .unwrap_or(&named);
            if !named.starts_with(&prefix) {
                continue;
            }
            artifact["file"] = named.into();
            artifact["source"] = source.clone();
            artifact["check"] = record.check.clone().into();
            // One of each: later ones are of older commits. A search is about
            // the model, whoever asks; a replay about what its check ran.
            let (known, keys): (&mut Vec<Value>, &[&str]) = if artifact["kind"] == EXPLORATION {
                (&mut searches, &["file", "config", "without"])
            } else {
                (&mut replays, &["file", "binding", "without", "check"])
            };
            if !known
                .iter()
                .any(|k| keys.iter().all(|f| k[f] == artifact[f]))
            {
                known.push(artifact);
            }
        }
    }
    for s in &mut searches {
        let of: Vec<Value> = replays
            .iter()
            .filter(|r| r["file"] == s["file"] && r["without"] == s["without"])
            .map(|r| {
                let mut r = r.clone();
                r["same_model"] = (r["fingerprint"] == s["fingerprint"]).into();
                r
            })
            .collect();
        s["replayed"] = of.into();
    }
    // A replay without its search still says something.
    let alone: Vec<&Value> = replays
        .iter()
        .filter(|r| {
            !searches
                .iter()
                .any(|s| s["file"] == r["file"] && s["without"] == r["without"])
        })
        .collect();
    Ok(json!({ "searches": searches, "replays": alone }))
}

/// `popsicle product traces` in a terminal.
pub fn response_text(response: &crate::CommandResponse) -> Option<String> {
    let v: Value = serde_json::from_str(response.fields.get("traces")?).ok()?;
    v.is_object().then(|| text_of(&v))
}

fn text_of(v: &Value) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let join = |v: &Value| list(v).iter().map(text).collect::<Vec<_>>().join(", ");
    let from = |v: &Value| {
        let s = &v["source"];
        let commit: String = text(&s["commit"]).chars().take(10).collect();
        let old = if s["current"] == true {
            String::new()
        } else {
            format!("; not about what is there now: {}", join(&s["why"]))
        };
        format!("{} on {commit}{old}", text(&s["check"]))
    };
    for s in list(&v["searches"]) {
        let _ = writeln!(
            out,
            "{}: {} ({})",
            text(&s["file"]),
            text(&s["verdict"]),
            from(&s)
        );
        if let Some(reason) = s["reason"].as_str() {
            let _ = writeln!(out, "  {reason}");
        }
        for (what, key) in [
            ("left out on purpose", "without"),
            ("stopped by", "limits_hit"),
            ("faults not tried", "faults_off"),
            ("not in the model", "not_modeled"),
        ] {
            if !join(&s[key]).is_empty() {
                let _ = writeln!(out, "  {what}: {}", join(&s[key]));
            }
        }
        for c in list(&s["counterexamples"]) {
            let _ = writeln!(out, "  breaks {}", text(&c["rule"]));
            for step in list(&c["steps"]) {
                let what = step["operation"].as_str().or(step["channel"].as_str());
                let message = step["message"]["label"].as_str().unwrap_or("");
                let changes: Vec<String> = list(&step["changes"])
                    .iter()
                    .map(|c| {
                        format!(
                            "{} {} → {}",
                            text(&c["path"]),
                            text(&c["pre"]),
                            text(&c["post"])
                        )
                    })
                    .collect();
                let _ = writeln!(
                    out,
                    "    {}. {} {} {message}  {}",
                    step["n"],
                    text(&step["kind"]),
                    what.unwrap_or(""),
                    changes.join(", ")
                );
            }
            for replayed in list(&s["replayed"]) {
                let of = list(&replayed["replays"]);
                let Some(r) = of.iter().find(|r| r["rule"] == c["rule"]) else {
                    continue;
                };
                let model = if replayed["same_model"] == true {
                    ""
                } else {
                    ", of another model"
                };
                let _ = writeln!(
                    out,
                    "    on the implementation: {} ({}{model})",
                    text(&r["verdict"]),
                    from(&replayed)
                );
                if let Some(reason) = r["reason"].as_str() {
                    let _ = writeln!(out, "      {reason}");
                }
                if let Some(step) = r["violated_at"].as_u64() {
                    let _ = writeln!(out, "      broken from step {step} on");
                }
                let d = &r["first_divergence"];
                if d.is_object() {
                    let _ = writeln!(
                        out,
                        "      differs from step {}: {} is {}, not {}",
                        d["step"],
                        text(&d["path"]),
                        text(&d["observed"]),
                        text(&d["expected"])
                    );
                }
            }
        }
    }
    for r in list(&v["replays"]) {
        let _ = writeln!(out, "{}: replayed ({})", text(&r["file"]), from(&r));
        for one in list(&r["replays"]) {
            let _ = writeln!(out, "  {}: {}", text(&one["rule"]), text(&one["verdict"]));
            if let Some(reason) = one["reason"].as_str() {
                let _ = writeln!(out, "    {reason}");
            }
        }
    }
    if out.is_empty() {
        out.push_str("no search or replay was reported for this product\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exploration(verdict: &str, without: &[&str]) -> Traces {
        Traces {
            explorations: vec![Exploration {
                file: "f".into(),
                verdict: verdict.into(),
                counterexamples: 1,
                without: without.iter().map(|w| w.to_string()).collect(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn only_a_finished_search_without_findings_is_clean() {
        assert!(exploration("none-found", &[]).problems().is_empty());
        assert!(exploration("violated", &["A/x"]).problems().is_empty());
        for verdict in ["violated", "resource-exhausted", "unsupported", "new-word"] {
            assert_eq!(exploration(verdict, &[]).problems().len(), 1, "{verdict}");
        }
        // Left out or not: a search that did not finish shows nothing.
        assert_eq!(exploration("unsupported", &["A/x"]).problems().len(), 1);
        for (verdict, bad) in [("not-reproduced", 0), ("reproduced", 1), ("error", 1)] {
            let t = Traces {
                replays: vec![Replay {
                    file: "f".into(),
                    rule: "r".into(),
                    verdict: verdict.into(),
                }],
                ..Default::default()
            };
            assert_eq!(t.problems().len(), bad, "{verdict}");
        }
    }
}
