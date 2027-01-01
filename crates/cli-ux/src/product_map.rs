//! The product map: product, capability, promise, rule, clause and what the
//! last acceptance found (PDR-024).
//!
//! What is promised comes from `intent symbols`, in its order and words; what
//! was found comes from the acceptance records. A clause no acceptance
//! reported is neither passed nor failed, and a finding of another commit is
//! shown as such.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use serde::Serialize;
use serde_json::{json, Value};
use storage::WorkspaceError;

use crate::intent_artifacts::{tool_of, version_of, ClauseState};
use crate::quality::Recorded;
use crate::reason::Reason;
use crate::workspace_readers::{scan_product_tasks, TaskNode};

const SYMBOLS: &str = "intent.symbols";

/// How a clause, a rule or a promise is shown. What was found and whether it
/// is about what is there now are two things: a clause keeps its `state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// No acceptance has anything on it: neither passed nor failed.
    NoEvidence,
    Holds,
    /// Passed, but the evidence is not about what is there now.
    HeldBefore,
    Violated,
    Unproven,
}

/// What the last acceptance that looked at a clause found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub state: ClauseState,
    /// Why its evidence says nothing about what is there now; empty: it does.
    pub misfits: Vec<Reason>,
}

pub use crate::check_reuse::Head;

/// `cli-ux/map#ShowClause`: `(how to show it, whether the finding is about
/// what is there now)`.
pub fn show(found: Option<&Found>) -> (Shown, bool) {
    let Some(found) = found else {
        return (Shown::NoEvidence, false);
    };
    let applies = found.misfits.is_empty();
    let shown = match found.state {
        // The report names it only to say that it has nothing on it.
        ClauseState::NoEvidence => return (Shown::NoEvidence, false),
        ClauseState::Passed if applies => Shown::Holds,
        ClauseState::Passed => Shown::HeldBefore,
        ClauseState::Violated | ClauseState::Failed => Shown::Violated,
        _ => Shown::Unproven,
    };
    (shown, applies)
}

/// `cli-ux/map#SummarizeRules`: the verdict over several clauses; `None` over
/// none.
pub fn summarize(counts: &BTreeMap<Shown, u32>) -> Option<Shown> {
    let of = |s: Shown| counts.get(&s).copied().unwrap_or(0);
    let total: u32 = counts.values().sum();
    match total {
        0 => None,
        _ if of(Shown::Violated) > 0 => Some(Shown::Violated),
        n if of(Shown::Holds) == n => Some(Shown::Holds),
        n if of(Shown::Holds) + of(Shown::HeldBefore) == n => Some(Shown::HeldBefore),
        n if of(Shown::NoEvidence) == n => Some(Shown::NoEvidence),
        _ => Some(Shown::Unproven),
    }
}

/// Rules under promises and the rest, as `<file>#<rule>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Placed {
    pub promised: Vec<String>,
    pub unclassified: Vec<String>,
}

fn problem(why: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::InvalidState(format!("product-map:{why}"))
}

pub(crate) fn items<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v[key].as_array().into_iter().flatten()
}

pub(crate) fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

/// `(kind, file, declaration)` of everything that can fulfil a promise.
pub(crate) fn rules_of(symbols: &Value) -> impl Iterator<Item = (&'static str, String, &Value)> {
    items(symbols, "files").flat_map(|file| {
        let path = text(&file["file"]);
        [
            ("intent", "intents"),
            ("safety", "safeties"),
            ("theorem", "theorems"),
        ]
        .into_iter()
        .flat_map(move |(kind, key)| {
            let path = path.clone();
            items(file, key).map(move |d| (kind, path.clone(), d))
        })
    })
}

/// Rules a goal names, by `<file>#<rule>`, and names nothing declares.
fn realizers(goal: &Value, known: &BTreeMap<String, Vec<String>>) -> (Vec<String>, Vec<String>) {
    let (mut found, mut unknown) = (Vec::new(), Vec::new());
    for name in items(goal, "realized_by").filter_map(Value::as_str) {
        match known.get(name) {
            Some(ids) => found.extend(ids.iter().cloned()),
            None => unknown.push(name.to_string()),
        }
    }
    (found, unknown)
}

fn by_name(symbols: &Value) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (_, file, rule) in rules_of(symbols) {
        let name = text(&rule["name"]);
        let id = format!("{file}#{name}");
        out.entry(name).or_default().push(id);
    }
    out
}

/// `cli-ux/map#PlaceRules`: every rule is under a promise or unclassified.
pub fn place(symbols: &Value) -> Result<Placed, WorkspaceError> {
    version_of(symbols, SYMBOLS).map_err(problem)?;
    let known = by_name(symbols);
    let promised: BTreeSet<String> = items(symbols, "files")
        .flat_map(|f| items(f, "goals"))
        .flat_map(|g| realizers(g, &known).0)
        .collect();
    let mut out = Placed::default();
    for (_, file, rule) in rules_of(symbols) {
        let id = format!("{file}#{}", text(&rule["name"]));
        if promised.contains(&id) {
            out.promised.push(id);
        } else {
            out.unclassified.push(id);
        }
    }
    Ok(out)
}

/// `intent symbols` of a product's requirements.
pub(crate) fn symbols(root: &Path, product: &str) -> Result<Value, WorkspaceError> {
    let dir = crate::intent_cli::product_intents_dir(root, product);
    if !dir.is_dir() {
        return Err(problem(format!("{product} has no requirements yet")));
    }
    let rel = dir.strip_prefix(root).unwrap_or(&dir).display().to_string();
    let (_, artifact) = crate::intent_cli::run_json(root, &["symbols", &rel])?;
    if artifact["kind"] == "intent.error" {
        let message = &artifact["diagnostics"][0]["message"];
        return Err(problem(format!(
            "{} could not read the requirements: {}",
            tool_of(&artifact),
            message.as_str().unwrap_or("no reason given")
        )));
    }
    version_of(&artifact, SYMBOLS).map_err(problem)?;
    Ok(artifact)
}

/// Clause ids of an intent: written ones, its frame and its examples.
pub(crate) fn clause_ids(intent: &Value) -> Vec<String> {
    let name = text(&intent["name"]);
    let mut out: Vec<String> = items(intent, "clauses").map(|c| text(&c["id"])).collect();
    out.push(format!("{name}/frame"));
    let examples = intent["examples"].as_u64().unwrap_or(0);
    out.extend((0..examples).map(|i| format!("{name}/example[{i}]")));
    out
}

struct Map<'a> {
    symbols: &'a Value,
    head: Head,
    recorded: BTreeMap<String, Recorded>,
    tasks: Vec<TaskNode>,
    implementations: BTreeMap<(String, String), Vec<Implementation>>,
}

type Counts = BTreeMap<Shown, u32>;

/// A capability with its promises; without a name, promises of none.
#[derive(Default)]
struct Group {
    name: Option<String>,
    description: Value,
    rules: BTreeSet<String>,
    promises: Vec<Value>,
}

fn counts_json(counts: &Counts) -> Value {
    let of = |s: Shown| counts.get(&s).copied().unwrap_or(0);
    json!({
        "holds": of(Shown::Holds),
        "held_before": of(Shown::HeldBefore),
        "violated": of(Shown::Violated),
        "unproven": of(Shown::Unproven),
        "no_evidence": of(Shown::NoEvidence),
    })
}

fn add(total: &mut Counts, more: &Counts) {
    for (shown, n) in more {
        *total.entry(*shown).or_default() += n;
    }
}

impl Map<'_> {
    fn found(&self, file: &str, clause: &str) -> Option<Found> {
        let r = self.recorded.get(file)?;
        Some(Found {
            state: *r.file.clauses.get(clause)?,
            misfits: r.misfits.clone(),
        })
    }

    fn clause(&self, file: &str, id: &str) -> Value {
        let found = self.found(file, id);
        let (shown, current) = show(found.as_ref());
        json!({
            "id": id,
            "shown": shown,
            // Why it is unproven: never exercised, left to a person, …
            "state": found.as_ref().map(|f| f.state),
            "current": current,
        })
    }

    /// One rule with its clauses, and how these count.
    fn rule(&self, kind: &str, file: &str, rule: &Value) -> (Value, Counts) {
        let name = text(&rule["name"]);
        let mut counts = Counts::new();
        let mut clauses = Vec::new();
        let written = items(rule, "clauses").chain(items(rule, "invariants"));
        let written: BTreeMap<String, &Value> = written.map(|c| (text(&c["id"]), c)).collect();
        let ids = if kind == "intent" {
            clause_ids(rule)
        } else {
            items(rule, "invariants").map(|c| text(&c["id"])).collect()
        };
        for id in ids {
            let mut clause = self.clause(file, &id);
            if let Some(w) = written.get(&id) {
                clause["kind"] = w["kind"].clone();
                clause["else_reject"] = w["else_reject"].clone();
                // As written when the tool has it, else as intent prints it.
                let said = w["written"].as_str().or(w["text"].as_str());
                clause["text"] = said.into();
            }
            let shown = self.found(file, &id);
            *counts.entry(show(shown.as_ref()).0).or_default() += 1;
            clauses.push(clause);
        }
        let note = |key: &str| {
            items(rule, "annotations")
                .find(|a| a["name"] == key)
                .and_then(|a| a["args"][0].as_str())
        };
        let examples: Vec<Value> = items(self.symbols, "files")
            .filter(|f| f["file"] == *file)
            .flat_map(|f| items(f, "examples"))
            .filter(|e| e["intent"] == *name)
            .cloned()
            .collect();
        let tasks: Vec<Value> = self
            .tasks
            .iter()
            .filter(|t| t.related_intents.iter().any(|r| refers_to(r, file, &name)))
            .map(|t| json!({ "id": t.task_id, "title": t.title }))
            .collect();
        let value = json!({
            "id": format!("{file}#{name}"),
            "name": name,
            "kind": kind,
            "file": file,
            "line": rule["line"],
            "doc": note("doc"),
            "source": note("source"),
            "stage": rule["lifecycle"],
            "implementation": self.implementations.get(&(file.to_string(), name.clone())),
            "clauses": clauses,
            "examples": examples,
            "tasks": tasks,
            "verdict": summarize(&counts),
            "counts": counts_json(&counts),
        });
        (value, counts)
    }

    fn build(&self, product: &str) -> Result<Value, WorkspaceError> {
        let mut rules = BTreeMap::new();
        let mut counted: BTreeMap<String, Counts> = BTreeMap::new();
        for (kind, file, rule) in rules_of(self.symbols) {
            let (value, counts) = self.rule(kind, &file, rule);
            let id = text(&value["id"]);
            counted.insert(id.clone(), counts);
            rules.insert(id, value);
        }
        // A rule several promises share counts once in each total.
        let total = |ids: &BTreeSet<String>| {
            let mut sum = Counts::new();
            ids.iter()
                .filter_map(|id| counted.get(id))
                .for_each(|c| add(&mut sum, c));
            sum
        };
        let known = by_name(self.symbols);
        let declared = &self.symbols["product"];
        let mut groups: Vec<Group> = items(declared, "capabilities")
            .map(|c| Group {
                name: Some(text(&c["name"])),
                description: c["description"].clone(),
                ..Default::default()
            })
            .collect();
        for file in items(self.symbols, "files") {
            for goal in items(file, "goals") {
                let (ids, unknown) = realizers(goal, &known);
                let ids_set: BTreeSet<String> = ids.iter().cloned().collect();
                let counts = total(&ids_set);
                let value = json!({
                    "id": goal["id"],
                    "name": goal["name"],
                    "file": file["file"],
                    "line": goal["line"],
                    "kind": goal["kind"],
                    "rationale": goal["rationale"],
                    "measure": goal["measure"],
                    "stakeholders": goal["stakeholder"],
                    "rules": ids,
                    "unknown_rules": unknown,
                    "verdict": summarize(&counts),
                    "counts": counts_json(&counts),
                });
                // Older versions print the capability only as an annotation.
                let group = goal["group"].as_str().map(str::to_string).or_else(|| {
                    items(goal, "annotations")
                        .find(|a| a["name"] == "capability")
                        .and_then(|a| Some(a["args"][0].as_str()?.to_string()))
                });
                let at = groups.iter().position(|g| g.name == group);
                let at = at.unwrap_or_else(|| {
                    groups.push(Group {
                        name: group,
                        ..Default::default()
                    });
                    groups.len() - 1
                });
                groups[at].rules.extend(ids_set);
                groups[at].promises.push(value);
            }
        }
        // Promises of no capability come last, wherever they are written.
        groups.sort_by_key(|g| g.name.is_none());
        let capabilities: Vec<Value> = groups
            .into_iter()
            .map(|g| {
                let counts = total(&g.rules);
                json!({
                    "name": g.name,
                    "description": g.description,
                    "promises": g.promises,
                    "verdict": summarize(&counts),
                    "counts": counts_json(&counts),
                })
            })
            .collect();
        let placed = place(self.symbols)?;
        let all: BTreeSet<String> = rules.keys().cloned().collect();
        let counts = total(&all);
        let missing = |key: &str, what: &str| {
            self.symbols.get(key).is_none().then(|| {
                json!({
                    "what": key,
                    "why": format!(
                        "{} does not print {what}; a newer intent-lang does",
                        tool_of(self.symbols)
                    ),
                })
            })
        };
        let missing: Vec<Value> = [
            missing("product", "the product's name and summary"),
            missing("lifecycles", "lifecycles"),
        ]
        .into_iter()
        .flatten()
        .collect();
        let errors: Vec<Value> = items(self.symbols, "files")
            .flat_map(|f| items(f, "errors").map(|e| json!({ "file": f["file"], "error": e })))
            .collect();
        Ok(json!({
            "product": product,
            "name": declared["name"],
            "summary": declared["summary"],
            "tool": tool_of(self.symbols),
            "head": self.head,
            "missing": missing,
            "errors": errors,
            "capabilities": capabilities,
            "rules": rules,
            "unclassified": placed.unclassified,
            "lifecycles": self.lifecycles(),
            "evidence": self.evidence(),
            "verdict": summarize(&counts),
            "counts": counts_json(&counts),
        }))
    }

    /// Lifecycles as intent derives them, with what was found for the clauses
    /// each transition rests on.
    fn lifecycles(&self) -> Vec<Value> {
        items(self.symbols, "lifecycles")
            .map(|l| {
                let mut l = l.clone();
                for t in l["transitions"].as_array_mut().into_iter().flatten() {
                    let file = text(&t["file"]);
                    let ids: BTreeSet<String> = ["source", "target", "guards"]
                        .iter()
                        .flat_map(|k| items(&t["clauses"], k))
                        .map(text)
                        .collect();
                    let clauses: Vec<Value> = ids.iter().map(|id| self.clause(&file, id)).collect();
                    t["rule"] = format!("{file}#{}", text(&t["operation"])).into();
                    t["evidence"] = clauses.into();
                }
                l
            })
            .collect()
    }

    /// Per requirement file: the acceptance the findings come from, if any.
    fn evidence(&self) -> Vec<Value> {
        items(self.symbols, "files")
            .filter(|f| items(f, "intents").next().is_some())
            .map(|f| {
                let file = text(&f["file"]);
                let found = self.recorded.get(&file).map(|r| {
                    json!({
                        "run_id": r.run_id,
                        "check": r.check,
                        "commit": r.commit,
                        "dirty": r.dirty,
                        "at": storage::time::rfc3339(r.at as i64),
                        "current": r.misfits.is_empty(),
                        // Each in a sentence, and for the pages.
                        "why": r.misfits.iter().map(|m| &m.text).collect::<Vec<_>>(),
                        "reasons": r.misfits,
                    })
                });
                json!({ "file": file, "acceptance": found })
            })
            .collect()
    }
}

/// Where a rule meets the implementation: what its acceptance binding calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Implementation {
    pub binding: String,
    pub adapter: String,
    pub call: String,
}

/// `cli-ux/map#NameImplementation`: the operations the bindings of this
/// checkout have for each requirement file, by file and rule.
pub fn implementations(root: &Path) -> BTreeMap<(String, String), Vec<Implementation>> {
    let mut out: BTreeMap<(String, String), Vec<Implementation>> = BTreeMap::new();
    let listed = crate::wrapup::git(
        root,
        &[
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "*.intent.bind.toml",
        ],
    );
    for binding in listed.unwrap_or_default().lines() {
        // One that cannot be read is for `intent accept check` to report.
        let Some(table) = std::fs::read_to_string(root.join(binding))
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
        else {
            continue;
        };
        let said = |of: &toml::Value, key: &str| -> String {
            let value = of.get(key).and_then(toml::Value::as_str);
            value.unwrap_or_default().to_string()
        };
        let Some(meta) = table.get("meta") else {
            continue;
        };
        let dir = Path::new(binding).parent().unwrap_or(Path::new(""));
        let file = plain(&dir.join(said(meta, "intent_file")));
        let operations = table.get("ops").and_then(toml::Value::as_table);
        for (rule, op) in operations.into_iter().flatten() {
            let entry = Implementation {
                binding: binding.to_string(),
                adapter: said(meta, "adapter"),
                call: said(op, "call"),
            };
            out.entry((file.clone(), rule.clone()))
                .or_default()
                .push(entry);
        }
    }
    out
}

/// A relative path without `.` and `..`.
fn plain(path: &Path) -> String {
    use std::path::Component;
    let mut out = std::path::PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(p) => out.push(p),
            _ => {}
        }
    }
    out.display().to_string()
}

/// Whether the reference a task writes names this rule.
pub(crate) fn refers_to(reference: &str, file: &str, rule: &str) -> bool {
    let (path, target) = reference.split_once('#').unwrap_or((reference, ""));
    let path = path.trim_end_matches(".intent");
    let domain = file.trim_end_matches(".intent");
    // `<product>/<domain>`, or the older `<file>.intent` within the product.
    let same_file = match path.split_once('/') {
        Some((product, d)) => domain.ends_with(&format!("{product}/intents/{d}")),
        None => domain.ends_with(&format!("/intents/{path}")),
    };
    same_file && target.split('/').next() == Some(rule)
}

/// `(file, name)` of every rule of a product.
pub(crate) fn rules(root: &Path, product: &str) -> Result<Vec<(String, String)>, WorkspaceError> {
    let symbols = symbols(root, product)?;
    let all = rules_of(&symbols).map(|(_, file, rule)| (file, text(&rule["name"])));
    Ok(all.collect())
}

/// The map of one product.
pub fn map(root: &Path, state: &Path, product: &str) -> Result<Value, WorkspaceError> {
    let symbols = symbols(root, product)?;
    let (commit, dirty) = crate::gate::head_commit(root);
    let map = Map {
        symbols: &symbols,
        head: Head { commit, dirty },
        recorded: crate::quality::recorded(root, state),
        tasks: scan_product_tasks(root, product)?.nodes,
        implementations: implementations(root),
    };
    map.build(product)
}

/// Every product, as far as it can be read, for an overview.
pub fn overview(root: &Path, state: &Path) -> Result<Vec<Value>, WorkspaceError> {
    let recorded = crate::quality::recorded(root, state);
    let (commit, dirty) = crate::gate::head_commit(root);
    let mut out = Vec::new();
    for product in crate::workspace_readers::list_products(root)? {
        let one = || -> Result<Value, WorkspaceError> {
            let symbols = symbols(root, &product)?;
            let map = Map {
                symbols: &symbols,
                head: Head {
                    commit: commit.clone(),
                    dirty,
                },
                recorded: recorded.clone(),
                tasks: Vec::new(),
                implementations: BTreeMap::new(),
            };
            map.build(&product)
        };
        out.push(match one() {
            Ok(m) => {
                let promises = |c: &Value| c["promises"].as_array().map_or(0, Vec::len);
                let capabilities = m["capabilities"].as_array().cloned().unwrap_or_default();
                let current = items(&m, "evidence")
                    .all(|e| e["acceptance"].is_null() || e["acceptance"]["current"] == true);
                json!({
                    "product": product,
                    "name": m["name"],
                    "summary": m["summary"],
                    "capabilities": capabilities.iter().filter(|c| c["name"].is_string()).map(|c| json!({
                        "name": c["name"], "description": c["description"],
                        "verdict": c["verdict"], "promises": promises(c),
                    })).collect::<Vec<_>>(),
                    "promises": capabilities.iter().map(promises).sum::<usize>(),
                    "rules": m["rules"].as_object().map_or(0, serde_json::Map::len),
                    "unclassified": m["unclassified"].as_array().map_or(0, Vec::len),
                    "verdict": m["verdict"],
                    "counts": m["counts"],
                    "current": current,
                })
            }
            Err(e) => json!({ "product": product, "why": reason(&e) }),
        });
    }
    Ok(out)
}

/// What was last found for the rules a comparison names, by
/// `(file name, rule)`: `{verdict, current}`.
pub(crate) fn verdicts(
    root: &Path,
    state: &Path,
    product: &str,
) -> Result<BTreeMap<(String, String), Value>, WorkspaceError> {
    let map = map(root, state, product)?;
    let mut out = BTreeMap::new();
    for rule in map["rules"]
        .as_object()
        .into_iter()
        .flat_map(|r| r.values())
    {
        let file = text(&rule["file"]);
        let short = file.rsplit("/intents/").next().unwrap_or(&file).to_string();
        let current = items(rule, "clauses").all(|c| c["current"] == true);
        let value = json!({ "verdict": rule["verdict"], "current": current, "id": rule["id"] });
        out.insert((short, text(&rule["name"])), value);
    }
    Ok(out)
}

/// An error without its internal prefix.
pub(crate) fn reason(e: &WorkspaceError) -> String {
    let text = e.to_string();
    let text = text.strip_prefix("invalid state: ").unwrap_or(&text);
    text.strip_prefix("product-map:").unwrap_or(text).into()
}

// ---- text ----

fn mark(v: &Value) -> &'static str {
    match v.as_str() {
        Some("holds") => "holds      ",
        Some("held_before") => "held before",
        Some("violated") => "VIOLATED   ",
        Some("unproven") => "unproven   ",
        _ => "no evidence",
    }
}

fn numbers(counts: &Value) -> String {
    let parts = [
        ("holds", "hold"),
        ("held_before", "held before"),
        ("violated", "violated"),
        ("unproven", "unproven"),
        ("no_evidence", "without evidence"),
    ];
    let shown: Vec<String> = parts
        .iter()
        .filter(|(k, _)| counts[k].as_u64().unwrap_or(0) > 0)
        .map(|(k, word)| format!("{} {word}", counts[k]))
        .collect();
    if shown.is_empty() {
        "no clauses".into()
    } else {
        format!("clauses: {}", shown.join(", "))
    }
}

fn map_text(m: &Value) -> String {
    let mut out = String::new();
    let name = m["name"].as_str().unwrap_or_default();
    let _ = writeln!(
        out,
        "{} {name}\n{}",
        text(&m["product"]),
        numbers(&m["counts"])
    );
    if let Some(summary) = m["summary"].as_str() {
        let _ = writeln!(out, "{summary}");
    }
    for missing in items(m, "missing") {
        let _ = writeln!(out, "note: {}", text(&missing["why"]));
    }
    let rule = |out: &mut String, id: &Value| {
        let r = &m["rules"][id.as_str().unwrap_or_default()];
        let doc = r["doc"].as_str().unwrap_or_default();
        let _ = writeln!(
            out,
            "      {} {}  {doc}",
            mark(&r["verdict"]),
            text(&r["name"])
        );
        for c in items(r, "clauses").filter(|c| c["shown"] == "violated") {
            let _ = writeln!(out, "        VIOLATED {}", text(&c["id"]));
        }
    };
    for c in items(m, "capabilities") {
        let _ = writeln!(out, "\n{}", c["name"].as_str().unwrap_or("(no capability)"));
        for p in items(c, "promises") {
            let _ = writeln!(out, "  {} {}", mark(&p["verdict"]), text(&p["name"]));
            items(p, "rules").for_each(|id| rule(&mut out, id));
        }
    }
    if items(m, "unclassified").next().is_some() {
        out.push_str("\nnot under any promise\n");
        items(m, "unclassified").for_each(|id| rule(&mut out, id));
    }
    let old: Vec<String> = items(m, "evidence")
        .filter(|e| e["acceptance"].is_object() && e["acceptance"]["current"] != true)
        .map(|e| {
            let why: Vec<String> = items(&e["acceptance"], "why").map(text).collect();
            format!("  {}: {}", text(&e["file"]), why.join("; "))
        })
        .collect();
    if !old.is_empty() {
        let _ = writeln!(
            out,
            "\nevidence that is not about what is there now:\n{}",
            old.join("\n")
        );
    }
    out
}

fn overview_text(products: &[Value]) -> String {
    let mut out = String::new();
    for p in products {
        match p["why"].as_str() {
            Some(why) => {
                let _ = writeln!(out, "{}  {why}", text(&p["product"]));
            }
            None => {
                let _ = writeln!(
                    out,
                    "{} {}  {} promises, {} rules; {}",
                    mark(&p["verdict"]),
                    text(&p["product"]),
                    p["promises"],
                    p["rules"],
                    numbers(&p["counts"])
                );
            }
        }
    }
    out
}

/// The terminal form of `product map`.
pub fn response_text(response: &crate::CommandResponse) -> Option<String> {
    let field = |k: &str| serde_json::from_str::<Value>(response.fields.get(k)?).ok();
    if let Some(m) = field("map").filter(Value::is_object) {
        return Some(map_text(&m));
    }
    let all = field("products")?;
    all.as_array()?[..]
        .iter()
        .all(|p| p["product"].is_string())
        .then(|| overview_text(all.as_array().map_or(&[], Vec::as_slice)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_of_both_spellings_name_the_rule() {
        let file = "products/shop/intents/orders.intent";
        assert!(refers_to("shop/orders#Pay", file, "Pay"));
        assert!(refers_to("shop/orders#Pay/paid", file, "Pay"));
        assert!(refers_to("orders.intent#Pay", file, "Pay"));
        assert!(!refers_to("shop/orders#Pay", file, "PayBack"));
        assert!(!refers_to("workshop/orders#Pay", file, "Pay"));
        assert!(!refers_to("shop/stock#Pay", file, "Pay"));
    }
}
