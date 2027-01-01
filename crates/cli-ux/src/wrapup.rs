//! `popsicle wrapup`: is a delivery really finished (PDR-026). It looks at
//! directories and at GitHub, and changes neither.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use storage::{WorkspaceError, WorkspaceStore};

use crate::delivery::Joint;
use crate::github::{GitHub, Host};
use crate::project_config::DeliveryPolicy;
use crate::workspace::LocalWorkspace;
use crate::{decisions, topics};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Good,
    Bad,
    /// It could not be found out, which is not good.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub what: String,
    pub answer: Answer,
    pub detail: String,
}

/// A review as the hosting service has it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// Login of a person the service authenticated; empty when it names none.
    pub by: String,
    pub approves: bool,
    pub commit: String,
}

/// The checks of a pull request's head that are not passed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks {
    pub running: Vec<String>,
    pub failed: Vec<String>,
}

/// The pull request of a delivery.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pull {
    pub url: String,
    /// `open` or `closed`, merged ones are closed.
    pub state: String,
    pub merged: bool,
    pub draft: bool,
    /// What GitHub says about merging it: `clean`, `dirty`, `blocked`, …
    pub mergeable: String,
    /// `None`: they could not be read.
    pub checks: Option<Checks>,
    pub head: String,
    /// Logins of its author and of its commits' authors; empty for a commit
    /// whose author the service does not know.
    pub authors: Vec<String>,
    /// The last one of each reviewer.
    pub reviews: Vec<Review>,
}

/// Everything looked at; `None`: it could not be found out.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub open_stages: Option<Vec<String>>,
    pub uncommitted: Option<bool>,
    pub unpushed: Option<u64>,
    /// `Some(None)`: there is no pull request.
    pub pull: Option<Option<Pull>>,
    pub may_merge: Option<bool>,
    pub undecided: Option<Vec<String>>,
    pub review_required: bool,
    /// What the project calls delivered.
    pub policy: DeliveryPolicy,
    /// Of a topic: what its joint acceptance says about the commit it is at.
    pub joint: Joint,
    /// Commits after the head of the pull request that was merged.
    pub since_merge: u64,
    pub closed: bool,
}

/// Why the pull request has no independent review of its head. How many
/// sessions took part says nothing about it.
///
/// `cli-ux/coordination#CountReview`.
pub fn unreviewed(pull: &Pull) -> Option<String> {
    if pull.authors.iter().any(String::is_empty) {
        return Some(
            "a commit is by nobody GitHub knows, so nobody can be told to be independent of it"
                .into(),
        );
    }
    let mut why = "nobody approved it".to_string();
    for r in pull.reviews.iter().filter(|r| r.approves) {
        why = if r.by.is_empty() {
            "the approval is not by a person GitHub knows".into()
        } else if pull.authors.contains(&r.by) {
            format!("{} approved work of their own", r.by)
        } else if r.commit != pull.head {
            format!("{} approved an older commit", r.by)
        } else {
            return None;
        };
    }
    Some(why)
}

/// `cli-ux/coordination#FinishDelivery`: finished when every answer is good.
pub fn items(seen: &Seen) -> Vec<Item> {
    let item = |what: &str, answer: Option<Result<String, String>>| {
        let (answer, detail) = match answer {
            Some(Ok(detail)) => (Answer::Good, detail),
            Some(Err(detail)) => (Answer::Bad, detail),
            None => (Answer::Unknown, "it could not be found out".into()),
        };
        Item {
            what: what.into(),
            answer,
            detail,
        }
    };
    let none_of = |list: &Option<Vec<String>>, good: &str| {
        list.as_ref().map(|open| match open.is_empty() {
            true => Ok(good.to_string()),
            false => Err(open.join("; ")),
        })
    };
    let merged = matches!(&seen.pull, Some(Some(p)) if p.merged);
    let mut out = vec![
        item(
            "stages",
            none_of(&seen.open_stages, "every stage is completed"),
        ),
        item(
            "committed",
            seen.uncommitted.map(|dirty| match dirty {
                false => Ok("no uncommitted changes".to_string()),
                true => Err("the directory has uncommitted changes".to_string()),
            }),
        ),
        item(
            "pushed",
            seen.unpushed.map(|n| match n {
                0 => Ok("every commit is on GitHub".to_string()),
                n => Err(format!("{n} commit(s) are only here")),
            }),
        ),
        item(
            "merged",
            seen.pull.as_ref().map(|pull| match pull {
                Some(p) if p.merged => Ok(p.url.clone()),
                Some(p) => Err(format!("{} is not merged", p.url)),
                None => Err("there is no pull request".into()),
            }),
        ),
    ];
    if !merged {
        out.push(item(
            "permission",
            seen.may_merge.map(|may| match may {
                true => Ok("you may merge".to_string()),
                false => Err("you may not merge; ask somebody who may".to_string()),
            }),
        ));
    }
    out.push(item(
        "decided",
        none_of(&seen.undecided, "no open questions"),
    ));
    if seen.review_required {
        out.push(item(
            "reviewed",
            seen.pull.as_ref().map(|pull| match pull {
                Some(p) => match unreviewed(p) {
                    None => Ok("somebody independent approved its last commit".to_string()),
                    Some(why) => Err(why),
                },
                None => Err("there is no pull request to review".to_string()),
            }),
        ));
    }
    out
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    out.status.success().then_some(text)
}

/// The pull request of a branch, the last one when there were several.
pub(crate) fn pull_of(host: &dyn Host, branch: &str) -> Result<Option<Pull>, WorkspaceError> {
    let repository = host.repository();
    let owner = repository.split('/').next().unwrap_or_default();
    let path = format!("repos/{repository}/pulls?state=all&head={owner}:{branch}&per_page=10");
    let found = host.api("GET", &path, None)?;
    let last = found.as_array().into_iter().flatten();
    let last = last.max_by_key(|p| p["number"].as_u64());
    let Some(number) = last.and_then(|p| p["number"].as_u64()) else {
        return Ok(None);
    };
    read_pull(host, number).map(Some)
}

pub(crate) fn read_pull(host: &dyn Host, number: u64) -> Result<Pull, WorkspaceError> {
    let at = |rest: &str| format!("repos/{}/pulls/{number}{rest}", host.repository());
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let pr = host.api("GET", &at(""), None)?;
    let commits = host.api("GET", &at("/commits?per_page=100"), None)?;
    let commits = commits.as_array().cloned().unwrap_or_default();
    let mut authors = vec![text(&pr["user"]["login"])];
    authors.extend(commits.iter().map(|c| text(&c["author"]["login"])));
    if pr["commits"]
        .as_u64()
        .is_some_and(|n| n > commits.len() as u64)
    {
        // Not all of them could be read.
        authors.push(String::new());
    }
    authors.sort();
    authors.dedup();
    let all = host.api("GET", &at("/reviews?per_page=100"), None)?;
    let mut reviews: Vec<(String, Review)> = Vec::new();
    for r in all.as_array().into_iter().flatten() {
        let state = text(&r["state"]);
        if !["APPROVED", "CHANGES_REQUESTED", "DISMISSED"].contains(&state.as_str()) {
            continue;
        }
        let login = text(&r["user"]["login"]);
        let review = Review {
            // An app can be told to approve by whoever wrote the change.
            by: if r["user"]["type"] == "User" {
                login.clone()
            } else {
                String::new()
            },
            approves: state == "APPROVED",
            commit: text(&r["commit_id"]),
        };
        reviews.retain(|(who, _)| *who != login);
        reviews.push((login, review));
    }
    Ok(Pull {
        url: text(&pr["html_url"]),
        state: text(&pr["state"]),
        merged: pr["merged"] == true,
        draft: pr["draft"] == true,
        mergeable: text(&pr["mergeable_state"]),
        checks: None,
        head: text(&pr["head"]["sha"]),
        authors,
        reviews: reviews.into_iter().map(|(_, r)| r).collect(),
    })
}

/// The pull request that brought `commit`, with its branch. A run started in
/// a directory made for another one has no branch of its own on record.
fn pull_with(host: &dyn Host, commit: &str) -> Result<Option<(String, Pull)>, WorkspaceError> {
    let path = format!("repos/{}/commits/{commit}/pulls", host.repository());
    let found = host.api("GET", &path, None)?;
    // The first one: later ones contain the commit, too.
    let first = found.as_array().into_iter().flatten();
    let Some(first) = first.min_by_key(|p| p["number"].as_u64()) else {
        return Ok(None);
    };
    let branch = first["head"]["ref"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let number = first["number"].as_u64().unwrap_or(0);
    Ok(Some((branch, read_pull(host, number)?)))
}

/// The checkout `branch` is checked out in, if any.
fn checkout_of(root: &Path, branch: &str) -> Option<PathBuf> {
    let list = git(root, &["worktree", "list", "--porcelain"])?;
    let mut at = None;
    for line in list.lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            at = Some(PathBuf::from(path));
        } else if line.strip_prefix("branch refs/heads/") == Some(branch) {
            return at;
        }
    }
    None
}

/// Whether the project asks for an independent review.
pub(crate) fn review_required(root: &Path) -> bool {
    crate::project_config::load_project_config(root).is_ok_and(|c| c.workflow.independent_review)
}

/// Look at the delivery of an issue or a topic.
pub fn look(store: &LocalWorkspace, target: &str) -> Result<Value, WorkspaceError> {
    let ws = &store.workspace;
    let topic = match topics::get(store, target) {
        Ok(topic) => Some(topic),
        Err(WorkspaceError::NotFound(_)) => topics::of_issue(store, target)?,
        Err(e) => return Err(e),
    };
    let whole = topic.as_ref().is_some_and(|t| t.id == target);
    let issues: Vec<String> = match (&topic, whole) {
        (Some(t), true) => t.members.iter().map(|m| m.issue.clone()).collect(),
        _ => vec![store.get_issue(target)?.key],
    };
    let mut open_stages = Vec::new();
    let mut undecided = Vec::new();
    let mut place: Option<(PathBuf, Option<String>)> = topic.as_ref().map(|t| {
        let path = t.place.as_ref().map(|p| PathBuf::from(&p.path));
        (
            path.unwrap_or_else(|| ws.root.clone()),
            Some(t.branch.clone()),
        )
    });
    // What the last run committed, when no branch is on record for it.
    let mut unnamed: Option<String> = None;
    for key in &issues {
        match store.active_run_id(key)? {
            Some(run) => open_stages.push(format!("{key} is in `{}`", store.current_stage(&run)?)),
            None if store.run_ids_for_issue(key).is_empty() => {
                open_stages.push(format!("{key} was not started"));
            }
            None => {}
        }
        let mut open = decisions::list(ws)?;
        open.retain(|d| d.standing != decisions::Standing::Decided && d.issues.contains(key));
        undecided.extend(open.iter().map(|d| format!("{} {}", d.id, d.question)));
        let run = store.run_ids_for_issue(key).pop();
        let run = run.map(|r| store.run_row(&r)).transpose()?.flatten();
        if let (None, Some(path)) = (&place, run.as_ref().and_then(|r| r.worktree_path.clone())) {
            place = Some((path.into(), run.and_then(|r| r.branch)));
        } else if let (None, Some(run)) = (&place, run) {
            let head = store.run_head(&run.run_id)?;
            unnamed = head.filter(|head| *head != run.base_sha);
        }
    }
    let host = GitHub::open(&ws.root);
    let host: Option<&dyn Host> = host.as_ref().ok().map(|h| h as &dyn Host);
    let mut pull = None;
    if let (None, Some(commit)) = (&place, &unnamed) {
        let found = host.and_then(|h| pull_with(h, commit).ok());
        if let Some(Some((branch, found))) = found {
            // Without a checkout of it, nothing of it is left here.
            let dir = checkout_of(&ws.root, &branch);
            let dir = dir.unwrap_or_else(|| PathBuf::from(format!("(no checkout of {branch})")));
            place = Some((dir, Some(branch)));
            pull = Some(Some(found));
        } else if git(&ws.root, &["rev-parse", "HEAD"]).as_ref() != Some(commit) {
            // Some other work is checked out here; it says nothing about this.
            return Err(WorkspaceError::InvalidState(format!(
                "github:cannot tell which branch has {commit}, the last commit of {target}; run this in its directory, or once it is pushed and GitHub can be asked"
            )));
        }
    }
    let (dir, branch) = place.unwrap_or_else(|| (ws.root.clone(), None));
    // A worktree that was removed has nothing left in it.
    let gone = !dir.is_dir();
    let branch = branch.or_else(|| git(&dir, &["symbolic-ref", "--short", "HEAD"]));
    let uncommitted = if gone {
        Some(false)
    } else {
        git(&dir, &["status", "--porcelain"]).map(|s| !s.is_empty())
    };
    let pull = match (pull, &host, &branch) {
        (Some(known), ..) => Some(known),
        (None, Some(host), Some(branch)) => pull_of(*host, branch).ok(),
        _ => None,
    };
    let unpushed = branch.as_ref().and_then(|b| {
        let reference = format!("refs/heads/{b}");
        if git(&ws.root, &["rev-parse", "--verify", "-q", &reference]).is_none() {
            // The branch is gone here; what was merged is on GitHub.
            return matches!(&pull, Some(Some(p)) if p.merged).then_some(0);
        }
        let args = ["rev-list", "--count", &reference, "--not", "--remotes"];
        git(&ws.root, &args)?.parse().ok()
    });
    let may_merge = host.and_then(|h| {
        let repository = h
            .api("GET", &format!("repos/{}", h.repository()), None)
            .ok()?;
        repository["permissions"]["push"].as_bool()
    });
    let items = items(&Seen {
        open_stages: Some(open_stages),
        uncommitted,
        unpushed,
        pull,
        may_merge,
        undecided: Some(undecided),
        review_required: review_required(&ws.root),
        ..Default::default()
    });
    let self_answered: Vec<String> = decisions::list(ws)?
        .into_iter()
        .filter(|d| d.self_answered && d.issues.iter().any(|i| issues.contains(i)))
        .map(|d| format!("{} {}", d.id, d.question))
        .collect();
    Ok(json!({
        "target": target,
        "issues": issues,
        "topic": topic.map(|t| t.id),
        "directory": dir.display().to_string(),
        "directory_gone": gone,
        "branch": branch,
        "finished": items.iter().all(|i| i.answer == Answer::Good),
        "items": items,
        // Not a reason to stop, but somebody should look.
        "self_answered": self_answered,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pull(authors: &[&str], reviews: &[(&str, bool, &str)]) -> Pull {
        Pull {
            head: "h1".into(),
            authors: authors.iter().map(|a| a.to_string()).collect(),
            reviews: reviews
                .iter()
                .map(|(by, approves, commit)| Review {
                    by: by.to_string(),
                    approves: *approves,
                    commit: commit.to_string(),
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn one_independent_approval_of_the_head_is_enough() {
        let all = [("a", true, "h1"), ("b", true, "h0"), ("c", true, "h1")];
        assert_eq!(unreviewed(&pull(&["a"], &all)), None);
        assert!(unreviewed(&pull(&["a"], &all[..2])).is_some());
        assert!(unreviewed(&pull(&["a", "c"], &all)).is_some());
        // Not known who wrote a commit: perhaps the reviewer.
        assert!(unreviewed(&pull(&["", "a"], &all)).is_some());
        assert!(unreviewed(&pull(&["a"], &[("c", false, "h1")])).is_some());
    }

    #[test]
    fn what_could_not_be_found_out_is_not_good() {
        let known = Seen {
            open_stages: Some(vec![]),
            uncommitted: Some(false),
            unpushed: Some(0),
            pull: Some(Some(Pull {
                merged: true,
                ..Default::default()
            })),
            may_merge: None,
            undecided: Some(vec![]),
            ..Default::default()
        };
        let finished = |s: &Seen| items(s).iter().all(|i| i.answer == Answer::Good);
        assert!(finished(&known), "permission no longer matters once merged");
        for unknown in [
            Seen {
                uncommitted: None,
                ..known.clone()
            },
            Seen {
                unpushed: None,
                ..known.clone()
            },
            Seen {
                pull: None,
                ..known.clone()
            },
            Seen {
                pull: Some(None),
                ..known.clone()
            },
        ] {
            assert!(!finished(&unknown), "{unknown:?}");
        }
    }
}
