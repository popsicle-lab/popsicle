//! `popsicle next`: what to do now, whom to wait for, or that nothing is left
//! (PDR-023). It looks at issues, runs and directories, and at what is left of
//! a topic whose issues are done (PDR-032); never at sessions beyond who
//! claimed a stage. It answers at once: GitHub is not asked.

use std::path::Path;

use serde::Serialize;
use serde_json::json;
use storage::machines::Registry;
use storage::WorkspaceError;

use crate::delivery::Phase;
use crate::reason::Reason;
use crate::topics::{self, Topic, Unmet};
use crate::workspace::{current_session_id, LocalWorkspace};
use crate::wrapup::{gather, Ask};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub issue: Option<String>,
    pub topic: Option<String>,
    pub title: String,
    pub run_id: Option<String>,
    pub stage: Option<String>,
    /// Where to do it, when not here.
    pub directory: Option<String>,
    pub command: String,
    pub why: String,
    pub reason: Reason,
    /// It changes something outside this machine: the user has to agree first.
    pub outward: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Waiting {
    /// Empty when it is the topic that waits.
    pub issue: String,
    pub topic: Option<String>,
    pub title: String,
    pub priority: String,
    pub why: String,
    pub reason: Reason,
    /// Looks again at what it waits for.
    pub command: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Next {
    /// Do the first one; `others` can be done as well.
    Do {
        offer: Box<Offer>,
        others: Vec<Offer>,
        waiting: Vec<Waiting>,
    },
    Wait {
        waiting: Vec<Waiting>,
    },
    None,
}

/// What stands in the way of an issue, or how to go on with it.
enum Finding {
    Offer(Rank, Box<Offer>),
    Waiting(Reason),
    /// It has done its part; the rest is its topic's.
    Topic,
}

/// What is left of a topic whose members are done.
enum Left {
    Offer(Rank, Box<Offer>),
    Waiting(Box<Waiting>),
}

/// Under way first, then a topic ready to be verified, then new work by
/// priority; within one, by age.
type Rank = (u8, u8);

fn priority_rank(priority: &str) -> u8 {
    ["critical", "high", "medium", "low"]
        .iter()
        .position(|p| *p == priority)
        .unwrap_or(2) as u8
}

/// Who writes in `path` now, other than `issue`.
fn writer(
    store: &LocalWorkspace,
    path: &str,
    issue: &str,
) -> Result<Option<String>, WorkspaceError> {
    let home = crate::global_config::global_home()?;
    let Some(registry) = Registry::open_existing(&home)? else {
        return Ok(None);
    };
    let path = std::fs::canonicalize(path)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.to_string());
    let holder = registry.worktree(&path)?.and_then(|t| t.holder);
    Ok(holder
        .filter(|h| h.issue_key != issue && store.run_is_open(&h.run_id).unwrap_or(true))
        .map(|h| h.issue_key))
}

fn waits_for_decision(open: &[crate::decisions::Decision]) -> Reason {
    let asked: Vec<_> = open.iter().map(|d| &d.question).collect();
    let text = format!("a decision: {}", crate::decisions::describe(open));
    Reason::new("decision", json!({ "questions": asked }), text)
}

fn waits_for_issues(unmet: &[Unmet]) -> Reason {
    let keys: Vec<_> = unmet.iter().map(|u| &u.issue).collect();
    Reason::new(
        "issues",
        json!({ "issues": keys }),
        topics::describe_unmet(unmet),
    )
}

fn someone_writes(other: &str, path: &str) -> Reason {
    Reason::new(
        "writing",
        json!({ "issue": other, "path": path }),
        format!("{other} is writing in {path}"),
    )
}

/// The directory of a run is on another machine, or gone.
pub(crate) fn elsewhere(path: &str, topic: Option<&Topic>) -> Reason {
    let machine = topic
        .and_then(|t| t.place.as_ref())
        .filter(|p| p.path == path)
        .map(topics::machine_name);
    let on = machine
        .as_ref()
        .map_or(String::new(), |m| format!(" ({m})"));
    Reason::new(
        "elsewhere",
        json!({ "path": path, "machine": machine }),
        format!("it is worked on in {path}{on}, which is not on this machine"),
    )
}

fn look_at(
    store: &LocalWorkspace,
    issue: &storage::IssueRow,
    topic: Option<&Topic>,
) -> Result<Finding, WorkspaceError> {
    let key = &issue.key;
    let place = topic.and_then(|t| t.place.as_ref()).map(|p| p.path.clone());
    let offer = |command: String, reason: Reason| {
        Box::new(Offer {
            issue: Some(key.clone()),
            topic: topic.map(|t| t.id.clone()),
            title: issue.title.clone(),
            run_id: None,
            stage: None,
            directory: None,
            command,
            why: reason.text.clone(),
            reason,
            outward: false,
        })
    };
    let undecided = crate::decisions::holding_up(&store.workspace, key)?;
    let Some(run) = store.active_run_id(key)? else {
        if !store.run_ids_for_issue(key).is_empty() {
            let command = format!("popsicle issue close {key}");
            let why = Reason::new("stages_done", json!({}), "every stage is completed");
            return Ok(Finding::Offer((0, 0), offer(command, why)));
        }
        let unmet = topics::unmet(store, key)?;
        if !unmet.is_empty() {
            return Ok(Finding::Waiting(waits_for_issues(&unmet)));
        }
        if !undecided.is_empty() {
            return Ok(Finding::Waiting(waits_for_decision(&undecided)));
        }
        if let Some(path) = &place {
            if let Some(other) = writer(store, path, key)? {
                return Ok(Finding::Waiting(someone_writes(&other, path)));
            }
        }
        let rank = (2, priority_rank(&issue.priority));
        let command = format!("popsicle issue start {key}");
        return Ok(Finding::Offer(
            rank,
            offer(command, Reason::new("ready", json!({}), "ready to start")),
        ));
    };
    if !undecided.is_empty() {
        return Ok(Finding::Waiting(waits_for_decision(&undecided)));
    }
    let stage = store.current_stage(&run)?;
    let row = store.run_row(&run)?;
    let directory = row.and_then(|r| r.worktree_path);
    if let Some(path) = directory.as_deref().filter(|p| !Path::new(p).is_dir()) {
        return Ok(Finding::Waiting(elsewhere(path, topic)));
    }
    let member = topic.and_then(|t| t.member(key));
    if let (Some(t), Some(_)) = (topic, member.and_then(|m| m.awaiting.as_ref())) {
        let missing = topics::missing(store, t)?;
        if !missing.is_empty() {
            let why = format!(
                "ready for joint acceptance of {}; still to come: {}",
                t.id,
                topics::describe_unmet(&missing)
            );
            let args = json!({
                "topic": t.id,
                "issues": missing.iter().map(|u| &u.issue).collect::<Vec<_>>(),
            });
            return Ok(Finding::Waiting(Reason::new("joint", args, why)));
        }
        return Ok(Finding::Topic);
    }
    if let Some((claim, label)) = store.stage_claim(&run, &stage)? {
        if current_session_id().as_deref() != Some(&*claim.session_id) {
            let who = if label.is_empty() {
                claim.session_id
            } else {
                label
            };
            let text = format!("`{stage}` is claimed by {who}");
            let args = json!({ "stage": stage, "who": who });
            return Ok(Finding::Waiting(Reason::new("claimed", args, text)));
        }
    }
    if let Some(path) = &directory {
        if let Some(other) = writer(store, path, key)? {
            return Ok(Finding::Waiting(someone_writes(&other, path)));
        }
    }
    let returned = member.map(|m| m.returned.as_slice()).unwrap_or_default();
    let why = if returned.is_empty() {
        let text = format!("under way, stage `{stage}`");
        Reason::new("under_way", json!({ "stage": stage }), text)
    } else {
        let text = format!("sent back by joint acceptance: {}", returned.join(", "));
        Reason::new("sent_back", json!({ "clauses": returned }), text)
    };
    let mut o = offer(format!("popsicle pipeline next --run {run}"), why);
    o.run_id = Some(run);
    o.stage = Some(stage);
    o.directory = directory.filter(|d| Path::new(d) != store.workspace.root);
    Ok(Finding::Offer((0, 1), o))
}

/// What is left of a topic whose members have all done their part: nothing
/// when one of them has something to do itself.
fn look_at_topic(store: &LocalWorkspace, topic: &Topic) -> Result<Option<Left>, WorkspaceError> {
    if topic.closed || topic.members.is_empty() {
        return Ok(None);
    }
    if !topics::missing(store, topic)?.is_empty() {
        return Ok(None);
    }
    let mut busy = false;
    for m in &topic.members {
        busy |= store.active_run_id(&m.issue)?.is_some() && m.awaiting.is_none();
    }
    if busy && topic.members.iter().all(|m| m.awaiting.is_none()) {
        return Ok(None);
    }
    let mut found = gather(store, &topic.id, Ask::Remembered)?;
    if busy {
        // One is past the joint acceptance; those that came later need it still.
        found.seen.open_stages = Some(Vec::new());
    }
    let step = found.step();
    Ok(Some(match step.command {
        Some(command) if !step.waits => {
            let rank = match step.phase {
                Phase::Committing | Phase::Verifying | Phase::Reverifying => (1, 0),
                _ => (1, 1),
            };
            let directory = (!found.gone && found.dir != store.workspace.root)
                .then(|| found.dir.display().to_string());
            Left::Offer(
                rank,
                Box::new(Offer {
                    issue: None,
                    topic: Some(topic.id.clone()),
                    title: topic.title.clone(),
                    run_id: None,
                    stage: None,
                    directory,
                    command,
                    why: step.reason.text.clone(),
                    reason: step.reason,
                    outward: step.outward,
                }),
            )
        }
        command => Left::Waiting(Box::new(Waiting {
            issue: String::new(),
            topic: Some(topic.id.clone()),
            title: topic.title.clone(),
            priority: "medium".into(),
            why: step.reason.text.clone(),
            reason: step.reason,
            command,
        })),
    }))
}

pub fn next(
    store: &LocalWorkspace,
    topic: Option<&str>,
    product: Option<&str>,
) -> Result<Next, WorkspaceError> {
    let topics = topics::list(store)?;
    if let Some(id) = topic {
        topics::get(store, id)?;
    }
    let mut offers: Vec<(Rank, Offer)> = Vec::new();
    let mut waiting = Vec::new();
    for issue in store.list_issues_oldest_first()? {
        let of = topics
            .iter()
            .find(|t| !t.closed && t.member(&issue.key).is_some());
        let wanted = topic.is_none_or(|id| of.is_some_and(|t| t.id == id))
            && product.is_none_or(|p| issue.product_id == p);
        if issue.status == "done" || !wanted {
            continue;
        }
        match look_at(store, &issue, of)? {
            Finding::Offer(rank, offer) => {
                if !offers.iter().any(|(_, o)| o.command == offer.command) {
                    offers.push((rank, *offer));
                }
            }
            Finding::Topic => {}
            Finding::Waiting(reason) => waiting.push(Waiting {
                issue: issue.key,
                topic: of.map(|t| t.id.clone()),
                command: None,
                title: issue.title,
                priority: issue.priority,
                why: reason.text.clone(),
                reason,
            }),
        }
    }
    for t in &topics {
        if topic.is_some_and(|id| id != t.id) {
            continue;
        }
        if let Some(p) = product {
            let of = |key: &str| store.get_issue_row(key).is_ok_and(|i| i.product_id == p);
            if !t.members.iter().any(|m| of(&m.issue)) {
                continue;
            }
        }
        match look_at_topic(store, t)? {
            Some(Left::Offer(rank, offer)) => offers.push((rank, *offer)),
            Some(Left::Waiting(waits)) => waiting.push(*waits),
            None => {}
        }
    }
    // Stable: the oldest issue first within a rank.
    offers.sort_by_key(|(rank, _)| *rank);
    waiting.sort_by_key(|w| priority_rank(&w.priority));
    let mut offers = offers.into_iter().map(|(_, o)| o);
    Ok(match (offers.next(), waiting.is_empty()) {
        (Some(offer), _) => Next::Do {
            offer: Box::new(offer),
            others: offers.collect(),
            waiting,
        },
        (None, false) => Next::Wait { waiting },
        (None, true) => Next::None,
    })
}
