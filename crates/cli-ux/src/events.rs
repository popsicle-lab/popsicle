//! `popsicle events`: facts seen for the first time (PDR-026).
//!
//! popsicle tells nobody anything. A tool reads the events from the number it
//! got to, and decides itself what to do. The numbers are this machine's.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use storage::machines::Registry;
use storage::queue::JobState;
use storage::time::now_rfc3339;
use storage::WorkspaceError;

use crate::decisions::{self, Standing};
use crate::next::{next, Next};
use crate::records::{locked, read, write};
use crate::workspace::{load_evidence, LocalWorkspace, RUNS_DIR};

/// Kept for reading on; older ones are forgotten.
const KEPT: usize = 2000;
const JOBS: usize = 200;

pub const READY: &str = "ready";
pub const DECISION_NEEDED: &str = "decision_needed";
pub const DECIDED: &str = "decided";
pub const DECISION_DUE: &str = "decision_due";
pub const CHECK_FINISHED: &str = "check_finished";
pub const MAINLINE_BROKEN: &str = "mainline_broken";

/// Something that holds now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub kind: String,
    /// The same as long as it is the same fact.
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// What can be done about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub at: String,
    #[serde(flatten)]
    pub fact: Fact,
}

/// What was seen last time, and the events so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub last: u64,
    /// Facts that held last time, with their kind.
    pub holding: BTreeMap<String, String>,
    pub events: Vec<Event>,
}

/// Note what holds now, of the kinds that were looked at.
///
/// `cli-ux/coordination#ReportEvent`.
pub fn observe(ledger: &mut Ledger, facts: &[Fact], kinds: &[&str], at: &str) {
    let now: BTreeMap<&str, &str> = facts
        .iter()
        .map(|f| (f.id.as_str(), f.kind.as_str()))
        .collect();
    ledger
        .holding
        .retain(|id, kind| !kinds.contains(&kind.as_str()) || now.contains_key(id.as_str()));
    for fact in facts {
        if ledger.holding.contains_key(&fact.id) {
            continue;
        }
        ledger.holding.insert(fact.id.clone(), fact.kind.clone());
        ledger.last += 1;
        ledger.events.push(Event {
            seq: ledger.last,
            at: at.into(),
            fact: fact.clone(),
        });
    }
    let surplus = ledger.events.len().saturating_sub(KEPT);
    ledger.events.drain(..surplus);
}

fn ready(store: &LocalWorkspace) -> Result<Vec<Fact>, WorkspaceError> {
    let Next::Do { offer, others, .. } = next(store, None, None)? else {
        return Ok(Vec::new());
    };
    let all = std::iter::once(*offer).chain(others);
    Ok(all
        .map(|o| Fact {
            kind: READY.into(),
            // Another stage of the same run is something else to do.
            id: format!("ready:{}:{}", o.command, o.stage.as_deref().unwrap_or("")),
            text: format!("{} ({})", o.title, o.why),
            issue: o.issue,
            run_id: o.run_id,
            // Nobody should run what the user has not agreed to.
            command: (!o.outward).then_some(o.command),
        })
        .collect())
}

fn questions(store: &LocalWorkspace) -> Result<Vec<Fact>, WorkspaceError> {
    let mut out = Vec::new();
    for d in decisions::list(&store.workspace)? {
        let show = format!("popsicle decision show {}", d.id);
        let fact = |kind: &str, text: String| Fact {
            kind: kind.into(),
            id: format!("{kind}:{}", d.id),
            text,
            issue: d.issues.first().cloned(),
            run_id: None,
            command: Some(show.clone()),
        };
        match d.standing {
            Standing::Asked => out.push(fact(DECISION_NEEDED, d.question.clone())),
            Standing::Shelved if decisions::is_due(store, &d) => {
                out.push(fact(DECISION_DUE, d.question.clone()));
            }
            Standing::Shelved => {}
            Standing::Decided => {
                let chosen = d.choice.and_then(|c| d.options.get(c as usize - 1));
                let chosen = chosen.map(String::as_str).unwrap_or_default();
                let text = format!("{}: {chosen} ({})", d.question, d.decided_by);
                out.push(fact(DECIDED, text));
            }
        }
    }
    Ok(out)
}

/// The last result of each check of each run, and finished background jobs.
fn checks(store: &LocalWorkspace) -> Result<Vec<Fact>, WorkspaceError> {
    let mut out = Vec::new();
    let mut runs: Vec<String> = std::fs::read_dir(store.workspace.state.join(RUNS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            Some(name.strip_suffix(".evidence.json")?.to_string())
        })
        .collect();
    runs.sort();
    for run in runs {
        let mut last = BTreeMap::new();
        for c in load_evidence(&store.workspace, &run).checks {
            last.insert((c.stage.clone(), c.check.clone()), c);
        }
        let issue = store.issue_key_for_run(&run);
        out.extend(last.into_values().map(|c| Fact {
            kind: CHECK_FINISHED.into(),
            id: format!("check:{run}:{}:{}:{}", c.stage, c.check, c.finished_at),
            text: format!("{} {} in `{}`", c.check, c.status, c.stage),
            issue: issue.clone(),
            run_id: Some(run.clone()),
            command: None,
        }));
    }
    let home = crate::global_config::global_home()?;
    if let Some(registry) = Registry::open_existing(&home)? {
        let workspace_id = storage::remote::config::workspace_id_of(&store.workspace.state);
        for job in registry.finished_jobs(JOBS)? {
            if job.work.workspace_id != workspace_id || job.state != JobState::Done {
                continue;
            }
            let w = &job.work;
            let how = job
                .outcome
                .map(|o| serde_json::to_value(o).unwrap_or_default());
            let how = how.as_ref().and_then(|h| h.as_str()).unwrap_or("unknown");
            out.push(Fact {
                kind: CHECK_FINISHED.into(),
                id: format!("job:{}:{}", job.id, job.attempts.len()),
                text: format!("background check {} {how} in `{}`", w.check, w.stage),
                issue: Some(w.issue_key.clone()).filter(|k| !k.is_empty()),
                run_id: Some(w.run_id.clone()),
                command: Some(format!(
                    "popsicle pipeline stage complete {} --run {}",
                    w.stage, w.run_id
                )),
            });
        }
    }
    Ok(out)
}

fn mainline(store: &LocalWorkspace) -> Result<Vec<Fact>, WorkspaceError> {
    let host = crate::github::GitHub::open(&store.workspace.root)?;
    let seen = crate::mainline::look(&host, store)?;
    let health = seen["health"].as_array().into_iter().flatten();
    Ok(health
        .filter(|h| h["state"] == "failed")
        .map(|h| {
            let text = |k: &str| h[k].as_str().unwrap_or("?");
            Fact {
                kind: MAINLINE_BROKEN.into(),
                id: format!("mainline:{}:{}", text("check"), text("first_bad")),
                text: format!("{} fails since {}", text("check"), text("first_bad")),
                issue: None,
                run_id: None,
                command: Some("popsicle mainline".into()),
            }
        })
        .collect())
}

fn ledger_path(store: &LocalWorkspace) -> PathBuf {
    store.workspace.state.join("events.json")
}

/// Look, note, and return the events after `since` and the last number.
pub fn since(
    store: &LocalWorkspace,
    since: u64,
    with_mainline: bool,
) -> Result<(Vec<Event>, u64), WorkspaceError> {
    let mut kinds = vec![
        READY,
        DECISION_NEEDED,
        DECIDED,
        DECISION_DUE,
        CHECK_FINISHED,
    ];
    let finished = checks(store)?;
    let mut facts = [ready(store)?, questions(store)?, finished.clone()].concat();
    if with_mainline {
        kinds.push(MAINLINE_BROKEN);
        facts.extend(mainline(store)?);
    }
    let path = ledger_path(store);
    let ledger = locked(&store.workspace, || {
        let known: Option<Ledger> = read(&path)?;
        let mut ledger = known.clone().unwrap_or_else(|| Ledger {
            // What was checked before anybody asked is no news.
            holding: finished
                .iter()
                .map(|f| (f.id.clone(), f.kind.clone()))
                .collect(),
            ..Default::default()
        });
        observe(&mut ledger, &facts, &kinds, &now_rfc3339());
        if known.as_ref() != Some(&ledger) {
            write(&path, &ledger)?;
        }
        Ok(ledger)
    })?;
    if since > ledger.last {
        return Err(WorkspaceError::InvalidState(format!(
            "events:there is no event {since} on this machine, the last one is {}; numbers are not shared between machines",
            ledger.last
        )));
    }
    let oldest = ledger.events.first().map_or(ledger.last + 1, |e| e.seq);
    if since > 0 && since + 1 < oldest {
        return Err(WorkspaceError::InvalidState(format!(
            "events:the events after {since} are no longer kept; start again without --since"
        )));
    }
    let new = ledger.events.into_iter().filter(|e| e.seq > since);
    Ok((new.collect(), ledger.last))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: &str, kind: &str) -> Fact {
        Fact {
            kind: kind.into(),
            id: id.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_fact_is_news_once_until_it_is_gone_and_comes_back() {
        let mut l = Ledger::default();
        let (a, b) = (fact("a", READY), fact("b", MAINLINE_BROKEN));
        observe(
            &mut l,
            &[a.clone(), b.clone()],
            &[READY, MAINLINE_BROKEN],
            "1",
        );
        observe(
            &mut l,
            std::slice::from_ref(&a),
            &[READY, MAINLINE_BROKEN],
            "2",
        );
        assert_eq!(l.events.len(), 2);
        // `b` was seen to be over; `a` was not looked at.
        observe(&mut l, std::slice::from_ref(&b), &[MAINLINE_BROKEN], "3");
        observe(&mut l, std::slice::from_ref(&a), &[READY], "4");
        let seen: Vec<(u64, &str)> = l.events.iter().map(|e| (e.seq, &*e.fact.id)).collect();
        assert_eq!(seen, [(1, "a"), (2, "b"), (3, "b")]);
    }

    #[test]
    fn numbers_go_on_when_old_events_are_forgotten() {
        let mut l = Ledger::default();
        for i in 0..KEPT + 5 {
            observe(&mut l, &[fact(&i.to_string(), READY)], &[READY], "");
        }
        assert_eq!((l.events.len(), l.last), (KEPT, KEPT as u64 + 5));
        assert_eq!(l.events[0].seq, 6);
    }
}
