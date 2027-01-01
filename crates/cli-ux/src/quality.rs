//! Judging acceptance clause by clause (PDR-022): whether a red step shows
//! that the wanted behaviour is missing, whether the same clauses are green
//! afterwards, and what is no longer verified compared with earlier runs.
//!
//! Commands only produce reports. Exit codes and totals cannot tell a missing
//! behaviour from a broken environment, or an improvement from a deleted
//! binding; the clauses can.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::check_reuse::{evidence_path, RED_CHECK};
use crate::gate::{sha256_file, CheckRecord, EvidenceFile, GateContext, GateReport};
use crate::intent_artifacts::{ClauseState, Clauses, FileClauses};
use crate::intent_cli::IntentRef;
use crate::workspace::{RunEvidence, RUNS_DIR};

/// The check that has to turn the red clauses green.
pub(crate) const GREEN_CHECK: &str = "accept";
/// How many earlier results are looked at for a baseline.
const HISTORY: usize = 200;

/// What to do when clauses that held are not shown to hold any more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CoveragePolicy {
    #[default]
    Report,
    NoLoss,
}

impl CoveragePolicy {
    /// `cli-ux/quality#AcceptCoverage`.
    pub fn blocks(self, change: &CoverageChange) -> bool {
        self == Self::NoLoss && !change.lost.is_empty()
    }
}

/// A red step: which clauses the implementation violates.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedProof {
    pub violated: Vec<String>,
    /// Target clauses that hold already; new ones among them may not ask for
    /// anything new.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holding: Vec<String>,
    /// Target clauses nothing was shown about: the test broke, or the report
    /// does not say why it failed. No proof of red.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_shown: Vec<String>,
    /// Every target clause is left to a person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lost {
    pub clause: String,
    /// `failed`, `unexercised`, `manual`, …; `not_reported` when the
    /// requirement is still there but the report does not have it, and
    /// `binding_deleted` when what verified its file is gone.
    pub now: String,
    pub held_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unproven {
    pub clause: String,
    pub now: ClauseState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotChecked {
    pub file: String,
    pub last_commit: String,
    pub last_run: String,
}

/// Acceptance compared, per requirement file, with the last verified ancestor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverageChange {
    /// Commits the files were last verified on; empty: nothing to compare with.
    pub baselines: Vec<String>,
    /// Clauses in the files that both sides have: the denominator.
    pub clauses: u32,
    pub hold: u32,
    pub held_before: u32,
    pub lost: Vec<Lost>,
    /// New clauses that are not shown to hold.
    pub new_unproven: Vec<Unproven>,
    /// Clauses that went with their requirement.
    pub removed: u32,
    /// Files verified for the first time.
    pub first_time: Vec<String>,
    /// Requirement files earlier runs verified and this one did not look at.
    pub not_checked: Vec<NotChecked>,
}

fn file_of(root: &Path, reported: &str) -> String {
    Path::new(reported)
        .strip_prefix(root)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| reported.trim_start_matches("./").to_string())
}

/// The clauses of a record, from wherever its evidence is on this machine.
fn clauses_of(ctx: &GateContext, run_id: &str, record: &CheckRecord) -> Option<Clauses> {
    clauses_at(ctx.root, ctx.state_dir, run_id, record)
}

pub(crate) fn clauses_at(
    root: &Path,
    state: &Path,
    run_id: &str,
    record: &CheckRecord,
) -> Option<Clauses> {
    let read = |run_id: &str, file: &EvidenceFile| -> Option<Clauses> {
        let path = evidence_path(root, state, run_id, &file.path);
        if sha256_file(&path)? != file.sha256 {
            return None;
        }
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    };
    let mut all = Clauses::default();
    match &record.clauses {
        Some(file) => all = read(run_id, file)?,
        None => {
            for source in &record.reused_from {
                all.merge(read(&source.run_id, source.clauses.as_ref()?)?);
            }
        }
    }
    let files = std::mem::take(&mut all.files);
    for (file, clauses) in files {
        all.merge_file(file_of(root, &file), clauses);
    }
    (!all.files.is_empty()).then_some(all)
}

/// Decide `report` by its clauses. `targets` are the intents the issue's
/// tasks name; `evidence` is what the run recorded so far.
pub(crate) fn judge(
    ctx: &GateContext,
    targets: &[IntentRef],
    evidence: &RunEvidence,
    mut report: GateReport,
) -> GateReport {
    let name = report.name.trim_start_matches("check:").to_string();
    let Some(mut record) = report.record.take() else {
        return report;
    };
    if matches!(record.status.as_str(), "skipped" | "unbound") {
        report.record = Some(record);
        return report;
    }
    let clauses = clauses_of(ctx, ctx.run_id, &record);
    let is_red = name == RED_CHECK
        || record
            .acceptance
            .as_ref()
            .is_some_and(|a| a.expects_failure);
    let verdict = if is_red {
        let proof = prove_red(targets, clauses.as_ref());
        let verdict = match proof {
            Ok(proof) => {
                let text = describe_red(&proof);
                record.red = Some(proof);
                Ok(Some(text))
            }
            // What the command said is the best hint at what is broken.
            Err(why) if report.passed => Err(why),
            Err(why) => Err(format!("{why}. {}", report.detail)),
        };
        // The clauses decide, not the exit code.
        report.passed = verdict.is_ok();
        report.detail = String::new();
        verdict
    } else if report.passed {
        judge_green(ctx, &name, evidence, clauses.as_ref(), &mut record)
    } else {
        Ok(None)
    };
    match verdict {
        Ok(Some(text)) => {
            let parts = [std::mem::take(&mut report.detail), text];
            let parts: Vec<String> = parts.into_iter().filter(|p| !p.is_empty()).collect();
            report.detail = parts.join("; ");
        }
        Ok(None) => {}
        Err(why) => {
            report.passed = false;
            report.detail = why;
        }
    }
    if report.passed || record.status == "passed" || is_red {
        record.status = if report.passed { "passed" } else { "failed" }.into();
    }
    record.detail.clone_from(&report.detail);
    report.record = Some(record);
    report
}

// ---- red ----

fn is_target(target: &IntentRef, file: &str, clause: &str) -> bool {
    let requirement = format!("{}/intents/{}.intent", target.product, target.domain);
    let in_file = file == requirement || file.ends_with(&format!("/{requirement}"));
    let (intent, label) = clause.split_once('/').unwrap_or((clause, ""));
    in_file && intent == target.intent && target.clause.as_deref().is_none_or(|c| c == label)
}

/// `cli-ux/quality#ProveRed`.
pub fn prove_red(targets: &[IntentRef], clauses: Option<&Clauses>) -> Result<RedProof, String> {
    let Some(clauses) = clauses else {
        return Err(
            "not red: no acceptance report was written, so nothing shows that the behaviour is missing (did it compile, are the tools there?)"
                .into(),
        );
    };
    let all: Vec<(&String, &String, ClauseState)> = clauses
        .files
        .iter()
        .flat_map(|(file, f)| f.clauses.iter().map(move |(id, s)| (file, id, *s)))
        .collect();
    let missing: Vec<String> = targets
        .iter()
        .filter(|t| !all.iter().any(|(f, id, _)| is_target(t, f, id)))
        .map(|t| format!("{}/{}#{}", t.product, t.domain, t.intent))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "not red: the reports do not have {}; bind it, or leave it to a person with `[manual.<Intent>]`",
            missing.join(", ")
        ));
    }
    let mine: Vec<(String, ClauseState)> = all
        .iter()
        .filter(|(f, id, _)| targets.is_empty() || targets.iter().any(|t| is_target(t, f, id)))
        .map(|(f, id, s)| (format!("{f}#{id}"), *s))
        .collect();
    let in_state = |state: ClauseState| -> Vec<String> {
        mine.iter()
            .filter(|(_, s)| *s == state)
            .map(|(id, _)| id.clone())
            .collect()
    };
    let proof = RedProof {
        violated: in_state(ClauseState::Violated),
        holding: in_state(ClauseState::Passed),
        not_shown: [ClauseState::Broken, ClauseState::Failed]
            .into_iter()
            .flat_map(in_state)
            .collect(),
        manual_only: !mine.is_empty() && mine.iter().all(|(_, s)| *s == ClauseState::Manual),
    };
    if proof.violated.is_empty() && !proof.manual_only {
        let mut counts: BTreeMap<&str, u32> = BTreeMap::new();
        for (_, s) in &mine {
            *counts.entry(s.name()).or_default() += 1;
        }
        let counts: Vec<String> = counts.iter().map(|(s, n)| format!("{n} {s}")).collect();
        let has = |state| mine.iter().any(|(_, s)| *s == state);
        let hint = if has(ClauseState::Broken) {
            "a test that breaks in its set-up, its binding or the call shows nothing about the behaviour: repair it, and let what is not implemented yet do nothing and return"
        } else if has(ClauseState::Failed) {
            "the report does not say why they failed, as that of intent-lang 0.6.0 and before; run it again with one that writes `failure`"
        } else {
            "either the behaviour exists already, or its clauses are never put to the test"
        };
        return Err(format!(
            "not red: no wanted clause is seen to be violated ({}); {hint}",
            if counts.is_empty() {
                "no clause at all".into()
            } else {
                counts.join(", ")
            }
        ));
    }
    Ok(proof)
}

fn listed(ids: &[String]) -> String {
    const SHOWN: usize = 8;
    let mut text = ids[..ids.len().min(SHOWN)].join(", ");
    if ids.len() > SHOWN {
        text.push_str(&format!(" and {} more", ids.len() - SHOWN));
    }
    text
}

fn describe_red(proof: &RedProof) -> String {
    if proof.manual_only {
        return "every wanted clause is left to a person; there is nothing to show red".into();
    }
    let mut text = format!(
        "red: {} clause(s) violated: {}",
        proof.violated.len(),
        listed(&proof.violated)
    );
    if !proof.not_shown.is_empty() {
        text.push_str(&format!(
            "; nothing is shown about {}, whose test broke or failed without a reason: {}",
            proof.not_shown.len(),
            listed(&proof.not_shown)
        ));
    }
    if !proof.holding.is_empty() {
        text.push_str(&format!(
            "; {} hold already: {}",
            proof.holding.len(),
            listed(&proof.holding)
        ));
    }
    text
}

/// What the run's red step showed.
pub(crate) fn red_of(evidence: &RunEvidence) -> Option<&RedProof> {
    let last = evidence.checks.iter().rev();
    last.filter(|c| c.status == "passed")
        .find_map(|c| c.red.as_ref())
}

/// What a joint result has against an issue: wanted clauses that fail, and
/// clauses that were red and are not green.
pub(crate) fn against(
    targets: &[IntentRef],
    red: Option<&RedProof>,
    clauses: &Clauses,
) -> Vec<String> {
    let mut out: Vec<String> = red.map_or_else(Vec::new, |r| not_green(r, clauses));
    for id in clauses.failed() {
        let (file, clause) = id.split_once('#').unwrap_or((&id, ""));
        if targets.iter().any(|t| is_target(t, file, clause)) && !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

// ---- green ----

fn judge_green(
    ctx: &GateContext,
    name: &str,
    evidence: &RunEvidence,
    clauses: Option<&Clauses>,
    record: &mut CheckRecord,
) -> Result<Option<String>, String> {
    let red = red_of(evidence);
    let Some(clauses) = clauses else {
        return match red {
            Some(red) if name == GREEN_CHECK && !red.violated.is_empty() => Err(format!(
                "no acceptance report shows what became of the clauses that were red: {}",
                listed(&red.violated)
            )),
            _ => Ok(None),
        };
    };
    let mut notes = Vec::new();
    if let Some(red) = red.filter(|_| name == GREEN_CHECK) {
        let still = not_green(red, clauses);
        if !still.is_empty() {
            return Err(format!(
                "{} clause(s) that were red are not green: {}",
                still.len(),
                listed(&still)
            ));
        }
        if !red.violated.is_empty() {
            notes.push(format!("{} red clause(s) are green", red.violated.len()));
        }
    }
    let change = compare(ctx, name, clauses);
    let lost: Vec<String> = change
        .lost
        .iter()
        .map(|l| format!("{} ({})", l.clause, l.now.replace('_', " ")))
        .collect();
    if !lost.is_empty() {
        notes.push(format!(
            "{} clause(s) that held are not shown to hold any more: {}",
            lost.len(),
            listed(&lost)
        ));
    }
    if !change.new_unproven.is_empty() {
        notes.push(format!(
            "{} new clause(s) unproven",
            change.new_unproven.len()
        ));
    }
    let policy = ctx.checks.get(name).map(|b| b.coverage).unwrap_or_default();
    let blocked = policy.blocks(&change);
    record.coverage = Some(change);
    let text = notes.join("; ");
    match (blocked, text.is_empty()) {
        (true, _) => Err(text),
        (_, true) => Ok(None),
        _ => Ok(Some(text)),
    }
}

/// `cli-ux/quality#ConfirmGreen`: the red clauses that do not pass now.
pub fn not_green(red: &RedProof, now: &Clauses) -> Vec<String> {
    red.violated
        .iter()
        .filter(|id| {
            let state = id
                .split_once('#')
                .and_then(|(file, clause)| now.files.get(file)?.clauses.get(clause));
            state != Some(&ClauseState::Passed)
        })
        .cloned()
        .collect()
}

// ---- coverage ----

/// What an earlier run found for one requirement file.
#[derive(Debug, Clone)]
pub struct Baseline {
    pub run_id: String,
    pub commit: String,
    pub file: FileClauses,
}

/// Results of executed checks that are `wanted`, on HEAD or its ancestors: those of
/// the nearest commit first, there the latest first (a failure before a pass
/// of the same second). Verifying an old commit again, as another worktree
/// may, does not hide what is known about a newer one.
pub(crate) fn history(
    root: &Path,
    state: &Path,
    wanted: impl Fn(&CheckRecord) -> bool,
) -> Vec<(String, CheckRecord)> {
    let mut records: Vec<(String, CheckRecord)> = std::fs::read_dir(state.join(RUNS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".evidence.json"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter_map(|text| serde_json::from_str::<RunEvidence>(&text).ok())
        .flat_map(|run| {
            let id = run.run_id;
            run.checks.into_iter().map(move |c| (id.clone(), c))
        })
        .filter(|(_, c)| wanted(c))
        .collect();
    if records.is_empty() {
        return records;
    }
    let log = Command::new("git")
        .args(["rev-list", "HEAD"])
        .current_dir(root)
        .output();
    let log = log.map(|o| o.stdout).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let distance: BTreeMap<&str, usize> = log.lines().zip(0..).collect();
    let of = |c: &CheckRecord| distance.get(c.commit.as_deref()?).copied();
    records.retain(|(_, c)| of(c).is_some());
    records.sort_by_key(|(_, c)| {
        let latest = std::cmp::Reverse(c.finished_at);
        (of(c), latest, c.status == "passed")
    });
    records
}

/// The last thing known about a requirement file.
#[derive(Debug, Clone)]
pub(crate) struct Recorded {
    pub run_id: String,
    pub check: String,
    pub commit: String,
    pub dirty: bool,
    pub at: u64,
    pub file: FileClauses,
    /// Why it says nothing about what is there now (PDR-032).
    pub misfits: Vec<crate::reason::Reason>,
}

/// Per requirement file, the latest acceptance on HEAD or an ancestor,
/// whatever it came to.
pub(crate) fn recorded(root: &Path, state: &Path) -> BTreeMap<String, Recorded> {
    let mut out = BTreeMap::new();
    let judge = crate::check_reuse::Judge::open(root, state);
    for (run_id, record) in history(root, state, |c| c.clauses.is_some())
        .into_iter()
        .take(HISTORY)
    {
        let mut misfits = None;
        let found = clauses_at(root, state, &run_id, &record).map(|c| c.files);
        for (file, clauses) in found.unwrap_or_default() {
            out.entry(file).or_insert_with(|| Recorded {
                misfits: misfits
                    .get_or_insert_with(|| judge.misfits(&run_id, &record))
                    .clone(),
                run_id: run_id.clone(),
                check: record.check.clone(),
                commit: record.commit.clone().unwrap_or_default(),
                dirty: record.dirty,
                at: record.finished_at,
                file: clauses,
            });
        }
    }
    out
}

/// Per requirement file, the latest passed result of the check on an ancestor
/// of HEAD. The run's own results are left out: a loss it introduced has to
/// stay visible until the run is over.
fn baselines(ctx: &GateContext, check: &str) -> BTreeMap<String, Baseline> {
    let mut out = BTreeMap::new();
    let usable = |run_id: &str, c: &CheckRecord| {
        run_id != ctx.run_id && c.check == check && c.status == "passed" && !c.dirty
    };
    for (run_id, record) in history(ctx.root, ctx.state_dir, |c| c.clauses.is_some())
        .into_iter()
        .filter(|(run_id, c)| usable(run_id, c))
        .take(HISTORY)
    {
        for (file, clauses) in clauses_of(ctx, &run_id, &record)
            .map(|c| c.files)
            .unwrap_or_default()
        {
            out.entry(file).or_insert_with(|| Baseline {
                run_id: run_id.clone(),
                commit: record.commit.clone().unwrap_or_default(),
                file: clauses,
            });
        }
    }
    out
}

/// Clause ids the requirement file has now. `None`: intent cannot tell, and
/// then nothing counts as removed.
fn requirements_of(root: &Path, file: &str) -> Option<BTreeSet<String>> {
    let (_, symbols) = crate::intent_cli::run_json(root, &["symbols", file]).ok()?;
    let intents = symbols["files"][0]["intents"].as_array()?;
    Some(
        intents
            .iter()
            .flat_map(crate::product_map::clause_ids)
            .collect(),
    )
}

fn compare(ctx: &GateContext, check: &str, now: &Clauses) -> CoverageChange {
    let product = format!("/{}/intents/", ctx.product);
    let before = baselines(ctx, check)
        .into_iter()
        // Another product's files are not this check's to look at.
        .filter(|(file, _)| {
            ctx.product.is_empty() || !file.contains("/intents/") || file.contains(&product)
        })
        .collect();
    change(
        &before,
        now,
        |file| requirements_of(ctx.root, file),
        |path| ctx.root.join(path).exists(),
    )
}

/// `cli-ux/quality#ReportCoverageChange`, without the file system.
pub fn change(
    before: &BTreeMap<String, Baseline>,
    now: &Clauses,
    requirements: impl Fn(&str) -> Option<BTreeSet<String>>,
    exists: impl Fn(&str) -> bool,
) -> CoverageChange {
    let mut out = CoverageChange::default();
    let mut commits = BTreeSet::new();
    for (file, current) in &now.files {
        let Some(base) = before.get(file) else {
            out.first_time.push(file.clone());
            continue;
        };
        commits.insert(base.commit.clone());
        let wanted = requirements(file);
        let is_wanted = |id: &String| wanted.as_ref().is_none_or(|w| w.contains(id));
        for (id, state) in &current.clauses {
            out.clauses += 1;
            out.hold += u32::from(*state == ClauseState::Passed);
            if !base.file.clauses.contains_key(id) && *state != ClauseState::Passed {
                out.new_unproven.push(Unproven {
                    clause: format!("{file}#{id}"),
                    now: *state,
                });
            }
        }
        for (id, state) in &base.file.clauses {
            let held = *state == ClauseState::Passed;
            let current = current.clauses.get(id);
            if current.is_none() && !is_wanted(id) {
                out.removed += 1;
                continue;
            }
            out.clauses += u32::from(current.is_none());
            out.held_before += u32::from(held);
            if held && current != Some(&ClauseState::Passed) {
                out.lost.push(Lost {
                    clause: format!("{file}#{id}"),
                    now: current.map_or("not_reported", |s| s.name()).into(),
                    held_at: base.commit.clone(),
                });
            }
        }
    }
    for (file, base) in before {
        if now.files.contains_key(file) || !exists(file) {
            continue;
        }
        let bindings = &base.file.bindings;
        if !bindings.is_empty() && !bindings.iter().any(|b| exists(b)) {
            commits.insert(base.commit.clone());
            let held = base.file.clauses.iter();
            for (id, _) in held.filter(|(_, s)| **s == ClauseState::Passed) {
                out.clauses += 1;
                out.held_before += 1;
                out.lost.push(Lost {
                    clause: format!("{file}#{id}"),
                    now: "binding_deleted".into(),
                    held_at: base.commit.clone(),
                });
            }
        } else {
            out.not_checked.push(NotChecked {
                file: file.clone(),
                last_commit: base.commit.clone(),
                last_run: base.run_id.clone(),
            });
        }
    }
    out.baselines = commits.into_iter().collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ClauseState::*;

    const FILE: &str = "products/shop/intents/orders.intent";

    fn clauses(file: &str, states: &[(&str, ClauseState)]) -> Clauses {
        let mut c = Clauses::default();
        c.merge_file(
            file.into(),
            FileClauses {
                bindings: vec!["accept/orders.bind.toml".into()],
                clauses: states.iter().map(|(id, s)| (id.to_string(), *s)).collect(),
            },
        );
        c
    }

    fn target(reference: &str) -> IntentRef {
        IntentRef::parse(reference).unwrap()
    }

    /// `ProveRed/ran`, `/complete`, `/shown`.
    #[test]
    fn red_needs_a_violated_target_clause() {
        let pay = [target("shop/orders#Pay")];
        let red = |states: &[(&str, ClauseState)]| prove_red(&pay, Some(&clauses(FILE, states)));
        assert!(prove_red(&pay, None)
            .unwrap_err()
            .contains("no acceptance report"));

        let proof = red(&[
            ("Pay/paid", Violated),
            ("Pay/frame", Passed),
            ("Ship/sent", Passed),
        ]);
        let proof = proof.unwrap();
        assert_eq!(proof.violated, [format!("{FILE}#Pay/paid")]);
        assert_eq!(proof.holding, [format!("{FILE}#Pay/frame")]);

        // Another intent's failure is not this one's.
        let why = red(&[("Pay/paid", Passed), ("Ship/sent", Violated)]).unwrap_err();
        assert!(
            why.contains("no wanted clause is seen to be violated"),
            "{why}"
        );
        let why = red(&[("Ship/sent", Violated)]).unwrap_err();
        assert!(why.contains("do not have shop/orders#Pay"), "{why}");
        let why = red(&[("Pay/paid", Broken), ("Pay/frame", Broken)]).unwrap_err();
        assert!(why.contains("2 broken"), "{why}");
        let why = red(&[("Pay/paid", Failed)]).unwrap_err();
        assert!(why.contains("does not say why"), "{why}");
        // One that was seen counts; the other is named, and is no proof.
        let proof = red(&[("Pay/paid", Violated), ("Pay/frame", Broken)]).unwrap();
        assert_eq!(proof.violated.len(), 1);
        assert_eq!(proof.not_shown, [format!("{FILE}#Pay/frame")]);
        for state in [Unexercised, Blocked, NoEvidence, Unknown, Skipped] {
            assert!(red(&[("Pay/paid", state)]).is_err(), "{state:?}");
        }
        assert!(
            red(&[("Pay/paid", Manual), ("Pay/x", Manual)])
                .unwrap()
                .manual_only
        );
        assert!(red(&[("Pay/paid", Manual), ("Pay/x", Blocked)]).is_err());

        // A clause named by the task is the only one that counts.
        let one = [target("shop/orders#Pay/paid")];
        let states = [("Pay/paid", Passed), ("Pay/other", Violated)];
        assert!(prove_red(&one, Some(&clauses(FILE, &states))).is_err());
        // Another product's file of the same name is another file.
        let elsewhere = clauses(
            "products/workshop/intents/orders.intent",
            &[("Pay/paid", Violated)],
        );
        assert!(prove_red(&pay, Some(&elsewhere)).is_err());
        // Without linked tasks everything reported counts.
        let any = clauses(FILE, &[("Ship/sent", Violated)]);
        assert!(prove_red(&[], Some(&any)).is_ok());
        assert!(prove_red(&[], Some(&clauses(FILE, &[]))).is_err());
    }

    /// `ConfirmGreen/all_green`.
    #[test]
    fn every_red_clause_has_to_pass_afterwards() {
        let red = RedProof {
            violated: vec![format!("{FILE}#Pay/paid"), format!("{FILE}#Pay/once")],
            ..Default::default()
        };
        let green = clauses(FILE, &[("Pay/paid", Passed), ("Pay/once", Passed)]);
        assert!(not_green(&red, &green).is_empty());
        for state in [Violated, Broken, Failed, Unexercised, Manual, Blocked] {
            let now = clauses(FILE, &[("Pay/paid", Passed), ("Pay/once", state)]);
            assert_eq!(
                not_green(&red, &now),
                [format!("{FILE}#Pay/once")],
                "{state:?}"
            );
        }
        assert_eq!(not_green(&red, &Clauses::default()).len(), 2);
    }

    fn base(c: &Clauses) -> BTreeMap<String, Baseline> {
        c.files
            .iter()
            .map(|(f, file)| {
                let b = Baseline {
                    run_id: "R1".into(),
                    commit: "c1".into(),
                    file: file.clone(),
                };
                (f.clone(), b)
            })
            .collect()
    }

    fn ids(ids: &[&str]) -> Option<BTreeSet<String>> {
        Some(ids.iter().map(|s| s.to_string()).collect())
    }

    /// `ReportCoverageChange/lost`, `/new_unproven`: over one denominator.
    #[test]
    fn losses_and_new_gaps_are_listed_over_the_same_files() {
        let before = clauses(
            FILE,
            &[
                ("A/x", Passed),
                ("A/y", Passed),
                ("A/z", Passed),
                ("B/x", Passed),
                ("B/m", Manual),
            ],
        );
        let now = clauses(
            FILE,
            &[
                ("A/x", Passed),
                ("A/y", Unexercised),
                ("B/m", Passed),
                ("C/new", NoEvidence),
                ("C/ok", Passed),
            ],
        );
        // `A/z` is still required but no longer reported; `B/x` was removed.
        let wanted = |_: &str| ids(&["A/x", "A/y", "A/z", "B/m", "C/new", "C/ok"]);
        let c = change(&base(&before), &now, wanted, |_| true);
        let lost: Vec<(&str, &str)> = c
            .lost
            .iter()
            .map(|l| (l.clause.rsplit('#').next().unwrap(), l.now.as_str()))
            .collect();
        assert_eq!(lost, [("A/y", "unexercised"), ("A/z", "not_reported")]);
        assert_eq!(c.new_unproven.len(), 1);
        assert_eq!((c.clauses, c.hold, c.held_before, c.removed), (6, 3, 3, 1));
        // Not knowing what is required, nothing passes for removed.
        let c = change(&base(&before), &now, |_| None, |_| true);
        assert_eq!((c.lost.len(), c.removed), (3, 0));
    }

    #[test]
    fn a_deleted_binding_is_a_loss_and_a_smaller_scope_is_named() {
        let before = clauses(FILE, &[("A/x", Passed), ("A/m", Manual)]);
        let other = clauses("products/shop/intents/stock.intent", &[("S/x", Passed)]);
        let none = |_: &str| None;
        let c = change(&base(&before), &other, none, |_| true);
        assert!(c.lost.is_empty());
        assert_eq!(c.not_checked[0].file, FILE);
        assert_eq!(c.first_time.len(), 1);
        assert!(c.baselines.is_empty(), "nothing was compared");

        let c = change(&base(&before), &other, none, |p| p == FILE);
        assert_eq!(c.lost.len(), 1);
        assert_eq!(c.lost[0].now, "binding_deleted");
        // The requirement file itself is gone: nothing to verify.
        let c = change(&base(&before), &other, none, |_| false);
        assert!(c.lost.is_empty() && c.not_checked.is_empty());
    }
}
