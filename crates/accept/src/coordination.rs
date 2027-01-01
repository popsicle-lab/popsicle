//! `coordination.intent` on decisions, events, the wrap-up and traces.

use std::collections::BTreeMap;

use cli_ux::decisions::{self, Question};
use cli_ux::events::{self, Fact as Seen, Ledger};
use cli_ux::gate::{evaluate_stage_gates, GateContext};
use cli_ux::project_config::CheckBinding;
use cli_ux::workspace::RunEvidence;
use cli_ux::wrapup::{self, Answer, Pull};
use cli_ux::LocalWorkspace;
use skill_runtime::GateSpec;
use storage::WorkspaceStore;

use crate::artifacts::{check, fixture};
use crate::{git, served, Dir, Outcome, Rejected};

pub use cli_ux::decisions::Standing;

#[derive(Debug, Clone)]
pub struct Decision {
    pub standing: Standing,
    pub named: bool,
    pub choice: i64,
    pub options: i64,
    pub same_session: bool,
    pub marked_self_answered: bool,
    pub reason_given: bool,
    pub condition_given: bool,
}

#[derive(Debug, Clone)]
pub struct Issue {
    pub undecided: i64,
    pub proceeds: bool,
}

#[derive(Debug, Clone)]
pub struct Fact {
    pub holds: bool,
    pub known: bool,
    pub events: i64,
}

#[derive(Debug, Clone)]
pub struct Review {
    pub authenticated: bool,
    pub is_author: bool,
    pub on_current_head: bool,
    pub approves: bool,
    pub counted: bool,
}

#[derive(Debug, Clone)]
pub struct Delivery {
    pub stages_done: bool,
    pub committed: bool,
    pub verified: bool,
    pub way: DeliveryPolicy,
    pub pushed: bool,
    pub merged: bool,
    pub undecided: i64,
    pub reviewed: bool,
    pub finished: bool,
}

#[derive(Debug, Clone)]
pub struct Traces {
    pub readable: bool,
    pub found: i64,
    pub search_done: bool,
    pub reproduced: i64,
    pub replay_done: bool,
    pub passed: bool,
    pub clauses_proven: i64,
}

struct World {
    _dir: Dir,
    store: LocalWorkspace,
}

impl World {
    fn new() -> Self {
        let dir = Dir::new("coordination");
        let root = dir.0.join("repo");
        for d in ["products/demo", ".popsicle/pipelines"] {
            std::fs::create_dir_all(root.join(d)).expect("dir");
        }
        cli_ux::test_support::write_project_yaml(&root, "");
        std::fs::write(
            root.join(".popsicle/pipelines/one.pipeline.yaml"),
            "name: one\ndescription: d\nstages:\n  - {name: work, description: d}\n",
        )
        .expect("pipeline");
        let store = LocalWorkspace::open_at(root).expect("store");
        Self { _dir: dir, store }
    }

    fn issue(&mut self) -> String {
        self.store
            .create_issue(
                "technical",
                "t",
                "demo",
                Some("one"),
                "medium",
                "",
                &[],
                &[],
            )
            .expect("issue")
            .key
    }

    fn question(&self, issue: &str, options: i64) -> Question {
        Question {
            question: "which?".into(),
            options: (0..options.clamp(0, 5)).map(|i| format!("o{i}")).collect(),
            issues: vec![issue.into()],
            ..Default::default()
        }
    }
}

/// A decision in the state `d` says, asked by the session `asker`.
fn stand(w: &mut World, d: &Decision) -> Result<String, Rejected> {
    let key = w.issue();
    // Deciding or shelving as set-up needs something to choose from.
    let options = if d.standing == Standing::Decided {
        d.options.max(1)
    } else {
        d.options
    };
    let asked = decisions::ask(&w.store, &w.question(&key, options), Some("asker"))?;
    match d.standing {
        Standing::Asked => {}
        Standing::Shelved => {
            decisions::shelve(&w.store, &asked.id, "why", "when", None).expect("set-up");
        }
        Standing::Decided => {
            decisions::answer(&w.store, &asked.id, 1, "x", "", None).expect("set-up");
        }
    }
    Ok(asked.id)
}

pub fn answer(d: &mut Decision, option: i64) -> Outcome {
    let mut w = World::new();
    let id = stand(&mut w, d)?;
    let by = if d.named { "somebody" } else { "" };
    let session = if d.same_session { "asker" } else { "other" };
    let option = u32::try_from(option)?;
    let decided = decisions::answer(&w.store, &id, option, by, "", Some(session))?;
    d.standing = decided.standing;
    d.choice = i64::from(decided.choice.unwrap_or(0));
    d.marked_self_answered = decided.self_answered;
    Ok(())
}

pub fn shelve(d: &mut Decision) -> Outcome {
    let mut w = World::new();
    let id = stand(&mut w, d)?;
    let reason = if d.reason_given { "why" } else { " " };
    let until = if d.condition_given { "when" } else { "" };
    d.standing = decisions::shelve(&w.store, &id, reason, until, None)?.standing;
    Ok(())
}

pub fn work(i: &mut Issue) -> Outcome {
    let mut w = World::new();
    let key = w.issue();
    let undecided = u32::try_from(i.undecided)?.min(3);
    for n in 0..undecided {
        let q = w.question(&key, 2);
        let asked = decisions::ask(&w.store, &q, None).expect("set-up");
        if n == 1 {
            decisions::shelve(&w.store, &asked.id, "why", "when", None).expect("set-up");
        }
    }
    let run = w.store.start_issue(&key, "", "")?.run_id;
    w.store.complete_stage("work", &run, false)?;
    i.proceeds = w.store.active_run_id(&key)?.is_none();
    Ok(())
}

pub fn report(f: &mut Fact) -> Outcome {
    let fact = Seen {
        kind: "ready".into(),
        id: "ready:X".into(),
        ..Default::default()
    };
    let mut ledger = Ledger::default();
    let look = |ledger: &mut Ledger, holds: bool| {
        let facts = if holds { vec![fact.clone()] } else { vec![] };
        events::observe(ledger, &facts, &["ready"], "");
    };
    if f.known {
        look(&mut ledger, true);
    }
    let before = ledger.events.len();
    look(&mut ledger, f.holds);
    f.events += (ledger.events.len() - before) as i64;
    // Known now: seeing it once more says nothing.
    let now = ledger.events.len();
    look(&mut ledger, true);
    f.known = ledger.events.len() == now;
    Ok(())
}

fn pull(r: &Review) -> Pull {
    let by = match (r.authenticated, r.is_author) {
        (false, _) => "",
        (_, true) => "writer",
        _ => "reviewer",
    };
    Pull {
        head: "h1".into(),
        authors: vec!["opener".into(), "writer".into()],
        reviews: vec![wrapup::Review {
            by: by.into(),
            approves: r.approves,
            commit: if r.on_current_head { "h1" } else { "h0" }.into(),
        }],
        ..Default::default()
    }
}

pub fn count_review(r: &mut Review) -> Outcome {
    if wrapup::unreviewed(&pull(r)).is_some() {
        return Err(Rejected);
    }
    r.counted = true;
    Ok(())
}

fn joint(verified: bool, before: bool) -> Joint {
    match (verified, before) {
        (true, _) => Joint::Applies {
            commit: "h1".into(),
        },
        (false, true) => Joint::Before {
            commit: "h0".into(),
            status: "passed".into(),
            commits: Some(1),
            why: Vec::new(),
        },
        (false, false) => Joint::Never,
    }
}

pub use cli_ux::delivery::{Joint, Phase};
pub use cli_ux::project_config::DeliveryPolicy;

#[derive(Debug, Clone)]
pub struct DeliveryFacts {
    pub stages_done: bool,
    pub known: bool,
    pub committed: bool,
    pub verified: bool,
    pub verified_before: bool,
    pub way: DeliveryPolicy,
    pub pushed: bool,
    pub asked: bool,
    pub has_pull: bool,
    pub checks_passed: bool,
    pub approved: bool,
    pub merged: bool,
    pub undecided: i64,
    pub closed: bool,
    pub phase: Phase,
}

pub fn place_delivery(f: &mut DeliveryFacts) -> Outcome {
    let undecided = u32::try_from(f.undecided)?.min(3);
    let checks = wrapup::Checks {
        running: (!f.checks_passed)
            .then(|| "ci".into())
            .into_iter()
            .collect(),
        failed: Vec::new(),
    };
    let found = Pull {
        state: if f.merged { "closed" } else { "open" }.into(),
        merged: f.merged,
        checks: Some(checks),
        ..pull(&Review {
            authenticated: true,
            is_author: !f.approved,
            on_current_head: true,
            approves: true,
            counted: false,
        })
    };
    let seen = wrapup::Seen {
        open_stages: Some((!f.stages_done).then(|| "s".into()).into_iter().collect()),
        uncommitted: f.known.then_some(!f.committed),
        unpushed: f.known.then_some(u64::from(!f.pushed)),
        // One that is merged is there.
        pull: f.asked.then(|| (f.has_pull || f.merged).then_some(found)),
        may_merge: Some(true),
        undecided: Some((0..undecided).map(|i| format!("d-{i}")).collect()),
        review_required: true,
        policy: f.way,
        joint: joint(f.verified, f.verified_before),
        since_merge: 0,
        closed: f.closed,
    };
    f.phase = cli_ux::delivery::phase(&seen);
    Ok(())
}

pub fn finish(d: &mut Delivery) -> Outcome {
    let undecided = u32::try_from(d.undecided)?.min(3);
    let pull = Pull {
        merged: d.merged,
        ..pull(&Review {
            authenticated: true,
            is_author: !d.reviewed,
            on_current_head: true,
            approves: true,
            counted: false,
        })
    };
    let seen = wrapup::Seen {
        open_stages: Some(if d.stages_done {
            vec![]
        } else {
            vec!["s".into()]
        }),
        uncommitted: Some(!d.committed),
        unpushed: Some(u64::from(!d.pushed)),
        pull: Some(Some(pull)),
        may_merge: Some(true),
        undecided: Some((0..undecided).map(|i| format!("d-{i}")).collect()),
        review_required: true,
        policy: d.way,
        joint: joint(d.verified, true),
        ..Default::default()
    };
    let items = wrapup::items(&seen);
    if items.is_empty() || items.iter().any(|i| i.answer != Answer::Good) {
        return Err(Rejected);
    }
    d.finished = true;
    Ok(())
}

pub fn accept_traces(t: &mut Traces) -> Outcome {
    let (found, reproduced) = (u32::try_from(t.found)?, u32::try_from(t.reproduced)?);
    let mut exploration = fixture(if found > 0 {
        "explore-violated.json"
    } else {
        "explore-none.json"
    });
    // Nothing was left out on purpose.
    exploration["without"] = serde_json::json!([]);
    if !t.search_done {
        exploration["verdict"] = "resource-exhausted".into();
        exploration["complete"] = false.into();
    }
    if !t.readable {
        exploration["schema_version"] = 99.into();
    }
    let mut replay = fixture(if reproduced > 0 {
        "replay-reproduced.json"
    } else {
        "replay-clean.json"
    });
    if !t.replay_done {
        replay["replays"][0]["verdict"] = "error".into();
    }
    let acceptance = fixture("pass.json");
    let proven = |reports: &[serde_json::Value]| {
        let record = check(reports, true);
        let clauses = record.acceptance.as_ref().map_or(0, |a| a.passed);
        (record, i64::from(clauses))
    };
    let (_, before) = proven(std::slice::from_ref(&acceptance));
    let (record, after) = proven(&[acceptance, exploration, replay]);
    if record.status != "passed" {
        return Err(Rejected);
    }
    t.clauses_proven += after - before;
    t.passed = record.traces.is_some();
    Ok(())
}

#[derive(Debug, Clone)]
pub struct ReplayList {
    pub checks: i64,
    pub runs_each: i64,
    pub listed: i64,
}

/// Checks that really run and hand in intent-lang's own artifacts, in turn.
pub fn list_replays(l: &mut ReplayList) -> Outcome {
    let checks = u32::try_from(l.checks)?.min(4);
    let runs = u32::try_from(l.runs_each)?.min(3);
    if runs == 0 {
        return Err(Rejected);
    }
    let dir = Dir::new("replays");
    let (root, state, src) = (dir.0.join("repo"), dir.0.join("state"), dir.0.join("src"));
    for d in [&root, &state.join("runs"), &src] {
        std::fs::create_dir_all(d).expect("dir");
    }
    git(&root, &["init", "-q"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "one"]);
    for name in ["explore-violated.json", "replay-clean.json"] {
        let mut artifact = fixture(name);
        artifact["file"] = "products/shop/intents/estop.intent".into();
        std::fs::write(src.join(name), artifact.to_string()).expect("artifact");
    }
    let binding = CheckBinding {
        run: Some(format!("cp {}/*.json {{evidence_dir}}/", src.display())),
        ..Default::default()
    };
    let bound = (0..checks).map(|i| (format!("traces-{i}"), binding.clone()));
    let bound: BTreeMap<String, CheckBinding> = bound.collect();
    for turn in 0..runs {
        for name in bound.keys() {
            let run_id = format!("R{turn}-{name}");
            let ctx = GateContext {
                root: &root,
                state_dir: &state,
                product: "shop",
                run_id: &run_id,
                stage: "study",
                base_sha: "",
                checks: &bound,
                machine: None,
                finished: Vec::new(),
                no_reuse: false,
            };
            let gate = GateSpec::Check(name.clone());
            let report = evaluate_stage_gates(&ctx, &[gate]).remove(0);
            let record = report.record.expect("record");
            assert_eq!(record.status, "passed", "{}", record.detail);
            let evidence = RunEvidence {
                run_id: run_id.clone(),
                checks: vec![record],
            };
            let path = state.join("runs").join(format!("{run_id}.evidence.json"));
            std::fs::write(path, serde_json::to_vec(&evidence).expect("json")).expect("record");
        }
    }
    let found = cli_ux::traces::of_product(&root, &state, "shop")?;
    let searches = found["searches"].as_array().expect("searches");
    let one = usize::from(checks > 0);
    served(searches.len() == one, "one model, and not one search")?;
    let replays: Vec<_> = searches
        .iter()
        .flat_map(|s| s["replayed"].as_array().expect("replays"))
        .collect();
    // More than four are as four.
    l.listed = replays.len() as i64 + (l.checks - i64::from(checks));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claim, claim_eq};

    #[test]
    fn no_check_hides_the_replay_of_another() {
        for (checks, runs_each) in [(1, 1), (2, 1), (1, 3), (3, 2), (0, 1)] {
            let mut l = ReplayList {
                checks,
                runs_each,
                listed: -1,
            };
            list_replays(&mut l).expect("listed");
            claim_eq!(l.listed, checks, "{l:?}");
        }
    }

    #[test]
    fn an_answer_by_the_asking_session_is_marked_and_only_that() {
        for same_session in [true, false] {
            let mut d = Decision {
                standing: Standing::Asked,
                named: true,
                choice: 0,
                options: 2,
                same_session,
                marked_self_answered: !same_session,
                reason_given: false,
                condition_given: false,
            };
            answer(&mut d, 1).expect("answered");
            claim_eq!(d.marked_self_answered, same_session);
        }
    }

    #[test]
    fn a_fact_that_goes_on_is_reported_once() {
        for (holds, known, events) in [
            (true, false, 1),
            (true, true, 0),
            (false, true, 0),
            (false, false, 0),
        ] {
            let mut f = Fact {
                holds,
                known,
                events: 0,
            };
            report(&mut f).expect("looked");
            claim_eq!((f.events, f.known), (events, holds), "{holds} {known}");
        }
    }

    #[test]
    fn a_shelved_question_still_holds_its_issue_up() {
        for undecided in [1, 2] {
            let mut i = Issue {
                undecided,
                proceeds: false,
            };
            claim!(work(&mut i).is_err() && !i.proceeds);
        }
    }
}
