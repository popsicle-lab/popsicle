//! Topics: several issues delivered together (PDR-023).
//!
//! A topic's members share a worktree and a branch, and are verified once, on
//! the commit the topic ends with. Which issue has to wait for which is
//! recorded next to them. Both are files in the workspace state, which a team
//! synchronizes; who writes in a directory is in the machine registry, because
//! a directory is on one machine.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use storage::machines::Registry;
use storage::time::{rfc3339, unix_now};
use storage::worktrees::NewWorktree;
use storage::{RunStartRow, WorkspaceError, WorkspaceStore};

use crate::gate::{CheckRecord, GateContext};
use crate::quality::{self, RedProof};
use crate::workspace::{load_evidence, LocalWorkspace, Workspace, WorktreeSpec};

const TOPICS_REL: &str = "artifacts/_topics";
const DEPENDENCIES_REL: &str = "artifacts/_deps";

/// The machine and directory a topic is worked on in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub machine: String,
    pub machine_name: String,
    pub path: String,
}

/// A member's run that has done its part and waits for joint acceptance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Awaiting {
    pub run_id: String,
    pub stage: String,
    pub commit: String,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub issue: String,
    /// Verified on its own first, for risky changes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awaiting: Option<Awaiting>,
    /// Why the last joint acceptance sent it back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub returned: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub created_at: String,
    #[serde(default)]
    pub closed: bool,
    pub members: Vec<Member>,
    pub branch: String,
    /// Commit the branch started from; empty until the first member starts.
    #[serde(default)]
    pub base_sha: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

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
}

fn io(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

fn refuse<T>(why: impl std::fmt::Display) -> Result<T, WorkspaceError> {
    Err(WorkspaceError::InvalidState(format!("topic:{why}")))
}

impl Topic {
    pub fn member(&self, issue: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.issue == issue)
    }

    fn member_mut(&mut self, issue: &str) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.issue == issue)
    }
}

// ---- files ----

pub(crate) fn read<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>, WorkspaceError> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| io(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
    }
}

pub(crate) fn write(path: &Path, value: &impl Serialize) -> Result<(), WorkspaceError> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(io)?;
    // `.tmp` files are not synchronized.
    let tmp = parent.join(format!(".{}.tmp", ulid::Ulid::generate()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(value).map_err(io)?).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

/// One change at a time to the topic and dependency files of this machine.
pub(crate) fn locked<T>(
    ws: &Workspace,
    f: impl FnOnce() -> Result<T, WorkspaceError>,
) -> Result<T, WorkspaceError> {
    std::fs::create_dir_all(&ws.state).map_err(io)?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(ws.state.join("topics.lock"))
        .map_err(io)?;
    lock.lock().map_err(io)?;
    f()
}

fn topic_path(ws: &Workspace, id: &str) -> Result<PathBuf, WorkspaceError> {
    if !crate::packs::is_plain_name(id) {
        return Err(WorkspaceError::NotFound(format!("topic {id}")));
    }
    Ok(ws.state.join(TOPICS_REL).join(format!("{id}.json")))
}

pub fn get(ws: &Workspace, id: &str) -> Result<Topic, WorkspaceError> {
    read(&topic_path(ws, id)?)?.ok_or_else(|| WorkspaceError::NotFound(format!("topic {id}")))
}

/// Every topic, oldest first.
pub fn list(ws: &Workspace) -> Result<Vec<Topic>, WorkspaceError> {
    let mut out: Vec<Topic> = Vec::new();
    for file in std::fs::read_dir(ws.state.join(TOPICS_REL))
        .into_iter()
        .flatten()
        .flatten()
    {
        if file.path().extension().is_some_and(|e| e == "json") {
            out.extend(read::<Topic>(&file.path())?);
        }
    }
    out.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
    Ok(out)
}

/// The open topic an issue belongs to.
pub fn of_issue(ws: &Workspace, issue: &str) -> Result<Option<Topic>, WorkspaceError> {
    Ok(list(ws)?
        .into_iter()
        .find(|t| !t.closed && t.member(issue).is_some()))
}

fn change<T>(
    ws: &Workspace,
    id: &str,
    f: impl FnOnce(&mut Topic) -> Result<T, WorkspaceError>,
) -> Result<T, WorkspaceError> {
    locked(ws, || {
        let mut topic = get(ws, id)?;
        let out = f(&mut topic)?;
        write(&topic_path(ws, id)?, &topic)?;
        Ok(out)
    })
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
    let ws = store.workspace.clone();
    for issue in issues {
        can_join(store, None, issue)?;
    }
    locked(&ws, || write(&topic_path(&ws, &id)?, &topic))?;
    for issue in issues {
        add(store, &id, issue, false)?;
    }
    get(&ws, &id)
}

/// An open issue that is in no other topic.
fn can_join(store: &LocalWorkspace, id: Option<&str>, issue: &str) -> Result<(), WorkspaceError> {
    if store.get_issue(issue)?.status == "done" {
        return refuse(format!("{issue} is closed already"));
    }
    match of_issue(&store.workspace, issue)? {
        Some(t) if Some(t.id.as_str()) != id => {
            refuse(format!("{issue} belongs to the topic {} already", t.id))
        }
        _ => Ok(()),
    }
}

pub fn add(
    store: &mut LocalWorkspace,
    id: &str,
    issue: &str,
    alone: bool,
) -> Result<Topic, WorkspaceError> {
    can_join(store, Some(id), issue)?;
    if store.active_run_id(issue)?.is_some() {
        return refuse(format!(
            "{issue} is under way in a directory of its own; finish it there, or add it before it starts"
        ));
    }
    let ws = store.workspace.clone();
    change(&ws, id, |t| {
        if t.closed {
            return refuse(format!("{id} is closed"));
        }
        match t.member_mut(issue) {
            Some(m) => m.alone = alone,
            None => t.members.push(Member {
                issue: issue.into(),
                alone,
                awaiting: None,
                returned: Vec::new(),
            }),
        }
        Ok(t.clone())
    })
}

pub fn remove(store: &mut LocalWorkspace, id: &str, issue: &str) -> Result<Topic, WorkspaceError> {
    if store.active_run_id(issue)?.is_some() {
        return refuse(format!("{issue} is under way in the topic's directory"));
    }
    let ws = store.workspace.clone();
    change(&ws, id, |t| {
        let before = t.members.len();
        t.members.retain(|m| m.issue != issue);
        if t.members.len() == before {
            return Err(WorkspaceError::NotFound(format!("{issue} in topic {id}")));
        }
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
    let topic = get(&store.workspace, id)?;
    let mut open = Vec::new();
    for m in &topic.members {
        if store.get_issue(&m.issue)?.status != "done" {
            open.push(m.issue.clone());
        }
    }
    if !open.is_empty() {
        return refuse(format!("{id} has open issues: {}", open.join(", ")));
    }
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
    let ws = store.workspace.clone();
    change(&ws, id, |t| {
        t.closed = true;
        Ok(t.clone())
    })
}

// ---- dependencies ----

fn dependency_path(ws: &Workspace, key: &str) -> Result<PathBuf, WorkspaceError> {
    if !crate::packs::is_plain_name(key) {
        return Err(WorkspaceError::NotFound(key.into()));
    }
    Ok(ws.state.join(DEPENDENCIES_REL).join(format!("{key}.json")))
}

/// Issues `key` has to wait for.
pub fn dependencies(ws: &Workspace, key: &str) -> Result<Vec<String>, WorkspaceError> {
    Ok(read(&dependency_path(ws, key)?)?.unwrap_or_default())
}

/// The way from `from` to `to` along dependencies, if there is one.
fn path_between(
    ws: &Workspace,
    from: &str,
    to: &str,
) -> Result<Option<Vec<String>>, WorkspaceError> {
    let mut seen = BTreeSet::new();
    let mut open = vec![vec![from.to_string()]];
    while let Some(path) = open.pop() {
        let last = path.last().cloned().unwrap_or_default();
        if last == to {
            return Ok(Some(path));
        }
        if seen.insert(last.clone()) {
            for next in dependencies(ws, &last)? {
                open.push([path.clone(), vec![next]].concat());
            }
        }
    }
    Ok(None)
}

pub fn depend(
    store: &mut LocalWorkspace,
    key: &str,
    on: &[String],
) -> Result<Vec<String>, WorkspaceError> {
    for k in std::iter::once(key).chain(on.iter().map(String::as_str)) {
        store.get_issue(k)?;
    }
    let ws = store.workspace.clone();
    locked(&ws, || {
        let mut all = dependencies(&ws, key)?;
        for k in on {
            if let Some(path) = path_between(&ws, k, key)? {
                return refuse(format!(
                    "{key} cannot wait for {k}: that would be a circle ({} → {k})",
                    [vec![key.to_string()], path].concat()[1..].join(" → ")
                ));
            }
            if !all.contains(k) {
                all.push(k.clone());
            }
        }
        write(&dependency_path(&ws, key)?, &all)?;
        Ok(all)
    })
}

pub fn undepend(
    store: &mut LocalWorkspace,
    key: &str,
    on: &[String],
) -> Result<Vec<String>, WorkspaceError> {
    store.get_issue(key)?;
    let ws = store.workspace.clone();
    locked(&ws, || {
        let mut all = dependencies(&ws, key)?;
        all.retain(|k| !on.contains(k));
        write(&dependency_path(&ws, key)?, &all)?;
        Ok(all)
    })
}

/// Dependencies that are not met: neither closed nor, in the same topic, done
/// up to joint acceptance.
pub fn unmet(store: &LocalWorkspace, key: &str) -> Result<Vec<Unmet>, WorkspaceError> {
    let ws = &store.workspace;
    let topic = of_issue(ws, key)?;
    let mut out = Vec::new();
    for issue in dependencies(ws, key)? {
        let why = match store.get_issue(&issue) {
            Ok(i) if i.status == "done" => continue,
            Ok(i) => format!("{} ({})", i.title, i.status.replace('_', " ")),
            Err(_) => "it does not exist".into(),
        };
        let member = topic.as_ref().and_then(|t| t.member(&issue));
        if let Some(m) = member {
            if arrived(store, m)? {
                continue;
            }
        }
        out.push(Unmet { issue, why });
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
        local_name(&home)
    };
    here().unwrap_or_else(|| place.machine_name.clone())
}

fn local_name(home: &Path) -> Option<String> {
    let key = storage::machines::Host::current(home).ok()?.key;
    let all = Registry::open_existing(home).ok()??.machines().ok()?;
    all.into_iter().find(|m| m.host_key == key).map(|m| m.name)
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

/// Start an issue where it belongs: a topic's members share its worktree,
/// others start where the store is. `worktree` asks for one of its own (an
/// empty path: the usual place), which for a member branches off the topic.
pub fn start(
    store: &mut LocalWorkspace,
    key: &str,
    pipeline: &str,
    worktree: Option<&str>,
) -> Result<(RunStartRow, Option<WorktreeSpec>), WorkspaceError> {
    let topic = of_issue(&store.workspace, key)?;
    let path = |p: &str| (!p.is_empty()).then(|| p.to_string());
    let Some(topic) = topic else {
        return match worktree {
            Some(p) => store
                .start_run_in_worktree(key, "", pipeline, path(p).as_deref())
                .map(|(run, spec)| (run, Some(spec))),
            None => store.start_run(key, "", pipeline, None).map(|r| (r, None)),
        };
    };
    store.can_start(key)?;
    let mut there = open_place(store, &topic)?;
    match worktree {
        Some(p) => there
            .start_run_in_worktree(key, "", pipeline, path(p).as_deref())
            .map(|(run, spec)| (run, Some(spec))),
        None => {
            let spec = WorktreeSpec {
                path: there.workspace.root.clone(),
                branch: topic.branch.clone(),
            };
            let run = there.start_run(key, "", pipeline, Some(&spec))?;
            Ok((run, Some(spec)))
        }
    }
}

/// The topic's directory, made when the first member starts.
fn open_place(store: &mut LocalWorkspace, topic: &Topic) -> Result<LocalWorkspace, WorkspaceError> {
    let machine = storage::machines::check_origin(&crate::global_config::global_home()?)?;
    if let Some(place) = &topic.place {
        if place.machine != machine {
            return refuse(format!(
                "{} is worked on in {} on {}; continue there, or start with --worktree on a branch of your own",
                topic.id,
                place.path,
                machine_name(place)
            ));
        }
        if Path::new(&place.path).is_dir() {
            return LocalWorkspace::open_at(PathBuf::from(&place.path));
        }
    }
    let spec = store.add_worktree(&topic.id, &topic.branch, None)?;
    let base = crate::gate::head_commit(&spec.path).0.unwrap_or_default();
    record_worktree(&store.workspace, &spec, &base, Some(&topic.id))?;
    let ws = store.workspace.clone();
    change(&ws, &topic.id, |t| {
        if t.base_sha.is_empty() {
            t.base_sha.clone_from(&base);
        }
        t.place = Some(Place {
            machine,
            machine_name: crate::global_config::global_home()
                .ok()
                .and_then(|home| local_name(&home))
                .unwrap_or_else(storage::remote::config::host_label),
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
    store: &LocalWorkspace,
    topic: &str,
    issue: &str,
    run_id: &str,
    stage: &str,
) -> Result<(), WorkspaceError> {
    let commit = crate::gate::head_commit(&store.workspace.root).0;
    change(&store.workspace, topic, |t| {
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
        let why = match store.active_run_id(&m.issue)? {
            None => "not started".to_string(),
            Some(_) if !m.returned.is_empty() => "sent back".into(),
            Some(run) => format!("under way in `{}`", store.current_stage(&run)?),
        };
        out.push(Unmet {
            issue: m.issue.clone(),
            why,
        });
    }
    Ok(out)
}

/// The passed joint results of a topic for exactly this commit and
/// configuration, one per check.
pub(crate) fn results(
    ctx: &GateContext,
    topic: &str,
    checks: &[String],
) -> Option<Vec<CheckRecord>> {
    let ws = Workspace {
        root: ctx.root.to_path_buf(),
        state: ctx.state_dir.to_path_buf(),
    };
    let (Some(head), false) = crate::gate::head_commit(ctx.root) else {
        return None;
    };
    let evidence = load_evidence(&ws, topic);
    checks
        .iter()
        .map(|name| {
            let binding = ctx.checks.get(name)?;
            let fingerprint = crate::check_reuse::fingerprint(ctx, name, binding);
            let last = evidence.checks.iter().rev().find(|c| {
                c.check == *name
                    && c.fingerprint.as_deref() == Some(&*fingerprint)
                    && c.commit.as_deref() == Some(&*head)
            })?;
            (last.status == "passed" && !last.dirty).then(|| last.clone())
        })
        .collect()
}

/// Verify the topic once, on the commit its directory is at, and complete
/// every member that waits, or none.
pub fn verify(
    store: &mut LocalWorkspace,
    id: &str,
    wait: bool,
) -> Result<Verification, WorkspaceError> {
    let topic = get(&store.workspace, id)?;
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
    let ws = there.workspace.clone();
    if !out.passed {
        change(&ws, id, |t| {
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
            change(&ws, id, |t| {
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
