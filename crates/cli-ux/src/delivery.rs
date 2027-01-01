//! Where a delivery is, and what comes next (PDR-032). One judgement for
//! `next`, `wrapup`, topics and the pages.
//!
//! What GitHub says is asked by `wrapup` and `topic show` and kept on this
//! machine; `next` answers at once and goes by the last answer, as long as it
//! is about the branch as it is now. Nothing here pushes, opens or merges.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::json;
use storage::time::now_rfc3339;
use storage::WorkspaceError;

use crate::project_config::DeliveryPolicy;
use crate::reason::Reason;
use crate::workspace::Workspace;
use crate::wrapup::{unreviewed, Pull, Seen};

/// In the order a delivery goes through them; the first that fits is where it
/// is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Unfinished,
    /// What the next step depends on could not be found out.
    Unknown,
    Committing,
    Verifying,
    Reverifying,
    Pushing,
    Opening,
    Checking,
    Reviewing,
    Merging,
    Deciding,
    Closing,
    Delivered,
}

/// What the joint acceptance of a topic says about the commit it is at now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Joint {
    /// A single issue: its own stages verified it.
    #[default]
    NotNeeded,
    Applies {
        commit: String,
    },
    Never,
    /// Verified, but not what is there now.
    Before {
        commit: String,
        status: String,
        /// Commits since, when they can be counted.
        commits: Option<u64>,
        why: Vec<Reason>,
    },
    /// This very commit failed.
    Failed {
        commit: String,
        detail: String,
    },
}

/// What to do, or whom to wait for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub phase: Phase,
    /// `reason` in a sentence.
    pub why: String,
    pub reason: Reason,
    pub command: Option<String>,
    /// It changes something outside this machine: the user has to agree first.
    pub outward: bool,
    /// Nothing can be done here now; `command` looks again.
    pub waits: bool,
}

/// The pull request that stands for the commits there are now.
fn standing_pull(seen: &Seen) -> Option<&Pull> {
    let pull = seen.pull.as_ref()?.as_ref()?;
    let stands = match pull.merged {
        true => seen.since_merge == 0,
        false => pull.state != "closed",
    };
    stands.then_some(pull)
}

/// Why GitHub or the project want somebody to look at it first.
fn unapproved(seen: &Seen, pull: &Pull) -> Option<Reason> {
    if seen.review_required {
        if let Some(why) = unreviewed(pull) {
            let args = json!({ "url": pull.url, "why": why });
            return Some(Reason::new(
                "needs_review",
                args,
                format!("{} needs an independent review: {why}", pull.url),
            ));
        }
    }
    let (code, text) = match pull.mergeable.as_str() {
        _ if pull.merged => return None,
        _ if pull.draft => ("draft", "is a draft"),
        "blocked" => (
            "blocked",
            "may not be merged yet: GitHub still asks for a review or another rule of the branch",
        ),
        _ => return None,
    };
    let text = format!("{} {text}", pull.url);
    Some(Reason::new(code, json!({ "url": pull.url }), text))
}

/// `cli-ux/coordination#PlaceDelivery`.
pub fn phase(seen: &Seen) -> Phase {
    let way = seen.policy;
    if seen.open_stages.as_ref().is_none_or(|s| !s.is_empty()) {
        return Phase::Unfinished;
    }
    match seen.uncommitted {
        None => return Phase::Unknown,
        Some(true) => return Phase::Committing,
        Some(false) => {}
    }
    match seen.joint {
        Joint::NotNeeded | Joint::Applies { .. } => {}
        Joint::Never => return Phase::Verifying,
        Joint::Before { .. } | Joint::Failed { .. } => return Phase::Reverifying,
    }
    if way.asks_push() {
        match seen.unpushed {
            None => return Phase::Unknown,
            Some(0) => {}
            Some(_) => return Phase::Pushing,
        }
    }
    if way.asks_pull() {
        if seen.pull.is_none() {
            return Phase::Unknown;
        }
        let Some(pull) = standing_pull(seen) else {
            return Phase::Opening;
        };
        let checked = pull
            .checks
            .as_ref()
            .is_some_and(|c| c.running.is_empty() && c.failed.is_empty());
        if !pull.merged && !checked {
            return Phase::Checking;
        }
        if unapproved(seen, pull).is_some() {
            return Phase::Reviewing;
        }
        if !pull.merged {
            return Phase::Merging;
        }
    }
    match seen.undecided.as_ref().map(Vec::is_empty) {
        Some(true) if seen.closed => Phase::Delivered,
        Some(true) => Phase::Closing,
        _ => Phase::Deciding,
    }
}

/// Where the work is, for the commands of a step.
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// A topic's or an issue's id.
    pub target: String,
    pub is_topic: bool,
    pub branch: String,
    pub remote: String,
    /// When GitHub was asked last, if it was.
    pub asked_at: Option<String>,
    /// Why what was asked is not known.
    pub unknown: Option<Reason>,
}

/// Where the delivery is, why, and what comes next.
pub fn step(seen: &Seen, place: &Place) -> Step {
    let phase = phase(seen);
    let look = format!("popsicle wrapup {}", place.target);
    let at = place.asked_at.as_deref().unwrap_or("?");
    let (mut outward, mut waits) = (false, false);
    let pull = seen.pull.as_ref().and_then(Option::as_ref);
    let url = pull.map(|p| p.url.clone()).unwrap_or_default();
    let (reason, command) = match phase {
        Phase::Unfinished => {
            waits = true;
            let open = seen.open_stages.clone().unwrap_or_default();
            let text = open.join("; ");
            (
                Reason::new("unfinished", json!({ "stages": open }), text),
                None,
            )
        }
        Phase::Unknown => {
            // Asked already, and it did not answer: nothing here helps.
            waits = place.asked_at.is_some() || seen.uncommitted.is_none();
            let reason = place.unknown.clone().unwrap_or_else(|| {
                Reason::new(
                    "not_asked",
                    json!({}),
                    "GitHub was not asked about this commit yet",
                )
            });
            (reason, Some(look))
        }
        Phase::Committing => (
            Reason::new(
                "uncommitted",
                json!({}),
                "the directory has changes that are not committed",
            ),
            Some("git status --short".into()),
        ),
        Phase::Verifying | Phase::Reverifying => {
            let command = Some(format!("popsicle topic verify {}", place.target));
            (joint_reason(&seen.joint), command)
        }
        Phase::Pushing => {
            outward = true;
            let n = seen.unpushed.unwrap_or(0);
            let args = json!({ "commits": n, "branch": place.branch });
            let text = format!("{n} commit(s) of {} are only here", place.branch);
            let command = format!("git push -u {} {}", place.remote, place.branch);
            (Reason::new("unpushed", args, text), Some(command))
        }
        Phase::Opening => {
            outward = true;
            let args = json!({ "branch": place.branch, "url": url, "at": at });
            let reason = match pull {
                None => Reason::new(
                    "no_pull",
                    args,
                    format!("{} has no pull request (asked {at})", place.branch),
                ),
                Some(p) if p.merged => {
                    let mut args = args;
                    args["commits"] = seen.since_merge.into();
                    Reason::new(
                        "after_merge",
                        args,
                        format!("{} commit(s) came after {url} was merged", seen.since_merge),
                    )
                }
                Some(_) => Reason::new(
                    "pull_closed",
                    args,
                    format!("{url} was closed without being merged"),
                ),
            };
            let command = format!("gh pr create --head {}", place.branch);
            (reason, Some(command))
        }
        Phase::Checking => {
            let checks = pull.and_then(|p| p.checks.clone());
            let names = |list: &[String]| list.join(", ");
            let args = |names: &[String]| json!({ "url": url, "checks": names, "at": at });
            match checks {
                None => {
                    waits = true;
                    let text = format!("the checks of {url} could not be read (asked {at})");
                    (Reason::new("checks_unknown", args(&[]), text), Some(look))
                }
                Some(c) if !c.failed.is_empty() => {
                    let text = format!("checks of {url} failed: {}", names(&c.failed));
                    (
                        Reason::new("checks_failed", args(&c.failed), text),
                        Some(format!("gh pr checks {url}")),
                    )
                }
                Some(c) => {
                    waits = true;
                    let text = format!(
                        "{url} waits for its checks: {} (asked {at})",
                        names(&c.running)
                    );
                    let reason = Reason::new("checks_running", args(&c.running), text);
                    (reason, Some(look))
                }
            }
        }
        Phase::Reviewing => {
            waits = true;
            let mut reason = pull
                .and_then(|p| unapproved(seen, p))
                .unwrap_or_else(|| Reason::new("blocked", json!({ "url": url }), ""));
            reason.args["at"] = at.into();
            reason.text.push_str(&format!(" (asked {at})"));
            (reason, Some(look))
        }
        Phase::Merging => {
            waits = true;
            let mergeable = pull.map(|p| p.mergeable.as_str()).unwrap_or_default();
            let (code, text) = match (mergeable, seen.may_merge) {
                ("dirty", _) => (
                    "conflicts",
                    "has conflicts with its base: bring the base in and verify again",
                ),
                ("behind", _) => (
                    "behind",
                    "is behind its base: bring the base in and verify again",
                ),
                (_, Some(true)) => ("may_merge", "can be merged; you may"),
                (_, Some(false)) => (
                    "may_not_merge",
                    "can be merged, but not by you: ask somebody who may",
                ),
                (_, None) => ("merge", "can be merged; whether you may is not known"),
            };
            // Something to do here, not somebody else's.
            waits &= !matches!(code, "conflicts" | "behind");
            let args = json!({ "url": url, "at": at });
            let text = format!("{url} {text} (asked {at})");
            (Reason::new(code, args, text), Some(look))
        }
        Phase::Deciding => {
            waits = true;
            let open = seen.undecided.clone().unwrap_or_default();
            let text = format!("a decision: {}", open.join("; "));
            (
                Reason::new("decision", json!({ "questions": open }), text),
                Some("popsicle decision list".into()),
            )
        }
        Phase::Closing => {
            let what = if place.is_topic { "topic" } else { "issue" };
            (
                Reason::new("to_close", json!({}), "delivered; only closing it is left"),
                Some(format!("popsicle {what} close {}", place.target)),
            )
        }
        Phase::Delivered => (Reason::new("delivered", json!({}), "delivered"), None),
    };
    Step {
        phase,
        why: reason.text.clone(),
        reason,
        command,
        outward,
        waits,
    }
}

fn short(commit: &str) -> &str {
    commit.get(..10).unwrap_or(commit)
}

/// Why the joint acceptance does not stand for what is there now.
pub fn joint_reason(joint: &Joint) -> Reason {
    match joint {
        Joint::NotNeeded => Reason::new("not_needed", json!({}), "no joint acceptance is needed"),
        Joint::Applies { commit } => Reason::new(
            "verified",
            json!({ "commit": commit }),
            format!("the joint acceptance passed on {}", short(commit)),
        ),
        Joint::Never => Reason::new(
            "members_ready",
            json!({}),
            "every member is ready, and the topic was never verified",
        ),
        Joint::Failed { commit, detail } => Reason::new(
            "joint_failed",
            json!({ "commit": commit, "detail": detail }),
            format!("the joint acceptance failed on this commit, {}: {detail}; fix it here, or add an issue to the topic, then verify again", short(commit)),
        ),
        Joint::Before {
            commit,
            status,
            commits,
            why,
        } => {
            let on = format!("the joint acceptance {status} on {}", short(commit));
            let moved = commits.filter(|n| *n > 0);
            let others: Vec<&str> = why
                .iter()
                .filter(|r| moved.is_none() || r.code != "other_commit")
                .map(|r| r.text.as_str())
                .collect();
            let text = match (moved, others.is_empty()) {
                (Some(n), true) => format!("{on}; {n} commit(s) came after it"),
                (Some(n), false) => {
                    format!("{on}; {n} commit(s) came after it, and {}", others.join("; "))
                }
                (None, _) => format!("{on}, which does not count now: {}", others.join("; ")),
            };
            let args = json!({ "commit": commit, "commits": commits, "status": status, "why": why });
            Reason::new("outdated", args, text)
        }
    }
}

/// How this project delivers: as it says, else by pull request when there is
/// a remote repository, for then something other than committing is expected.
pub fn policy(root: &std::path::Path, has_remote: bool) -> DeliveryPolicy {
    let config = crate::project_config::load_project_config(root);
    let said = config.ok().and_then(|c| c.workflow.delivery);
    said.unwrap_or(if has_remote {
        DeliveryPolicy::PullRequest
    } else {
        DeliveryPolicy::Local
    })
}

// ---- what GitHub said last ----

/// An answer of GitHub about a branch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub at: String,
    /// The commit the branch was at, here.
    pub tip: Option<String>,
    /// Otherwise `error` says why not, and `pull` nothing.
    pub answered: bool,
    pub pull: Option<Pull>,
    #[serde(default)]
    pub may_merge: Option<bool>,
    #[serde(default)]
    pub error: Option<String>,
}

/// This machine's, like the numbers of events; it is not synchronized.
fn answers_path(ws: &Workspace) -> PathBuf {
    ws.state.join("deliveries.json")
}

type Answers = BTreeMap<String, Answer>;

/// The last answer about `branch`.
pub fn remembered(ws: &Workspace, branch: &str) -> Option<Answer> {
    // One that cannot be read is one nobody has: it is asked again.
    let all: Answers = crate::records::read(&answers_path(ws)).ok()??;
    all.get(branch).cloned()
}

pub(crate) fn remember(
    ws: &Workspace,
    branch: &str,
    mut answer: Answer,
) -> Result<(), WorkspaceError> {
    answer.at = now_rfc3339();
    crate::records::locked(ws, || {
        let path = answers_path(ws);
        let mut all: Answers = crate::records::read(&path)
            .ok()
            .flatten()
            .unwrap_or_default();
        all.insert(branch.to_string(), answer);
        crate::records::write(&path, &all)
    })
}
