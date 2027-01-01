//! Topics: several issues delivered together (PDR-023).
//!
//! A topic's members share a worktree and a branch, and are verified once, on
//! the commit the topic ends with. Which issue has to wait for which is
//! recorded next to them. Both are in the state db, a team's on its host, and
//! every change is checked and written in one transaction (PDR-030). Who writes
//! in a directory is in the machine registry, because a directory is on one
//! machine.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::json;
use storage::machines::Registry;
use storage::time::{rfc3339, unix_now};
pub use storage::topics::{Awaiting, IssueDependencies, Member, Place, Topic};
use storage::worktrees::NewWorktree;
use storage::{RunStartRow, StateWrite, WorkspaceError, WorkspaceStore};

use crate::check_reuse::{misfits, Environments, Head};
use crate::delivery::Joint;
use crate::gate::{CheckRecord, GateContext};
use crate::quality::{self, RedProof};
use crate::reason::Reason;
use crate::workspace::{load_evidence, LocalWorkspace, Workspace, WorktreeSpec};

/// A clause that keeps an issue from being delivered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Returned {
    pub issue: String,
    pub reasons: Vec<String>,
}

/// What a joint acceptance came to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Verification {
    pub topic: String,
    pub commit: String,
    /// The checks ran; otherwise the commit had a result already.
    pub executed: bool,
    pub passed: bool,
    /// Issues whose stage is completed with this evidence.
    pub completed: Vec<String>,
    pub returned: Vec<Returned>,
    /// Failures that belong to no member.
    pub unattributed: Vec<String>,
}

/// An issue another one has to wait for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unmet {
    pub issue: String,
    pub why: String,
    pub reason: Reason,
}

fn refuse<T>(why: impl std::fmt::Display) -> Result<T, WorkspaceError> {
    Err(WorkspaceError::InvalidState(format!("topic:{why}")))
}

/// Files topics and dependencies were kept in before; they are read once.
const TOPICS_REL: &str = "artifacts/_topics";
const DEPENDENCIES_REL: &str = "artifacts/_deps";
const IMPORTED: &str = "topics_imported";

/// Files of `dir` with what they are about.
fn old_files(ws: &Workspace, dir: &str) -> Vec<(String, PathBuf)> {
    let all = std::fs::read_dir(ws.state.join(dir));
    let all = all.into_iter().flatten().flatten().map(|f| f.path());
    all.filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| Some((p.file_stem()?.to_str()?.to_string(), p.clone())))
        .collect()
}

/// Take over topics and dependencies from the files of an earlier version,
/// once. The files stay and are not looked at again.
pub(crate) fn import_files(store: &mut LocalWorkspace) -> Result<(), WorkspaceError> {
    let ws = store.workspace.clone();
    let (topics, dependencies) = (old_files(&ws, TOPICS_REL), old_files(&ws, DEPENDENCIES_REL));
    if topics.is_empty() && dependencies.is_empty() {
        return Ok(());
    }
    if store.read(|db| db.get_meta(IMPORTED))?.is_some() {
        return Ok(());
    }
    // One that cannot be read must not keep every command from working.
    fn readable<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
        crate::records::read(path).unwrap_or_else(|e| {
            eprintln!("topics: not taken over: {e}");
            None
        })
    }
    store.write(|tx| {
        if tx.get_meta(IMPORTED)?.is_some() {
            return Ok(());
        }
        let known = tx.list_topics()?;
        for (id, path) in &topics {
            if let Some(topic) = readable::<Topic>(path) {
                if topic.id == *id && !known.iter().any(|t| t.id == *id) {
                    tx.put_topic(&topic)?;
                }
            }
        }
        let known = tx.list_issue_dependencies()?;
        for (issue, path) in &dependencies {
            let on = readable::<Vec<String>>(path).unwrap_or_default();
            if !on.is_empty() && !known.iter().any(|d| d.issue == *issue) {
                let issue = issue.clone();
                tx.put_issue_dependencies(&IssueDependencies { issue, on })?;
            }
        }
        tx.set_meta(IMPORTED, 1)
    })
}

fn find(all: Vec<Topic>, id: &str) -> Result<Topic, WorkspaceError> {
    all.into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| WorkspaceError::NotFound(format!("topic {id}")))
}

pub fn get(store: &LocalWorkspace, id: &str) -> Result<Topic, WorkspaceError> {
    find(list(store)?, id)
}

/// Every topic, oldest first.
pub fn list(store: &LocalWorkspace) -> Result<Vec<Topic>, WorkspaceError> {
    store.read(|db| db.list_topics())
}

/// The open topic an issue belongs to.
pub fn of_issue(store: &LocalWorkspace, issue: &str) -> Result<Option<Topic>, WorkspaceError> {
    Ok(open_of(list(store)?, issue))
}

fn open_of(all: Vec<Topic>, issue: &str) -> Option<Topic> {
    all.into_iter()
        .find(|t| !t.closed && t.member(issue).is_some())
}

/// Read, change and write a topic in one transaction.
fn change<T>(
    store: &mut LocalWorkspace,
    id: &str,
    f: impl FnOnce(&dyn StateWrite, &mut Topic) -> Result<T, WorkspaceError>,
) -> Result<T, WorkspaceError> {
    store.write(|tx| {
        let was = find(tx.list_topics()?, id)?;
        let mut topic = was.clone();
        let out = f(tx, &mut topic)?;
        if topic != was {
            tx.put_topic(&topic)?;
        }
        Ok(out)
    })
}

/// Let an issue join an open topic, whatever its other members are at.
pub(crate) fn join(
    tx: &dyn StateWrite,
    id: &str,
    issue: &str,
    alone: bool,
) -> Result<Topic, WorkspaceError> {
    let all = tx.list_topics()?;
    let mut topic = find(all.clone(), id)?;
    if topic.closed {
        return refuse(format!(
            "{id} is closed; create another one for {issue}: popsicle topic create \"<title>\" --issues {issue}"
        ));
    }
    let row = tx
        .get_issue(issue)?
        .ok_or_else(|| WorkspaceError::NotFound(issue.into()))?;
    if row.status == "done" {
        return refuse(format!("{issue} is closed already"));
    }
    if let Some(other) = open_of(all, issue).filter(|t| t.id != id) {
        return refuse(format!(
            "{issue} belongs to the topic {} already; take it out first: popsicle topic remove {} --issue {issue}",
            other.id, other.id
        ));
    }
    match topic.member_mut(issue) {
        Some(m) => m.alone = alone,
        None => {
            if crate::workspace::active_run(tx, issue)?.is_some() {
                return refuse(format!(
                    "{issue} is under way in a directory of its own; finish it there. An issue joins a topic before it starts"
                ));
            }
            topic.members.push(Member {
                issue: issue.into(),
                alone,
                ..Default::default()
            });
        }
    }
    tx.put_topic(&topic)?;
    Ok(topic)
}

pub fn create(
    store: &mut LocalWorkspace,
    title: &str,
    description: &str,
    issues: &[String],
) -> Result<Topic, WorkspaceError> {
    if title.trim().is_empty() {
        return refuse("a topic needs a title");
    }
    // Not a counter: two machines of a team would hand out the same number.
    let unique = ulid::Ulid::generate().to_string().to_lowercase();
    let id = format!("t-{}", &unique[unique.len() - 6..]);
    let topic = Topic {
        branch: format!("topic/{id}"),
        id: id.clone(),
        title: title.trim().into(),
        description: description.into(),
        created_at: rfc3339(unix_now()),
        closed: false,
        members: Vec::new(),
        base_sha: String::new(),
        place: None,
    };
    store.write(|tx| {
        tx.put_topic(&topic)?;
        issues
            .iter()
            .try_fold(topic, |_, issue| join(tx, &id, issue, false))
    })
}

pub fn add(
    store: &mut LocalWorkspace,
    id: &str,
    issue: &str,
    alone: bool,
) -> Result<Topic, WorkspaceError> {
    store.write(|tx| join(tx, id, issue, alone))
}

pub fn remove(store: &mut LocalWorkspace, id: &str, issue: &str) -> Result<Topic, WorkspaceError> {
    change(store, id, |tx, t| {
        if t.member(issue).is_none() {
            return Err(WorkspaceError::NotFound(format!("{issue} in topic {id}")));
        }
        if crate::workspace::active_run(tx, issue)?.is_some() {
            return refuse(format!("{issue} is under way in the topic's directory"));
        }
        t.members.retain(|m| m.issue != issue);
        Ok(t.clone())
    })
}

/// State of a topic's pull request as the hosting service has it: `merged`,
/// `open`, `closed`, `none`, or `unknown` when it cannot be asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PullRequest {
    pub state: String,
    pub url: Option<String>,
}

pub fn pull_request(root: &Path, branch: &str) -> PullRequest {
    let unknown = || PullRequest {
        state: "unknown".into(),
        url: None,
    };
    let args = ["pr", "list", "--head", branch, "--state", "all"];
    let out = std::process::Command::new("gh")
        .args(args)
        .args(["--limit", "1", "--json", "url,state"])
        .current_dir(root)
        .env("GH_PROMPT_DISABLED", "1")
        .output();
    let Some(list) = out
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok())
    else {
        return unknown();
    };
    match list.as_array().map(Vec::as_slice) {
        Some([]) => PullRequest {
            state: "none".into(),
            url: None,
        },
        Some([pr, ..]) => PullRequest {
            state: pr["state"].as_str().unwrap_or("unknown").to_lowercase(),
            url: pr["url"].as_str().map(str::to_string),
        },
        None => unknown(),
    }
}

pub fn close(store: &mut LocalWorkspace, id: &str) -> Result<Topic, WorkspaceError> {
    let topic = get(store, id)?;
    let after_merge = crate::project_config::load_project_config(&store.workspace.root)
        .map(|c| c.workflow.close_after_merge)
        .unwrap_or(false);
    if after_merge {
        let pr = pull_request(&store.workspace.root, &topic.branch);
        if pr.state != "merged" {
            return refuse(format!(
                "the pull request of {} is {}, and the project closes topics after the merge",
                topic.branch, pr.state
            ));
        }
    }
    change(store, id, |tx, t| {
        let mut open = Vec::new();
        for m in &t.members {
            if tx.get_issue(&m.issue)?.is_some_and(|i| i.status != "done") {
                open.push(m.issue.clone());
            }
        }
        if !open.is_empty() {
            return refuse(format!("{id} has open issues: {}", open.join(", ")));
        }
        t.closed = true;
        Ok(t.clone())
    })
}

// ---- dependencies ----

/// Issues `key` has to wait for.
pub fn dependencies(store: &LocalWorkspace, key: &str) -> Result<Vec<String>, WorkspaceError> {
    Ok(on_of(&store.read(|db| db.list_issue_dependencies())?, key))
}

fn on_of(all: &[IssueDependencies], key: &str) -> Vec<String> {
    let of = all.iter().find(|d| d.issue == key);
    of.map(|d| d.on.clone()).unwrap_or_default()
}

/// The way from `from` to `to` along dependencies, if there is one.
fn path_between(all: &[IssueDependencies], from: &str, to: &str) -> Option<Vec<String>> {
    let mut seen = BTreeSet::new();
    let mut open = vec![vec![from.to_string()]];
    while let Some(path) = open.pop() {
        let last = path.last().cloned().unwrap_or_default();
        if last == to {
            return Some(path);
        }
        if seen.insert(last.clone()) {
            for next in on_of(all, &last) {
                open.push([path.clone(), vec![next]].concat());
            }
        }
    }
    None
}

/// Let `key` wait for `on` as well; returns everything it waits for.
pub(crate) fn wait_for(
    tx: &dyn StateWrite,
    key: &str,
    on: &[String],
) -> Result<Vec<String>, WorkspaceError> {
    for k in std::iter::once(key).chain(on.iter().map(String::as_str)) {
        if tx.get_issue(k)?.is_none() {
            return Err(WorkspaceError::NotFound(k.into()));
        }
    }
    let known = tx.list_issue_dependencies()?;
    let mut all = on_of(&known, key);
    for k in on {
        if let Some(path) = path_between(&known, k, key) {
            return refuse(format!(
                "{key} cannot wait for {k}: that would be a circle ({} → {k})",
                [vec![key.to_string()], path].concat()[1..].join(" → ")
            ));
        }
        if !all.contains(k) {
            all.push(k.clone());
        }
    }
    tx.put_issue_dependencies(&IssueDependencies {
        issue: key.into(),
        on: all.clone(),
    })?;
    Ok(all)
}

pub fn depend(
    store: &mut LocalWorkspace,
    key: &str,
    on: &[String],
) -> Result<Vec<String>, WorkspaceError> {
    store.write(|tx| wait_for(tx, key, on))
}

pub fn undepend(
    store: &mut LocalWorkspace,
    key: &str,
    on: &[String],
) -> Result<Vec<String>, WorkspaceError> {
    store.get_issue(key)?;
    store.write(|tx| {
        let mut all = on_of(&tx.list_issue_dependencies()?, key);
        all.retain(|k| !on.contains(k));
        tx.put_issue_dependencies(&IssueDependencies {
            issue: key.into(),
            on: all.clone(),
        })?;
        Ok(all)
    })
}

/// Dependencies that are not met: neither closed nor, in the same topic, done
/// up to joint acceptance.
pub fn unmet(store: &LocalWorkspace, key: &str) -> Result<Vec<Unmet>, WorkspaceError> {
    let topic = of_issue(store, key)?;
    let mut out = Vec::new();
    for issue in dependencies(store, key)? {
        let reason = match store.get_issue(&issue) {
            Ok(i) if i.status == "done" => continue,
            Ok(i) => {
                let text = format!("{} ({})", i.title, i.status.replace('_', " "));
                Reason::new("open", json!({ "title": i.title }), text)
            }
            Err(_) => Reason::new("unknown_issue", json!({}), "it does not exist"),
        };
        let member = topic.as_ref().and_then(|t| t.member(&issue));
        if let Some(m) = member {
            if arrived(store, m)? {
                continue;
            }
        }
        out.push(Unmet {
            issue,
            why: reason.text.clone(),
            reason,
        });
    }
    Ok(out)
}

pub fn describe_unmet(unmet: &[Unmet]) -> String {
    let all: Vec<String> = unmet
        .iter()
        .map(|u| format!("{}: {}", u.issue, u.why))
        .collect();
    all.join("; ")
}

// ---- directories ----

fn registry() -> Result<Registry, WorkspaceError> {
    Registry::open(&crate::global_config::global_home()?)
}

/// What a place's machine is called: this one by its registered name, others
/// by the name they had when the work began.
pub fn machine_name(place: &Place) -> String {
    let here = || -> Option<String> {
        let home = crate::global_config::global_home().ok()?;
        (storage::machines::check_origin(&home).ok()? == place.machine).then_some(())?;
        crate::machine::registered_name(&home)
    };
    here().unwrap_or_else(|| place.machine_name.clone())
}

fn directory(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

/// Record a worktree popsicle has just made.
pub(crate) fn record_worktree(
    ws: &Workspace,
    spec: &WorktreeSpec,
    base_sha: &str,
    topic: Option<&str>,
) -> Result<(), WorkspaceError> {
    let new = NewWorktree {
        path: &directory(&spec.path),
        workspace_id: &storage::remote::config::workspace_id_of(&ws.state),
        topic,
        branch: &spec.branch,
        base_sha,
    };
    registry()?.add_worktree(&new, unix_now())
}

pub(crate) fn forget_worktree(path: &Path) {
    if let Ok(registry) = registry() {
        let _ = registry.forget_worktree(&directory(path));
    }
}

/// Let `run_id` write at `path`. A run that has ended does not stand in the
/// way; another one does unless `explicit`. A directory popsicle did not make
/// is not its to give.
pub(crate) fn hold(
    store: &LocalWorkspace,
    path: &Path,
    issue: &str,
    run_id: &str,
    explicit: bool,
) -> Result<bool, WorkspaceError> {
    let home = crate::global_config::global_home()?;
    let Some(mut registry) = Registry::open_existing(&home)? else {
        return Ok(false);
    };
    let may_replace = |h: &storage::worktrees::Holder| {
        explicit
            || match store.run_row(&h.run_id) {
                Ok(Some(_)) => !store.run_is_open(&h.run_id).unwrap_or(true),
                // Someone is starting it this moment, or it never came to be.
                Ok(None) => unix_now() - h.since > 60,
                Err(_) => false,
            }
    };
    let path = directory(path);
    match registry.take_worktree(&path, issue, run_id, may_replace, unix_now())? {
        None => Ok(false),
        Some(Ok(())) => Ok(true),
        Some(Err(h)) => Err(WorkspaceError::InvalidState(format!(
            "directory:{path}:{} is writing there since {} (run {}); wait until it is done, or take the directory over with `popsicle worktree take --run {run_id}`",
            h.issue_key,
            rfc3339(h.since),
            h.run_id
        ))),
    }
}

/// Make `run_id` the one that writes in the store's worktree. While another
/// run does, only `explicit` hands it over.
pub fn take(
    store: &mut LocalWorkspace,
    run_id: &str,
    explicit: bool,
) -> Result<(), WorkspaceError> {
    let run = store
        .run_row(run_id)?
        .ok_or_else(|| WorkspaceError::NotFound(format!("run {run_id}")))?;
    if !store.run_is_open(run_id)? {
        return refuse(format!("run {run_id} has ended"));
    }
    let root = store.workspace.root.clone();
    if hold(store, &root, &run.issue_key, run_id, explicit)? {
        Ok(())
    } else {
        refuse(format!(
            "{} is not a worktree popsicle made; nothing has to be taken over there",
            root.display()
        ))
    }
}

pub fn release(_store: &mut LocalWorkspace, run_id: &str) -> Result<(), WorkspaceError> {
    match Registry::open_existing(&crate::global_config::global_home()?)? {
        Some(registry) => registry.release_worktrees(run_id),
        None => Ok(()),
    }
}

/// Start an issue where it belongs: in the one worktree of its topic, else
/// where the store is. `worktree` asks for one of its own (an empty path: the
/// usual place), which a member of a topic does not get.
pub fn start(
    store: &mut LocalWorkspace,
    key: &str,
    pipeline: &str,
    worktree: Option<&str>,
) -> Result<(RunStartRow, Option<WorktreeSpec>), WorkspaceError> {
    let topic = of_issue(store, key)?;
    let path = |p: &str| (!p.is_empty()).then(|| p.to_string());
    let Some(topic) = topic else {
        return match worktree {
            Some(p) => store
                .start_run_in_worktree(key, "", pipeline, path(p).as_deref())
                .map(|(run, spec)| (run, Some(spec))),
            None => store.start_run(key, "", pipeline, None).map(|r| (r, None)),
        };
    };
    if worktree.is_some() {
        return refuse(format!(
            "{key} belongs to {}, and a topic has one worktree for all its issues: start it without --worktree, or take it out first with `popsicle topic remove {} --issue {key}`",
            topic.id, topic.id
        ));
    }
    store.can_start(key)?;
    let mut there = open_place(store, &topic)?;
    let spec = WorktreeSpec {
        path: there.workspace.root.clone(),
        branch: topic.branch.clone(),
    };
    let run = there.start_run(key, "", pipeline, Some(&spec))?;
    Ok((run, Some(spec)))
}

/// The topic's directory, made when the first member starts, and again on its
/// branch when someone removed it.
fn open_place(store: &mut LocalWorkspace, topic: &Topic) -> Result<LocalWorkspace, WorkspaceError> {
    let machine = storage::machines::check_origin(&crate::global_config::global_home()?)?;
    if let Some(place) = &topic.place {
        if place.machine != machine {
            return refuse(format!(
                "{} is worked on in {} on {}; continue there, or take the issue out of the topic (`popsicle topic remove`) to do it here",
                topic.id,
                place.path,
                machine_name(place)
            ));
        }
        if Path::new(&place.path).is_dir() {
            return LocalWorkspace::open_at(PathBuf::from(&place.path));
        }
    }
    let spec = store.add_worktree(&topic.id, &topic.branch, None, true)?;
    let base = crate::gate::head_commit(&spec.path).0.unwrap_or_default();
    record_worktree(&store.workspace, &spec, &base, Some(&topic.id))?;
    change(store, &topic.id, |_, t| {
        if t.base_sha.is_empty() {
            t.base_sha.clone_from(&base);
        }
        t.place = Some(Place {
            machine,
            machine_name: crate::machine::this_name(),
            path: spec.path.display().to_string(),
        });
        Ok(())
    })?;
    LocalWorkspace::open_at(spec.path)
}

// ---- joint acceptance ----

/// Whether a member has done all it can before joint acceptance.
fn arrived(store: &LocalWorkspace, m: &Member) -> Result<bool, WorkspaceError> {
    if store.get_issue(&m.issue)?.status == "done" {
        return Ok(true);
    }
    if let Some(a) = &m.awaiting {
        return store.run_is_open(&a.run_id);
    }
    // Verified alone, or with an earlier joint acceptance.
    let Some(run) = store.run_ids_for_issue(&m.issue).pop() else {
        return Ok(false);
    };
    store.is_past_joint_checks(&run)
}

/// Note that a member's run waits, and let others use the directory.
pub(crate) fn wait(
    store: &mut LocalWorkspace,
    topic: &str,
    issue: &str,
    run_id: &str,
    stage: &str,
) -> Result<(), WorkspaceError> {
    let commit = crate::gate::head_commit(&store.workspace.root).0;
    change(store, topic, |_, t| {
        if let Some(m) = t.member_mut(issue) {
            m.returned.clear();
            m.awaiting = Some(Awaiting {
                run_id: run_id.into(),
                stage: stage.into(),
                commit: commit.unwrap_or_default(),
                at: rfc3339(unix_now()),
            });
        }
        Ok(())
    })?;
    registry()?.release_worktrees(run_id)
}

/// Members the topic still waits for, and why.
pub fn missing(store: &LocalWorkspace, topic: &Topic) -> Result<Vec<Unmet>, WorkspaceError> {
    let mut out = Vec::new();
    for m in &topic.members {
        if arrived(store, m)? {
            continue;
        }
        let reason = match store.active_run_id(&m.issue)? {
            None => Reason::new("not_started", json!({}), "not started"),
            Some(_) if !m.returned.is_empty() => {
                Reason::new("sent_back", json!({ "clauses": m.returned }), "sent back")
            }
            Some(run) => {
                let stage = store.current_stage(&run)?;
                let text = format!("under way in `{stage}`");
                Reason::new("under_way", json!({ "stage": stage }), text)
            }
        };
        out.push(Unmet {
            issue: m.issue.clone(),
            why: reason.text.clone(),
            reason,
        });
    }
    Ok(out)
}

fn evidence_of(ctx: &GateContext, topic: &str) -> crate::workspace::RunEvidence {
    let ws = Workspace {
        root: ctx.root.to_path_buf(),
        state: ctx.state_dir.to_path_buf(),
    };
    load_evidence(&ws, topic)
}

/// The last joint result of a check that is about `head`, whatever it came to.
fn result_for<'a>(
    ctx: &GateContext,
    topic: &str,
    evidence: &'a [CheckRecord],
    check: &str,
    head: &Head,
    environments: &Environments,
) -> Option<&'a CheckRecord> {
    evidence
        .iter()
        .rev()
        .filter(|c| c.check == check)
        .find(|c| misfits(ctx, topic, c, head, environments).is_empty())
}

/// The passed joint results of a topic for exactly this commit, configuration
/// and environment, one per check.
pub(crate) fn results(
    ctx: &GateContext,
    topic: &str,
    checks: &[String],
) -> Option<Vec<CheckRecord>> {
    let (commit, dirty) = crate::gate::head_commit(ctx.root);
    let head = Head { commit, dirty };
    let (evidence, environments) = (evidence_of(ctx, topic), Environments::default());
    checks
        .iter()
        .map(|name| {
            result_for(ctx, topic, &evidence.checks, name, &head, &environments)
                .filter(|c| c.status == "passed")
                .cloned()
        })
        .collect()
}

/// What the joint acceptance says about `head`: of every product in `ctxs`,
/// by the conditions [`verify`] takes an earlier result over on.
pub(crate) fn standing(
    ctxs: &[GateContext],
    topic: &Topic,
    checks: &[String],
    head: &Head,
) -> Joint {
    let Some(ctx) = ctxs.first() else {
        return Joint::Never;
    };
    let all = evidence_of(ctx, &topic.id).checks;
    let Some(last) = all.iter().rev().find(|c| checks.contains(&c.check)) else {
        return Joint::Never;
    };
    let environments = Environments::default();
    let commit = |c: &CheckRecord| c.commit.clone().unwrap_or_default();
    let mut missing = false;
    for (ctx, check) in ctxs.iter().flat_map(|x| checks.iter().map(move |c| (x, c))) {
        match result_for(ctx, &topic.id, &all, check, head, &environments) {
            Some(r) if r.status == "passed" => {}
            Some(r) => {
                return Joint::Failed {
                    commit: commit(r),
                    detail: r.detail.clone(),
                }
            }
            None => missing = true,
        }
    }
    // One that waits for it has to be completed with it.
    let waiting: Vec<&str> = topic
        .members
        .iter()
        .filter(|m| m.awaiting.is_some())
        .map(|m| m.issue.as_str())
        .collect();
    if !missing && waiting.is_empty() {
        return Joint::Applies {
            commit: head.commit.clone().unwrap_or_default(),
        };
    }
    // The product it was for is not recorded; any of them may fit.
    let mut why = ctxs
        .iter()
        .map(|x| misfits(x, &topic.id, last, head, &environments))
        .min_by_key(Vec::len)
        .unwrap_or_default();
    if why.is_empty() && missing {
        let text = "not every product of the topic was verified";
        why.push(Reason::new("other_products", json!({}), text));
    }
    if !waiting.is_empty() {
        let text = format!("{} came after it", waiting.join(", "));
        why.push(Reason::new("members", json!({ "issues": waiting }), text));
    }
    let since = |from: &str| -> Option<u64> {
        let range = format!("{from}..{}", head.commit.as_deref()?);
        let args = ["rev-list", "--count", &range];
        crate::wrapup::git(ctx.root, &args)?.parse().ok()
    };
    Joint::Before {
        commits: last.commit.as_deref().and_then(since),
        commit: commit(last),
        status: last.status.clone(),
        why,
    }
}

/// Verify the topic once, on the commit its directory is at, and complete
/// every member that waits, or none.
pub fn verify(
    store: &mut LocalWorkspace,
    id: &str,
    wait: bool,
) -> Result<Verification, WorkspaceError> {
    let topic = get(store, id)?;
    if topic.closed || topic.members.is_empty() {
        return refuse(format!("{id} has nothing to verify"));
    }
    let missing = missing(store, &topic)?;
    if !missing.is_empty() {
        return refuse(format!(
            "{id} cannot be verified yet, it waits for {}",
            describe_unmet(&missing)
        ));
    }
    let mut there = open_place(store, &topic)?;
    let root = there.workspace.root.clone();
    let (Some(commit), dirty) = crate::gate::head_commit(&root) else {
        return refuse(format!("{} is not a git checkout", root.display()));
    };
    if dirty {
        return refuse(format!(
            "commit (or remove) the changes in {} first: a topic is verified on a commit",
            root.display()
        ));
    }
    let mut out = Verification {
        topic: id.into(),
        commit,
        ..Default::default()
    };
    // Every product a member changes, with the members that change it.
    let mut products: Vec<(String, Vec<&Member>)> = Vec::new();
    for m in &topic.members {
        let product = there.get_issue(&m.issue)?.product_id;
        match products.iter_mut().find(|(p, _)| *p == product) {
            Some((_, members)) => members.push(m),
            None => products.push((product, vec![m])),
        }
    }
    let mut failures: Vec<(Option<String>, String)> = Vec::new();
    let mut verified = true;
    for (product, members) in &products {
        let (records, executed) = there.joint_checks(&topic, product, wait)?;
        out.executed |= executed;
        for record in records {
            verified &= record.status == "passed";
            failures.extend(attribute(&there, id, product, members, &record)?);
        }
    }
    failures.sort();
    failures.dedup();
    out.passed = verified && failures.is_empty();
    for (issue, why) in failures {
        match issue {
            None => out.unattributed.push(why),
            Some(issue) => match out.returned.iter_mut().find(|r| r.issue == issue) {
                Some(r) => r.reasons.push(why),
                None => out.returned.push(Returned {
                    issue,
                    reasons: vec![why],
                }),
            },
        }
    }
    if !out.passed {
        change(&mut there, id, |_, t| {
            for r in &out.returned {
                if let Some(m) = t.member_mut(&r.issue) {
                    m.awaiting = None;
                    m.returned.clone_from(&r.reasons);
                }
            }
            Ok(())
        })?;
        return Ok(out);
    }
    for m in &topic.members {
        if let Some(a) = &m.awaiting {
            there.complete_jointly(&a.stage, &a.run_id)?;
            out.completed.push(m.issue.clone());
            change(&mut there, id, |_, t| {
                if let Some(m) = t.member_mut(&m.issue) {
                    m.awaiting = None;
                }
                Ok(())
            })?;
        }
    }
    Ok(out)
}

/// What a joint result says against each member: `(issue, reason)`, without
/// an issue when it is nobody's.
fn attribute(
    store: &LocalWorkspace,
    topic: &str,
    product: &str,
    members: &[&Member],
    record: &CheckRecord,
) -> Result<Vec<(Option<String>, String)>, WorkspaceError> {
    let mut out = Vec::new();
    let ws = &store.workspace;
    let Some(clauses) = quality::clauses_at(&ws.root, &ws.state, topic, record) else {
        if record.status != "passed" {
            out.push((
                None,
                format!("{} ({product}): {}", record.check, record.detail),
            ));
        }
        return Ok(out);
    };
    let mut owned = BTreeSet::new();
    for m in members {
        let Some(run) = store.run_ids_for_issue(&m.issue).pop() else {
            continue;
        };
        let targets = store.target_intents(&run)?;
        let red: Option<RedProof> = quality::red_of(&load_evidence(ws, &run)).cloned();
        for id in quality::against(&targets, red.as_ref(), &clauses) {
            owned.insert(id.clone());
            out.push((Some(m.issue.clone()), id));
        }
    }
    for id in clauses.failed() {
        if !owned.contains(&id) {
            out.push((None, id));
        }
    }
    if out.is_empty() && record.status != "passed" {
        out.push((
            None,
            format!("{} ({product}): {}", record.check, record.detail),
        ));
    }
    Ok(out)
}
