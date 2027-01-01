//! `popsicle wrapup`: is a delivery really finished (PDR-026). It looks at
//! directories and at GitHub, and changes neither.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use storage::{WorkspaceError, WorkspaceStore};

use crate::check_reuse::Head;
use crate::decisions;
use crate::delivery::{self, Joint};
use crate::github::{GitHub, Host};
use crate::project_config::DeliveryPolicy;
use crate::reason::Reason;
use crate::topics::{self, Topic};
use crate::workspace::LocalWorkspace;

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
    ];
    if seen.joint != Joint::NotNeeded {
        let why = delivery::joint_reason(&seen.joint).text;
        let verified = match seen.joint {
            Joint::Applies { .. } => Ok(why),
            _ => Err(why),
        };
        out.push(item("verified", Some(verified)));
    }
    if seen.policy.asks_push() {
        out.push(item(
            "pushed",
            seen.unpushed.map(|n| match n {
                0 => Ok("every commit is on a remote".to_string()),
                n => Err(format!("{n} commit(s) are only here")),
            }),
        ));
    }
    if seen.policy.asks_pull() {
        out.push(item(
            "merged",
            seen.pull.as_ref().map(|pull| match pull {
                Some(p) if p.merged && seen.since_merge > 0 => Err(format!(
                    "{} commit(s) came after {} was merged",
                    seen.since_merge, p.url
                )),
                Some(p) if p.merged => Ok(p.url.clone()),
                Some(p) => Err(format!("{} is not merged", p.url)),
                None => Err("there is no pull request".into()),
            }),
        ));
    }
    if seen.policy.asks_pull() && !merged {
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

pub(crate) fn git(dir: &Path, args: &[&str]) -> Option<String> {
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

/// What the check runs and statuses of a commit come to, the last one of each
/// name. `None`: they could not be read.
fn read_checks(host: &dyn Host, commit: &str) -> Option<Checks> {
    let at = |rest: &str| format!("repos/{}/commits/{commit}/{rest}", host.repository());
    let runs = host
        .api("GET", &at("check-runs?filter=latest&per_page=100"), None)
        .ok()?;
    let statuses = host.api("GET", &at("status"), None).ok()?;
    let mut out = Checks::default();
    for run in runs["check_runs"].as_array()? {
        let name = run["name"].as_str().unwrap_or("?").to_string();
        match (run["status"].as_str(), run["conclusion"].as_str()) {
            (Some("completed"), Some("success" | "neutral" | "skipped")) => {}
            (Some("completed"), _) => out.failed.push(name),
            _ => out.running.push(name),
        }
    }
    for status in statuses["statuses"].as_array()? {
        let name = status["context"].as_str().unwrap_or("?").to_string();
        match status["state"].as_str() {
            Some("success") => {}
            Some("pending") => out.running.push(name),
            _ => out.failed.push(name),
        }
    }
    Some(out)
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

/// Whether GitHub is asked, or its last answer taken (PDR-032).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Now,
    Remembered,
}

/// A delivery with everything that was found out about it.
pub(crate) struct Gathered {
    pub issues: Vec<String>,
    pub topic: Option<Topic>,
    pub dir: PathBuf,
    /// A worktree that was removed has nothing left in it.
    pub gone: bool,
    pub branch: Option<String>,
    pub seen: Seen,
    pub place: delivery::Place,
}

impl Gathered {
    pub fn step(&self) -> delivery::Step {
        delivery::step(&self.seen, &self.place)
    }
}

/// Whether a topic is worked on at another machine, whose directories and
/// branches nobody here can look at.
fn is_elsewhere(topic: &Topic) -> bool {
    topic.place.as_ref().is_some_and(|p| {
        let here = crate::global_config::global_home()
            .and_then(|home| storage::machines::check_origin(&home));
        !Path::new(&p.path).is_dir() && here.is_ok_and(|m| m != p.machine)
    })
}

/// What the run of a single issue still has to do, and what a member of a
/// topic has; one that only waits for the joint acceptance has nothing.
fn open_stage(
    store: &LocalWorkspace,
    key: &str,
    topic: Option<&Topic>,
) -> Result<Option<String>, WorkspaceError> {
    Ok(match store.active_run_id(key)? {
        Some(run) => {
            let waits = topic
                .and_then(|t| t.member(key))
                .is_some_and(|m| m.awaiting.is_some());
            let stage = store.current_stage(&run)?;
            (!waits).then(|| format!("{key} is in `{stage}`"))
        }
        None if store.run_ids_for_issue(key).is_empty()
            && store.get_issue_row(key)?.status != "done" =>
        {
            Some(format!("{key} was not started"))
        }
        None => None,
    })
}

/// The commits of `reference` no remote has.
fn commits_only_here(root: &Path, reference: &str) -> Option<u64> {
    let args = ["rev-list", "--count", reference, "--not", "--remotes"];
    git(root, &args)?.parse().ok()
}

fn cut(e: &WorkspaceError) -> String {
    let text = e.to_string();
    let text = text.strip_prefix("invalid state: ").unwrap_or(&text);
    text.strip_prefix("github:").unwrap_or(text).to_string()
}

/// Find out about the delivery of an issue or a topic.
pub(crate) fn gather(
    store: &LocalWorkspace,
    target: &str,
    ask: Ask,
) -> Result<Gathered, WorkspaceError> {
    let ws = &store.workspace;
    let topic = match topics::get(store, target) {
        Ok(topic) => Some(topic),
        Err(WorkspaceError::NotFound(_)) => topics::of_issue(store, target)?,
        Err(e) => return Err(e),
    };
    let whole = topic.as_ref().filter(|t| t.id == target);
    let issues: Vec<String> = match whole {
        Some(t) => t.members.iter().map(|m| m.issue.clone()).collect(),
        None => vec![store.get_issue(target)?.key],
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
    let asked = decisions::list(ws)?;
    for key in &issues {
        open_stages.extend(open_stage(store, key, whole)?);
        let open = asked
            .iter()
            .filter(|d| d.standing != decisions::Standing::Decided && d.issues.contains(key));
        undecided.extend(open.map(|d| format!("{} {}", d.id, d.question)));
        let run = store.run_ids_for_issue(key).pop();
        let run = run.map(|r| store.run_row(&r)).transpose()?.flatten();
        if let (None, Some(path)) = (&place, run.as_ref().and_then(|r| r.worktree_path.clone())) {
            place = Some((path.into(), run.and_then(|r| r.branch)));
        } else if let (None, Some(run)) = (&place, run) {
            let head = store.run_head(&run.run_id)?;
            unnamed = head.filter(|head| *head != run.base_sha);
        }
    }
    undecided.dedup();

    let remotes = git(&ws.root, &["remote"]).unwrap_or_default();
    let never_begun = whole.is_some_and(|t| t.place.is_none());
    let policy = match never_begun {
        // Nothing of it is anywhere that could be pushed.
        true => DeliveryPolicy::Local,
        false => delivery::policy(&ws.root, !remotes.is_empty()),
    };
    let asks = policy.asks_pull() && ask == Ask::Now;
    let host = (asks || unnamed.is_some()).then(|| GitHub::open(&ws.root));
    let mut error = match &host {
        Some(Err(e)) => Some(cut(e)),
        _ => None,
    };
    let host: Option<&dyn Host> = host
        .as_ref()
        .and_then(|h| h.as_ref().ok())
        .map(|h| h as &dyn Host);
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
    let gone = !dir.is_dir();
    let elsewhere = topic.as_ref().is_some_and(is_elsewhere);
    let branch = branch.or_else(|| git(&dir, &["symbolic-ref", "--short", "HEAD"]));
    let uncommitted = match (elsewhere, gone || never_begun) {
        (true, _) => None,
        (_, true) => Some(false),
        _ => git(&dir, &["status", "--porcelain"]).map(|s| !s.is_empty()),
    };
    let tip = branch.as_ref().and_then(|b| {
        let reference = format!("refs/heads/{b}^{{commit}}");
        git(&ws.root, &["rev-parse", "--verify", "-q", &reference])
    });

    // What GitHub says, now or the last time.
    let (mut may_merge, mut asked_at, mut unknown) = (None, None, None);
    if let (true, Some(branch)) = (policy.asks_pull(), &branch) {
        if ask == Ask::Now {
            if let (None, Some(host)) = (&pull, host) {
                match pull_of(host, branch) {
                    Ok(found) => pull = Some(found),
                    Err(e) => error = Some(cut(&e)),
                }
            }
            if let (Some(Some(p)), Some(host)) = (&mut pull, host) {
                if !p.merged {
                    p.checks = read_checks(host, &p.head);
                }
            }
            may_merge = host.and_then(|h| {
                let path = format!("repos/{}", h.repository());
                h.api("GET", &path, None).ok()?["permissions"]["push"].as_bool()
            });
            let answer = delivery::Answer {
                tip: tip.clone(),
                answered: pull.is_some(),
                pull: pull.clone().flatten(),
                may_merge,
                error: error.clone(),
                ..Default::default()
            };
            delivery::remember(ws, branch, answer)?;
            asked_at = Some(storage::time::now_rfc3339());
        } else if let Some(answer) = delivery::remembered(ws, branch) {
            if answer.tip == tip {
                pull = answer.answered.then_some(answer.pull);
                (may_merge, error) = (answer.may_merge, answer.error);
                asked_at = Some(answer.at);
            } else {
                let text = format!("the branch moved since GitHub was asked ({})", answer.at);
                unknown = Some(Reason::new(
                    "asked_before",
                    json!({ "at": answer.at }),
                    text,
                ));
            }
        }
    }
    let mut since_merge = 0;
    if let (Some(Some(p)), Some(tip)) = (&pull, &tip) {
        if p.merged && p.head != *tip {
            let range = format!("{}..{tip}", p.head);
            let n = git(&ws.root, &["rev-list", "--count", &range]).and_then(|n| n.parse().ok());
            match n {
                Some(n) => since_merge = n,
                None => {
                    error = Some(format!(
                        "{} was merged at {}, a commit that is not here; run `git fetch`",
                        p.url, p.head
                    ));
                    pull = None;
                }
            }
        }
    }
    let unpushed = match (&branch, &tip) {
        // The branch is gone here; what was merged is on GitHub.
        (_, None) => matches!(&pull, Some(Some(p)) if p.merged).then_some(0),
        (Some(b), Some(_)) => commits_only_here(&ws.root, &format!("refs/heads/{b}")),
        (None, Some(_)) => None,
    };
    if elsewhere {
        let p = topic.as_ref().and_then(|t| t.place.as_ref());
        unknown = p.map(|p| crate::next::elsewhere(&p.path, topic.as_ref()));
    } else if let Some(why) = &error {
        let at = asked_at.as_deref().unwrap_or("?");
        let text = format!("GitHub could not be asked ({at}): {why}; a project that does not use its pull requests says so with `workflow.delivery`");
        unknown = Some(Reason::new(
            "remote_unknown",
            json!({ "why": why, "at": at }),
            text,
        ));
    } else if unpushed.is_none() && policy.asks_push() {
        let b = branch.as_deref().unwrap_or("?");
        let text = format!("there is no branch {b} here");
        unknown = Some(Reason::new("no_branch", json!({ "branch": b }), text));
    }
    let joint = match whole {
        Some(t) => {
            let head = Head {
                commit: tip.clone(),
                dirty: uncommitted != Some(false),
            };
            if gone || dir == ws.root {
                store.joint_standing(t, &head)?
            } else {
                LocalWorkspace::open_at(dir.clone())?.joint_standing(t, &head)?
            }
        }
        None => Joint::NotNeeded,
    };
    let closed = match whole {
        Some(t) => t.closed,
        None => store.get_issue_row(target)?.status == "done",
    };
    let remote = branch
        .as_ref()
        .and_then(|b| git(&ws.root, &["config", &format!("branch.{b}.remote")]))
        .or_else(|| remotes.lines().find(|r| *r == "origin").map(str::to_string))
        .or_else(|| remotes.lines().next().map(str::to_string));
    Ok(Gathered {
        place: delivery::Place {
            target: target.into(),
            is_topic: whole.is_some(),
            branch: branch.clone().unwrap_or_default(),
            remote: remote.unwrap_or_else(|| "origin".into()),
            asked_at,
            unknown,
        },
        seen: Seen {
            open_stages: Some(open_stages),
            uncommitted,
            unpushed,
            pull,
            may_merge,
            undecided: Some(undecided),
            review_required: review_required(&ws.root),
            policy,
            joint,
            since_merge,
            closed,
        },
        issues,
        topic,
        dir,
        gone,
        branch,
    })
}

/// Where an issue's own acceptance was, when its branch went on since.
fn older_acceptance(store: &LocalWorkspace, found: &Gathered) -> Option<String> {
    if found.place.is_topic {
        return None;
    }
    let run = store.run_ids_for_issue(found.issues.first()?).pop()?;
    let evidence = crate::workspace::load_evidence(&store.workspace, &run);
    let mut all = evidence.checks.iter().rev();
    let last = all.find(|c| c.check == crate::quality::GREEN_CHECK && c.status != "skipped")?;
    let commit = last.commit.as_deref()?;
    let range = format!("{commit}..refs/heads/{}", found.branch.as_deref()?);
    let n = git(&store.workspace.root, &["rev-list", "--count", &range])?;
    let short = commit.get(..10).unwrap_or(commit);
    (n != "0").then(|| {
        format!(
            "its acceptance {} on {short}, {n} commit(s) before the last one",
            last.status
        )
    })
}

/// Look at the delivery of an issue or a topic, and ask GitHub.
pub fn look(store: &LocalWorkspace, target: &str) -> Result<Value, WorkspaceError> {
    let found = gather(store, target, Ask::Now)?;
    let items = items(&found.seen);
    let self_answered: Vec<String> = decisions::list(&store.workspace)?
        .into_iter()
        .filter(|d| d.self_answered && d.issues.iter().any(|i| found.issues.contains(i)))
        .map(|d| format!("{} {}", d.id, d.question))
        .collect();
    Ok(json!({
        "target": target,
        "issues": found.issues,
        "topic": found.topic.as_ref().map(|t| &t.id),
        "directory": found.dir.display().to_string(),
        "directory_gone": found.gone,
        "branch": found.branch,
        "policy": found.seen.policy,
        "finished": items.iter().all(|i| i.answer == Answer::Good),
        "step": found.step(),
        "items": items,
        // Neither is a reason to stop, but somebody should look.
        "notes": older_acceptance(store, &found).into_iter().collect::<Vec<_>>(),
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
