//! `quality.intent` on the judgement by clauses (`cli_ux::quality`).

use std::collections::BTreeMap;

use cli_ux::intent_artifacts::{acceptance_in, ClauseState, Clauses, FileClauses, Snapshot};
use cli_ux::intent_cli::IntentRef;
use cli_ux::quality::{self, Baseline, CoveragePolicy};

use serde_json::Value;

use crate::artifacts::fixture;
use crate::{some_of, Dir, Outcome, Rejected};

#[derive(Debug, Clone)]
pub struct RedProof {
    pub reports: i64,
    pub targets: i64,
    pub targets_reported: i64,
    pub violated: i64,
    pub broken: i64,
    pub unexplained: i64,
    pub manual_only: bool,
    pub proven: bool,
}

#[derive(Debug, Clone)]
pub struct GreenProof {
    pub red_clauses: i64,
    pub now_passing: i64,
    pub accepted: bool,
}

#[derive(Debug, Clone)]
pub struct CoverageChange {
    pub has_baseline: bool,
    pub clauses: i64,
    pub lost: i64,
    pub new_unproven: i64,
    pub lost_shown: i64,
    pub new_unproven_shown: i64,
    pub blocks_loss: bool,
    pub accepted: bool,
}

const FILE: &str = "products/p/intents/d.intent";

fn found(states: impl IntoIterator<Item = (String, ClauseState)>) -> Clauses {
    let mut out = Clauses::default();
    let file = FileClauses {
        bindings: vec!["b.toml".into()],
        clauses: states.into_iter().collect(),
    };
    out.merge_file(FILE.into(), file);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Violation,
    Error,
    Unattributed,
    NotTold,
    Unrecognized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Violated,
    Broken,
    Unexplained,
}

#[derive(Debug, Clone)]
pub struct ClauseFailure {
    pub origin: Origin,
    pub supported: bool,
    pub read: Failure,
}

/// Reports intent-lang really wrote: the same clause, not fulfilled in
/// another way each.
fn reports(origin: Origin) -> Vec<(Value, &'static str)> {
    let taken = "Reserve/taken";
    let from = |names: &[&str]| -> Vec<(Value, &'static str)> {
        let read = |n: &&str| (fixture(&format!("origin/{n}.json")), taken);
        names.iter().map(read).collect()
    };
    let altered = |change: &dyn Fn(&mut Value)| {
        let mut report = fixture("origin/python/wrong.json");
        let clauses = report["clauses"].as_array_mut().expect("clauses");
        let clause = clauses.iter_mut().find(|c| c["id"] == taken);
        change(clause.expect("clause"));
        (report, taken)
    };
    match origin {
        Origin::Violation => from(&["python/wrong", "python/refuses", "go/wrong", "rust/wrong"]),
        Origin::Error => from(&[
            "python/setup",
            "python/construct",
            "python/read",
            "python/call",
            "python/other",
            "python/blind",
            "python/teardown",
            "go/construct",
            "go/call",
            "rust/construct",
            "rust/call",
        ]),
        Origin::Unattributed => from(&["external"]),
        // Real ones of 0.6.0, and the same report without the key.
        Origin::NotTold => vec![
            altered(&|c| {
                c.as_object_mut().expect("clause").remove("failure");
            }),
            (
                fixture("origin/pr22-red-step.intent-0.6.0.json"),
                "PrepareProblem/clean",
            ),
        ],
        Origin::Unrecognized => vec![
            altered(&|c| c["failure"]["origin"] = "new-word".into()),
            altered(&|c| c["gap"] = "new-word".into()),
            altered(&|c| c["failure"] = Value::Null),
        ],
    }
}

pub fn read_failure(c: &mut ClauseFailure) -> Outcome {
    let mut seen = Vec::new();
    for (mut report, clause) in reports(c.origin) {
        if !c.supported {
            report["schema_version"] = 99.into();
        }
        let dir = Dir::new("origin");
        std::fs::write(dir.0.join("r.json"), report.to_string()).expect("report");
        let found = acceptance_in(&dir.0, &Snapshot::default()).map_err(|_| Rejected)?;
        let (_, clauses) = found.ok_or(Rejected)?;
        let file = clauses.files.values().next().expect("one file");
        seen.push(match file.clauses[clause] {
            ClauseState::Violated => Failure::Violated,
            ClauseState::Broken => Failure::Broken,
            ClauseState::Failed => Failure::Unexplained,
            // As none of the three ways it can have failed.
            _ => return Err(Rejected),
        });
    }
    let first = seen[0];
    if seen.iter().any(|s| *s != first) {
        // They have to be read the same way.
        return Err(Rejected);
    }
    c.read = first;
    Ok(())
}

pub fn prove_red(r: &mut RedProof) -> Outcome {
    some_of(r.targets_reported, r.targets)?;
    let targets: Vec<IntentRef> = (0..u32::try_from(r.targets)?)
        .map(|i| IntentRef::parse(&format!("p/d#T{i}")).expect("reference"))
        .collect();
    let other = if r.manual_only {
        ClauseState::Manual
    } else {
        ClauseState::Passed
    };
    let mut states: BTreeMap<String, ClauseState> = (0..r.targets_reported)
        .map(|i| (format!("T{i}/c"), other))
        .collect();
    if r.targets_reported > 0 || r.targets == 0 {
        for (count, name, state) in [
            (r.violated, "v", ClauseState::Violated),
            (r.broken, "b", ClauseState::Broken),
            (r.unexplained, "u", ClauseState::Failed),
        ] {
            let count = u32::try_from(count)?.min(40);
            states.extend((0..count).map(|i| (format!("T0/{name}{i}"), state)));
        }
        if r.targets == 0 && r.manual_only {
            states.insert("T0/c".into(), ClauseState::Manual);
        }
    }
    let clauses = (r.reports > 0).then(|| found(states));
    quality::prove_red(&targets, clauses.as_ref()).map_err(|_| Rejected)?;
    r.proven = true;
    Ok(())
}

pub fn confirm_green(g: &mut GreenProof) -> Outcome {
    some_of(g.now_passing, g.red_clauses)?;
    let red = quality::RedProof {
        violated: (0..u32::try_from(g.red_clauses)?)
            .map(|i| format!("{FILE}#T/v{i}"))
            .collect(),
        ..Default::default()
    };
    let now = found((0..g.red_clauses).map(|i| {
        let state = if i < g.now_passing {
            ClauseState::Passed
        } else {
            ClauseState::Unexercised
        };
        (format!("T/v{i}"), state)
    }));
    if !quality::not_green(&red, &now).is_empty() {
        return Err(Rejected);
    }
    g.accepted = true;
    Ok(())
}

fn change(c: &CoverageChange) -> Result<quality::CoverageChange, Rejected> {
    let (lost, new) = (u32::try_from(c.lost)?, u32::try_from(c.new_unproven)?);
    // Lost ones alternate between "reported, not proven" and "not reported".
    let kept = |i: u32| i.is_multiple_of(2);
    let before = found(
        (0..lost)
            .map(|i| (format!("L/c{i}"), ClauseState::Passed))
            .chain([("K/c".to_string(), ClauseState::Passed)]),
    );
    let now = found(
        (0..lost)
            .filter(|i| kept(*i))
            .map(|i| (format!("L/c{i}"), ClauseState::NoEvidence))
            .chain((0..new).map(|i| (format!("N/c{i}"), ClauseState::Unexercised)))
            .chain([("K/c".to_string(), ClauseState::Passed)]),
    );
    let baselines: BTreeMap<String, Baseline> = before
        .files
        .into_iter()
        .filter(|_| c.has_baseline)
        .map(|(file, clauses)| {
            let baseline = Baseline {
                run_id: "R0".into(),
                commit: "c0".into(),
                file: clauses,
            };
            (file, baseline)
        })
        .collect();
    Ok(quality::change(&baselines, &now, |_| None, |_| true))
}

pub fn report_change(c: &mut CoverageChange) -> Outcome {
    let found = change(c)?;
    if found.baselines.is_empty() {
        return Err(Rejected);
    }
    c.lost_shown = found.lost.len() as i64;
    c.new_unproven_shown = found.new_unproven.len() as i64;
    Ok(())
}

pub fn accept_coverage(c: &mut CoverageChange) -> Outcome {
    let policy = if c.blocks_loss {
        CoveragePolicy::NoLoss
    } else {
        CoveragePolicy::Report
    };
    let mut possible = c.clone();
    possible.lost = c.lost.max(0);
    possible.new_unproven = c.new_unproven.max(0);
    if policy.blocks(&change(&possible)?) {
        return Err(Rejected);
    }
    c.accepted = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claim, claim_eq};

    #[test]
    fn a_target_the_reports_do_not_have_is_not_red() {
        for (targets, targets_reported) in [(2, 1), (3, 2), (1, 0)] {
            let mut r = RedProof {
                broken: 0,
                unexplained: 0,
                reports: 1,
                targets,
                targets_reported,
                violated: 2,
                manual_only: false,
                proven: false,
            };
            claim!(prove_red(&mut r).is_err() && !r.proven, "{r:?}");
        }
    }

    /// Pull request 22: a field was missing in the set-up.
    #[test]
    fn a_test_that_broke_or_does_not_say_why_is_not_red() {
        for (violated, broken, unexplained, proven) in [
            (0, 19, 0, false),
            (0, 0, 23, false),
            (0, 4, 4, false),
            (2, 19, 0, true),
            (1, 0, 22, true),
        ] {
            let mut r = RedProof {
                reports: 1,
                targets: 1,
                targets_reported: 1,
                violated,
                broken,
                unexplained,
                manual_only: false,
                proven: false,
            };
            claim_eq!(prove_red(&mut r).is_ok(), proven, "{r:?}");
            claim_eq!(r.proven, proven, "{r:?}");
        }
    }

    #[test]
    fn a_failure_is_read_as_the_report_explains_it() {
        for (origin, read) in [
            (Origin::Violation, Failure::Violated),
            (Origin::Error, Failure::Broken),
            (Origin::Unattributed, Failure::Broken),
            (Origin::NotTold, Failure::Unexplained),
            (Origin::Unrecognized, Failure::Unexplained),
        ] {
            let mut c = ClauseFailure {
                origin,
                supported: true,
                read: Failure::Violated,
            };
            claim!(read_failure(&mut c).is_ok(), "{c:?}");
            claim_eq!(c.read, read, "{c:?}");
        }
    }

    #[test]
    fn one_clause_that_stays_red_is_enough_to_refuse() {
        for (red_clauses, now_passing) in [(3, 2), (1, 0), (40, 39)] {
            let mut g = GreenProof {
                red_clauses,
                now_passing,
                accepted: false,
            };
            claim!(confirm_green(&mut g).is_err() && !g.accepted, "{g:?}");
        }
    }
}
