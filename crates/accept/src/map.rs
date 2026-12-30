//! `map.intent` on the product map and the groups of requirement changes.

use std::collections::BTreeMap;

use cli_ux::intent_artifacts::ClauseState;
use cli_ux::product_map::{self, Found, Head, Shown};
use cli_ux::project_config::AgentLanguage;
use serde_json::{json, Value};

use crate::artifacts::fixture;
use crate::{some_of, Outcome, Rejected};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    Holding,
    Violating,
    Undecided,
}

#[derive(Debug, Clone)]
pub struct ClauseView {
    pub has_evidence: bool,
    pub found: Finding,
    pub same_commit: bool,
    pub shown: Shown,
    pub marked_current: bool,
}

#[derive(Debug, Clone)]
pub struct RuleGroup {
    pub clauses: i64,
    pub holding: i64,
    pub violated: i64,
    pub verdict: Shown,
}

#[derive(Debug, Clone)]
pub struct RuleList {
    pub readable: bool,
    pub rules: i64,
    pub promised: i64,
    pub under_promise: i64,
    pub unclassified: i64,
}

#[derive(Debug, Clone)]
pub struct ChangeList {
    pub refusing: i64,
    pub weaker: i64,
    pub stronger: i64,
    pub undetermined: i64,
    pub refusing_shown: i64,
    pub weaker_shown: i64,
    pub stronger_shown: i64,
    pub undetermined_shown: i64,
}

/// Every way a clause can end up in this finding has to look the same.
fn states(finding: Finding) -> &'static [ClauseState] {
    match finding {
        Finding::Holding => &[ClauseState::Passed],
        Finding::Violating => &[ClauseState::Failed],
        Finding::Undecided => &[
            ClauseState::Unexercised,
            ClauseState::Manual,
            ClauseState::NoEvidence,
            ClauseState::Unknown,
            ClauseState::Blocked,
            ClauseState::Skipped,
        ],
    }
}

pub fn show_clause(c: &mut ClauseView) -> Outcome {
    let head = Head {
        commit: Some("c1".into()),
        dirty: false,
    };
    let found = |state, commit: &str, dirty| Found {
        state,
        run_id: "R1".into(),
        commit: commit.into(),
        dirty,
    };
    // Not on the current commit: another one, or either side has changes.
    let dirty_head = Head {
        dirty: true,
        ..head.clone()
    };
    let mut seen = Vec::new();
    for state in states(c.found) {
        if !c.has_evidence {
            seen.push(product_map::show(None, &head));
        } else if c.same_commit {
            seen.push(product_map::show(Some(&found(*state, "c1", false)), &head));
        } else {
            seen.push(product_map::show(Some(&found(*state, "c0", false)), &head));
            seen.push(product_map::show(Some(&found(*state, "c1", true)), &head));
            seen.push(product_map::show(
                Some(&found(*state, "c1", false)),
                &dirty_head,
            ));
        }
    }
    let first = seen[0];
    assert!(seen.iter().all(|s| *s == first), "{seen:?}");
    (c.shown, c.marked_current) = first;
    Ok(())
}

pub fn summarize(g: &mut RuleGroup) -> Outcome {
    let holding = some_of(g.holding, g.clauses)?;
    let violated = some_of(g.violated, g.clauses - g.holding)?;
    let rest = u32::try_from(g.clauses)? - holding - violated;
    let counts = BTreeMap::from([
        (Shown::Holds, holding),
        (Shown::Violated, violated),
        (Shown::NoEvidence, rest / 2),
        (Shown::Unproven, rest - rest / 2),
    ]);
    g.verdict = product_map::summarize(&counts).ok_or(Rejected)?;
    Ok(())
}

pub fn place(l: &mut RuleList) -> Outcome {
    let (promised, rules) = (some_of(l.promised, l.rules)?, u32::try_from(l.rules)?);
    let name = |i: u32| format!("Rule{i}");
    // Two promises share what they claim, in part and in another file.
    let goal = |from: u32| json!({"name": format!("G{from}"), "realized_by": (from..promised).map(name).collect::<Vec<_>>()});
    let rule = |i| json!({"name": name(i), "clauses": [], "annotations": []});
    let artifact = json!({
        "kind": "intent.symbols",
        "schema_version": if l.readable { 1 } else { 99 },
        "tool": {"name": "intent", "version": "0.5.0"},
        "files": [
            {"file": "goals.intent", "goals": [goal(0), goal(1)], "intents": [], "safeties": []},
            {
                "file": "rules.intent",
                "goals": [],
                "intents": (0..rules).filter(|i| i % 3 != 2).map(rule).collect::<Vec<_>>(),
                "safeties": (0..rules).filter(|i| i % 3 == 2).map(rule).collect::<Vec<_>>(),
            },
        ],
    });
    let placed = product_map::place(&artifact)?;
    l.under_promise = placed.promised.len() as i64;
    l.unclassified = placed.unclassified.len() as i64;
    Ok(())
}

pub fn group(c: &mut ChangeList) -> Outcome {
    let mut artifact = fixture("impact.json");
    let all = artifact["diff"]["changes"].take();
    let sample = |is: &dyn Fn(&Value) -> bool| {
        let all = all.as_array().expect("changes");
        all.iter().find(|c| is(c)).cloned().expect("sample")
    };
    let mut changes = Vec::new();
    for (count, sample) in [
        (
            c.refusing,
            sample(&|c| c["precondition"]["direction"] == "tighter"),
        ),
        (c.weaker, sample(&|c| c["kind"] == "removed")),
        (c.stronger, sample(&|c| c["kind"] == "added")),
        (
            c.undetermined,
            sample(&|c| c["precondition"]["direction"] == "undetermined"),
        ),
    ] {
        changes.extend((0..u32::try_from(count)?).map(|i| {
            let mut change = sample.clone();
            change["name"] = format!("Rule{i}").into();
            change
        }));
    }
    artifact["diff"]["changes"] = changes.into();
    let groups = cli_ux::spec_changes::groups(&artifact, AgentLanguage::En);
    c.refusing_shown = groups.refuses.len() as i64;
    c.weaker_shown = groups.weaker.len() as i64;
    c.stronger_shown = groups.stronger.len() as i64;
    c.undetermined_shown = groups.undetermined.len() as i64;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_without_a_promise_is_listed_on_its_own() {
        for (rules, promised) in [(7, 5), (3, 0), (4, 4)] {
            let mut l = RuleList {
                readable: true,
                rules,
                promised,
                under_promise: 0,
                unclassified: 0,
            };
            place(&mut l).expect("readable");
            assert_eq!(
                (l.under_promise, l.unclassified),
                (promised, rules - promised)
            );
        }
    }

    #[test]
    fn one_clause_without_evidence_is_enough_for_unproven() {
        for (clauses, holding, violated, verdict) in [
            (5, 4, 0, Shown::Unproven),
            (5, 5, 0, Shown::Holds),
            (5, 4, 1, Shown::Violated),
            (1, 0, 0, Shown::Unproven),
        ] {
            let mut g = RuleGroup {
                clauses,
                holding,
                violated,
                verdict: Shown::NoEvidence,
            };
            summarize(&mut g).expect("counted");
            assert_eq!(g.verdict, verdict, "{g:?}");
        }
    }

    #[test]
    fn a_finding_is_current_only_on_its_own_clean_commit() {
        for finding in [Finding::Holding, Finding::Violating, Finding::Undecided] {
            for same_commit in [true, false] {
                let mut c = ClauseView {
                    has_evidence: true,
                    found: finding,
                    same_commit,
                    shown: Shown::NoEvidence,
                    marked_current: !same_commit,
                };
                show_clause(&mut c).expect("shown");
                assert_eq!(c.marked_current, same_commit, "{c:?}");
                assert_ne!(c.shown, Shown::NoEvidence, "{c:?}");
            }
        }
    }

    #[test]
    fn every_group_lists_all_of_its_changes() {
        let mut c = ChangeList {
            refusing: 2,
            weaker: 3,
            stronger: 1,
            undetermined: 4,
            refusing_shown: 0,
            weaker_shown: 0,
            stronger_shown: 0,
            undetermined_shown: 0,
        };
        group(&mut c).expect("grouped");
        assert_eq!((c.refusing_shown, c.weaker_shown), (2, 3), "{c:?}");
        assert_eq!((c.stronger_shown, c.undetermined_shown), (1, 4), "{c:?}");
    }
}
