//! Reading intent-lang's JSON artifacts by kind and schema version (PDR-018).
//!
//! Artifacts are versioned one by one. A version popsicle does not know is
//! named and refused; its fields are never guessed at.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

const ACCEPTANCE: &str = "intent.acceptance_report";

/// Artifact kinds popsicle reads, with the schema versions it understands.
const SUPPORTED: &[(&str, &[u64])] = &[
    (ACCEPTANCE, &[1, 2]),
    ("intent.diff", &[2]),
    ("intent.impact", &[2]),
    ("intent.symbols", &[1]),
    ("intent.exploration", &[1]),
    ("intent.replay", &[1]),
];

/// The schema version of `artifact`, which has to be a `kind` popsicle reads.
pub fn version_of(artifact: &Value, kind: &str) -> Result<u64, String> {
    let found = artifact["kind"].as_str().unwrap_or("no kind");
    if found != kind {
        return Err(format!("expected {kind}, found {found}"));
    }
    let known = SUPPORTED
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or(&[][..], |(_, versions)| versions);
    match artifact["schema_version"].as_u64() {
        Some(v) if known.contains(&v) => Ok(v),
        version => Err(format!(
            "{kind} version {} (from {}) is not supported: this popsicle reads version {}; upgrade {}",
            version.map_or("unknown".into(), |v| v.to_string()),
            tool_of(artifact),
            known
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            match (version, known.first()) {
                (Some(v), Some(oldest)) if v < *oldest => "intent-lang",
                _ => "popsicle",
            }
        )),
    }
}

/// `intent 0.5.0 (40a4c63)`: the tool that wrote an artifact.
pub fn tool_of(artifact: &Value) -> String {
    let tool = &artifact["tool"];
    let commit = tool["commit"]
        .as_str()
        .map_or(String::new(), |c| format!(" ({c})"));
    format!(
        "{} {}{commit}",
        tool["name"].as_str().unwrap_or("unknown tool"),
        tool["version"].as_str().unwrap_or("?")
    )
}

/// What is known about one clause after a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClauseState {
    Passed,
    /// The operation ran, and what it did is not what is required.
    Violated,
    /// The test broke before it could tell: set-up, binding, call, reading.
    Broken,
    /// It failed, and the report does not say why (intent-lang 0.6.0 and
    /// before), or in words popsicle does not know.
    Failed,
    Unexercised,
    Manual,
    NoEvidence,
    Unknown,
    Blocked,
    Skipped,
}

impl ClauseState {
    pub fn name(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Violated => "violated",
            Self::Broken => "broken",
            Self::Failed => "failed",
            Self::Unexercised => "unexercised",
            Self::Manual => "manual",
            Self::NoEvidence => "no_evidence",
            Self::Unknown => "unknown",
            Self::Blocked => "blocked",
            Self::Skipped => "skipped",
        }
    }

    /// The check does not pass with it. Only `Violated` says that the
    /// behaviour is wrong.
    pub fn failed(self) -> bool {
        matches!(self, Self::Violated | Self::Broken | Self::Failed)
    }

    /// The state and, when it is not `passed`, the gap of a reported clause.
    fn of(clause: &Value, version: u64) -> Option<Self> {
        let gap = clause["gap"].as_str();
        Some(match clause["status"].as_str()? {
            "passed" if gap == Some("condition-unknown") => Self::Unknown,
            "passed" => Self::Passed,
            // Without `failure` the report does not say why (PDR-033).
            "failed" => match clause["failure"]["origin"].as_str() {
                Some("violation") if version >= 2 && gap == Some("violated") => Self::Violated,
                _ => Self::Failed,
            },
            "unexercised" => Self::Unexercised,
            "manual-pending" if version == 1 || gap == Some("manual-by-decision") => Self::Manual,
            "manual-pending" => Self::NoEvidence,
            "blocked" if matches!(gap, Some("errored" | "not-run" | "unattributed")) => {
                Self::Broken
            }
            "blocked" => Self::Blocked,
            "skipped" => Self::Skipped,
            _ => return None,
        })
    }
}

/// One requirement file as a check found it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileClauses {
    /// Binding files the results come from.
    pub bindings: Vec<String>,
    pub clauses: BTreeMap<String, ClauseState>,
}

/// Every clause a check reported, by requirement file (`<check>.clauses.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clauses {
    pub files: BTreeMap<String, FileClauses>,
}

impl Clauses {
    /// `<file>#<clause>` of everything that did not pass, whatever the reason:
    /// each stands in the way of a delivery.
    pub fn failed(&self) -> Vec<String> {
        self.files
            .iter()
            .flat_map(|(file, f)| {
                let failed = f.clauses.iter().filter(|(_, s)| s.failed());
                failed.map(move |(id, _)| format!("{file}#{id}"))
            })
            .collect()
    }

    pub fn merge(&mut self, other: Self) {
        for (file, clauses) in other.files {
            self.merge_file(file, clauses);
        }
    }

    /// Several reports on one file: a failure anywhere counts, then a pass.
    pub fn merge_file(&mut self, file: String, other: FileClauses) {
        let mine = self.files.entry(file).or_default();
        for binding in other.bindings {
            if !mine.bindings.contains(&binding) {
                mine.bindings.push(binding);
            }
        }
        let rank = |s: ClauseState| match s {
            ClauseState::Violated => 4,
            ClauseState::Failed => 3,
            ClauseState::Broken => 2,
            ClauseState::Passed => 1,
            _ => 0,
        };
        for (id, state) in other.clauses {
            let known = mine.clauses.entry(id).or_insert(state);
            if rank(state) > rank(*known) {
                *known = state;
            }
        }
    }
}

/// What a check's acceptance reports say, clause by clause. `None` is
/// something the reports do not tell, which is not the same as zero.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Acceptance {
    pub reports: u32,
    pub schema_versions: Vec<u64>,
    pub tools: Vec<String>,
    /// The reports' own gate verdict, the worst of them. A lenient gate says
    /// `pass-with-pending` although clauses are unproven.
    pub policy: String,
    pub passed: u32,
    /// Violated, or failed without a word on why.
    pub failed: u32,
    /// The test broke before it could tell (PDR-033).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub broken: u32,
    /// Every scenario passed, but the clause's condition never held.
    #[serde(default)]
    pub unexercised: Option<u32>,
    /// Left to a person. Version 1 also counts clauses without evidence here.
    pub manual: u32,
    /// No binding, no scenario, not observable, …
    #[serde(default)]
    pub no_evidence: Option<u32>,
    /// Passed, but whether the clause's condition ever held is not known.
    #[serde(default)]
    pub unknown: Option<u32>,
    pub blocked: u32,
    pub skipped: u32,
    /// Clauses per reason they are not proven (version 2).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gaps: BTreeMap<String, u32>,
    /// Red reports: the tests were expected to fail.
    #[serde(default)]
    pub expects_failure: bool,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Acceptance {
    /// Clauses that are not shown to hold, without the failed ones.
    pub fn unproven(&self) -> u32 {
        [self.unexercised, self.no_evidence, self.unknown]
            .into_iter()
            .flatten()
            .sum::<u32>()
            + self.manual
            + self.broken
            + self.blocked
            + self.skipped
    }

    /// `14 clauses hold, 3 are not proven (2 left to a person, …)`.
    pub fn summary(&self) -> String {
        let parts: Vec<String> = [
            (Some(self.failed), "failed"),
            (Some(self.broken), "not put to the test, which broke"),
            (self.unexercised, "never exercised"),
            (Some(self.manual), "left to a person"),
            (self.no_evidence, "without evidence"),
            (self.unknown, "not known to be exercised"),
            (Some(self.blocked), "blocked"),
            (Some(self.skipped), "skipped"),
        ]
        .into_iter()
        .filter_map(|(n, what)| n.filter(|n| *n > 0).map(|n| format!("{n} {what}")))
        .collect();
        let mut text = format!("{} clause(s) hold", self.passed);
        if !parts.is_empty() {
            text.push_str(&format!("; not proven: {}", parts.join(", ")));
        }
        if self.unexercised.is_none() {
            text.push_str("; the reports do not tell whether conditions were exercised");
        }
        text
    }

    fn add(&mut self, report: &Value) -> Result<FileClauses, String> {
        let version = version_of(report, ACCEPTANCE)?;
        let clauses = report["clauses"]
            .as_array()
            .ok_or("the acceptance report has no `clauses`")?;
        let first = self.reports == 0;
        self.reports += 1;
        if !self.schema_versions.contains(&version) {
            self.schema_versions.push(version);
        }
        let tool = tool_of(report);
        if !self.tools.contains(&tool) {
            self.tools.push(tool);
        }
        let gate = &report["gate"];
        let severity = |v: &str| ["pass", "pass-with-pending"].iter().position(|k| *k == v);
        let verdict = gate["verdict"].as_str().unwrap_or("fail");
        let worse = match (severity(verdict), severity(&self.policy)) {
            (Some(new), Some(old)) => new > old,
            (None, _) => true,
            (Some(_), None) => first,
        };
        if worse {
            self.policy = verdict.to_string();
        }
        self.expects_failure |= gate["expect"] == "fail";
        // Totals over reports hold only what all of them tell.
        for total in [
            &mut self.unexercised,
            &mut self.no_evidence,
            &mut self.unknown,
        ] {
            if version == 1 {
                *total = None;
            } else if first {
                *total = Some(0);
            }
        }
        let mut found = FileClauses {
            bindings: report["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|s| s["kind"] == "binding")
                .filter_map(|s| Some(s["file"].as_str()?.to_string()))
                .collect(),
            ..Default::default()
        };
        for clause in clauses {
            let gap = clause["gap"].as_str();
            if let Some(gap) = gap {
                *self.gaps.entry(gap.to_string()).or_default() += 1;
            }
            let count = |n: &mut Option<u32>| {
                if let Some(n) = n {
                    *n += 1;
                }
            };
            let state = ClauseState::of(clause, version).ok_or_else(|| {
                format!(
                    "clause {} has the unknown status `{}`",
                    clause["id"],
                    clause["status"].as_str().unwrap_or_default()
                )
            })?;
            match state {
                ClauseState::Passed => self.passed += 1,
                ClauseState::Violated | ClauseState::Failed => self.failed += 1,
                ClauseState::Broken => self.broken += 1,
                ClauseState::Unexercised => count(&mut self.unexercised),
                ClauseState::Manual => self.manual += 1,
                ClauseState::NoEvidence => count(&mut self.no_evidence),
                ClauseState::Unknown => count(&mut self.unknown),
                ClauseState::Blocked => self.blocked += 1,
                ClauseState::Skipped => self.skipped += 1,
            }
            if let Some(id) = clause["id"].as_str() {
                found.clauses.insert(id.to_string(), state);
            }
        }
        Ok(found)
    }
}

/// Files under a directory with the time their content or metadata last
/// changed. Not the modification time: tools that export files keep the
/// original one, which can be older than the run.
#[derive(Debug, Default)]
pub struct Snapshot(BTreeMap<PathBuf, i128>);

impl Snapshot {
    pub fn of(dir: &Path) -> Self {
        fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, i128>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else { continue };
                if meta.is_dir() {
                    walk(&path, out);
                } else if path.extension().is_some_and(|e| e == "json") {
                    out.insert(path, changed_at(&meta));
                }
            }
        }
        let mut files = BTreeMap::new();
        walk(dir, &mut files);
        Self(files)
    }

    /// Files written since `before` was taken.
    pub(crate) fn written_since(self, before: &Self) -> impl Iterator<Item = PathBuf> + '_ {
        self.0
            .into_iter()
            .filter(|(path, at)| before.0.get(path) != Some(at))
            .map(|(path, _)| path)
    }
}

#[cfg(unix)]
fn changed_at(meta: &std::fs::Metadata) -> i128 {
    use std::os::unix::fs::MetadataExt;
    i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec())
}

#[cfg(not(unix))]
fn changed_at(meta: &std::fs::Metadata) -> i128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos() as i128)
}

/// The acceptance reports a check wrote into `dir` since `before`; `None`
/// when it wrote none, an error when one cannot be understood.
pub fn acceptance_in(
    dir: &Path,
    before: &Snapshot,
) -> Result<Option<(Acceptance, Clauses)>, String> {
    let (mut total, mut clauses) = (Acceptance::default(), Clauses::default());
    for path in Snapshot::of(dir).written_since(before) {
        let report: Option<Value> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let Some(report) = report.filter(|r| r["kind"] == ACCEPTANCE) else {
            continue;
        };
        let found = total
            .add(&report)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let file = report["file"].as_str().unwrap_or("?").to_string();
        clauses.merge_file(file, found);
    }
    Ok((total.reports > 0).then_some((total, clauses)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/intent")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    fn sum(reports: &[Value]) -> Acceptance {
        let mut total = Acceptance::default();
        for r in reports {
            total.add(r).unwrap();
        }
        total
    }

    fn dir() -> PathBuf {
        let d = crate::test_support::unique_temp_path("artifacts");
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn clause_counts_agree_with_the_reports_own_summary() {
        for name in [
            "conditions-lenient.json",
            "manual.json",
            "fail.json",
            "pass.json",
        ] {
            let report = fixture(name);
            let a = sum(std::slice::from_ref(&report));
            let s = |k: &str| report["summary"][k].as_u64().unwrap() as u32;
            assert_eq!(a.passed + a.unknown.unwrap(), s("passed"), "{name}");
            assert_eq!(a.failed, s("failed"), "{name}");
            assert_eq!(a.unexercised, Some(s("unexercised")), "{name}");
            assert_eq!(
                a.manual + a.no_evidence.unwrap(),
                s("manual_pending"),
                "{name}"
            );
            assert_eq!((a.blocked, a.skipped), (s("blocked"), s("skipped")));
            assert_eq!(a.policy, report["gate"]["verdict"].as_str().unwrap());
            let gaps: u32 = a.gaps.values().sum();
            assert_eq!(
                gaps,
                a.failed + a.unproven(),
                "{name}: every gap has a class"
            );
        }
    }

    #[test]
    fn a_lenient_verdict_is_not_every_clause_holding() {
        let a = sum(&[fixture("conditions-lenient.json")]);
        assert_ne!(a.policy, "fail");
        assert!(a.unexercised.unwrap() > 0);
        assert!(a.summary().contains("never exercised"), "{}", a.summary());
    }

    #[test]
    fn version_1_does_not_tell_what_was_exercised() {
        let a = sum(&[fixture("acceptance-v1.json")]);
        assert_eq!(
            (a.unexercised, a.no_evidence, a.unknown),
            (None, None, None)
        );
        assert!(a.passed > 0);
        assert!(a.summary().contains("do not tell"), "{}", a.summary());
        // One old report among new ones leaves the total untold, in any order.
        let (old, new) = (fixture("acceptance-v1.json"), fixture("manual.json"));
        for mixed in [[old.clone(), new.clone()], [new, old]] {
            assert_eq!(sum(&mixed).unexercised, None);
            assert_eq!(sum(&mixed).schema_versions.len(), 2);
        }
    }

    #[test]
    fn unknown_versions_and_statuses_are_refused() {
        let mut report = fixture("pass.json");
        report["schema_version"] = 3.into();
        let err = Acceptance::default().add(&report).unwrap_err();
        assert!(
            err.contains("version 3") && err.ends_with("upgrade popsicle"),
            "{err}"
        );
        assert!(err.contains("intent 0.5.0"), "{err}");
        let mut report = fixture("pass.json");
        report["clauses"][0]["status"] = "probably".into();
        assert!(Acceptance::default().add(&report).is_err());
        let old_diff = serde_json::json!({"kind": "intent.diff", "schema_version": 1});
        let err = version_of(&old_diff, "intent.diff").unwrap_err();
        assert!(err.ends_with("upgrade intent-lang"), "{err}");
        assert!(version_of(&old_diff, "intent.impact").is_err());
    }

    #[test]
    fn only_reports_written_by_this_check_count() {
        let d = dir();
        let write = |name: &str, v: &Value| std::fs::write(d.join(name), v.to_string()).unwrap();
        write("old.json", &fixture("fail.json"));
        let before = Snapshot::of(&d);
        write(
            "project.json",
            &serde_json::json!({"gate": {"verdict": "pass"}}),
        );
        assert_eq!(acceptance_in(&d, &before).unwrap(), None);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        write("sub/a.json", &fixture("pass.json"));
        write("b.json", &fixture("manual.json"));
        // An exporter may restore an old modification time.
        std::fs::File::options()
            .append(true)
            .open(d.join("b.json"))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        let (a, clauses) = acceptance_in(&d, &before).unwrap().unwrap();
        assert_eq!((a.reports, a.failed), (2, 0));
        assert!(clauses.files.values().all(|f| !f.bindings.is_empty()));
        let _ = std::fs::remove_dir_all(d);
    }
}
