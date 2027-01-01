//! `popsicle metrics`: where the time goes and what comes of it (PDR-027).
//!
//! It reads what runs recorded anyway. A figure that the records cannot give
//! is absent, and what they cannot tell apart is said next to it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use serde::Serialize;
use serde_json::{json, Value};
use storage::machines::Registry;
use storage::queue::Outcome;
use storage::time::{parse_rfc3339, unix_now};
use storage::{WorkspaceError, WorkspaceStore};

use crate::check_reuse::RED_CHECK;
use crate::gate::CheckRecord;
use crate::reason::Reason;
use crate::workspace::{load_evidence, LocalWorkspace};

/// Fewer completed runs than this on either side say nothing.
pub const ENOUGH_RUNS: usize = 5;
const JOBS: usize = 10_000;
const DAY_SECS: i64 = 86_400;

/// A share, always with what it is a share of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Rate {
    pub numerator: u32,
    pub denominator: u32,
}

impl Rate {
    /// `None` when there is nothing it could be a share of.
    pub fn value(&self) -> Option<f64> {
        (self.denominator > 0).then(|| f64::from(self.numerator) / f64::from(self.denominator))
    }

    fn json(&self) -> Value {
        json!({ "of": self.denominator, "count": self.numerator, "share": self.value() })
    }
}

/// One run with the checks recorded for it.
#[derive(Debug, Clone, Default)]
pub struct RunFacts {
    pub run_id: String,
    pub issue: String,
    pub issue_type: String,
    pub product: String,
    pub pipeline: String,
    pub tasks: Vec<String>,
    /// Pack and version; `None`: from before runs were locked to one, or a
    /// pack that can change under its version.
    pub pack: Pack,
    pub created_at: i64,
    /// When its last stage completed.
    pub completed_at: Option<i64>,
    pub checks: Vec<CheckRecord>,
}

/// The check ran and said something.
fn is_execution(c: &CheckRecord) -> bool {
    c.reused_from.is_empty() && matches!(c.status.as_str(), "passed" | "failed")
}

/// Time a machine worked on it: of a workflow, all of the run.
fn run_secs(c: &CheckRecord) -> i64 {
    match &c.external {
        Some(origin) => origin.run_secs,
        None => c.finished_at.saturating_sub(c.started_at) as i64,
    }
}

fn queued_secs(c: &CheckRecord) -> Option<i64> {
    let job = c.job.as_ref().map(|j| j.queued_secs);
    job.or(c.external.as_ref().map(|o| o.queued_secs))
}

/// The execution a record is about, when it can be recorded more than once.
fn origin(c: &CheckRecord) -> Option<String> {
    let job = c
        .job
        .as_ref()
        .map(|j| format!("job {} {}", j.id, j.attempt));
    let run = c.external.as_ref();
    job.or(run.map(|o| format!("run {} {} {}", o.run_id, o.attempt, c.check)))
}

/// Executions in the order they were recorded, each once.
fn executions(run: &RunFacts) -> Vec<&CheckRecord> {
    let mut seen = BTreeSet::new();
    let all = run.checks.iter().filter(|c| is_execution(c));
    all.filter(|c| origin(c).is_none_or(|o| seen.insert(o)))
        .collect()
}

/// The same without the red checks, which are there to fail.
fn judged(run: &RunFacts) -> Vec<&CheckRecord> {
    let mut all = executions(run);
    all.retain(|c| c.check != RED_CHECK);
    all
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub executions: u32,
    pub reused: u32,
    /// Of `reused`: results of a topic's joint acceptance.
    pub joint: u32,
    pub not_run: u32,
    pub red: u32,
    pub run_secs: i64,
    /// What the reused results took when they were executed.
    pub saved_secs: i64,
    pub queued_secs: i64,
    /// Executions whose time in a queue is known.
    pub queued_known: u32,
}

/// `cli-ux/metrics#TallyChecks`.
pub fn tally(runs: &[RunFacts]) -> Tally {
    let mut t = Tally::default();
    for run in runs {
        for c in executions(run) {
            t.run_secs += run_secs(c);
            if let Some(secs) = queued_secs(c) {
                t.queued_secs += secs;
                t.queued_known += 1;
            }
            if c.check == RED_CHECK {
                t.red += 1;
            } else {
                t.executions += 1;
            }
        }
        for c in &run.checks {
            if !c.reused_from.is_empty() {
                t.reused += 1;
                if c.reused_from.iter().any(|r| r.run_id.starts_with("t-")) {
                    t.joint += 1;
                } else {
                    let secs = |r: &crate::check_reuse::ReusedResult| {
                        r.finished_at.saturating_sub(r.started_at) as i64
                    };
                    t.saved_secs += c.reused_from.iter().map(secs).sum::<i64>();
                }
            } else if !is_execution(c) {
                t.not_run += 1;
            }
        }
    }
    t
}

/// Executions of one check in one stage, in order.
fn series(run: &RunFacts) -> BTreeMap<(&str, &str), Vec<&CheckRecord>> {
    let mut out: BTreeMap<(&str, &str), Vec<&CheckRecord>> = BTreeMap::new();
    for c in judged(run) {
        out.entry((&c.stage, &c.check)).or_default().push(c);
    }
    out
}

/// Of the checks each stage executed, those that passed the first time.
///
/// `cli-ux/metrics#RateFirstPass`.
pub fn first_pass(runs: &[RunFacts]) -> Rate {
    let mut rate = Rate::default();
    for run in runs {
        for list in series(run).values() {
            rate.denominator += 1;
            rate.numerator += u32::from(list[0].status == "passed");
        }
    }
    rate
}

/// Failures that were followed by a pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Retries {
    /// It took another commit.
    pub rework: u32,
    /// The same commit passed without a change.
    pub unstable: u32,
    /// With uncommitted changes nobody can tell.
    pub unclear: u32,
}

/// `cli-ux/metrics#ClassifyRetry`.
pub fn retries(runs: &[RunFacts]) -> Retries {
    let mut out = Retries::default();
    for run in runs {
        for list in series(run).values() {
            for pair in list.windows(2) {
                let (failed, passed) = (pair[0], pair[1]);
                if failed.status != "failed" || passed.status != "passed" {
                    continue;
                }
                let known = failed.commit.is_some() && passed.commit.is_some();
                if failed.dirty || passed.dirty || !known {
                    out.unclear += 1;
                } else if failed.commit == passed.commit {
                    out.unstable += 1;
                } else {
                    out.rework += 1;
                }
            }
        }
    }
    out
}

/// Executions of what had passed already.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Repeats {
    pub count: u32,
    pub secs: i64,
    /// Of `count`: compared without the configuration, which old records lack.
    pub approximate: u32,
}

/// Repeats by check, among the executions of `runs`; `all` is where an
/// earlier pass may be found.
pub fn repeats(all: &[RunFacts], wanted: impl Fn(&RunFacts) -> bool) -> BTreeMap<String, Repeats> {
    let mut list: Vec<(&RunFacts, &CheckRecord)> = all
        .iter()
        .flat_map(|run| judged(run).into_iter().map(move |c| (run, c)))
        .filter(|(_, c)| !c.dirty && c.commit.is_some())
        .collect();
    list.sort_by_key(|(_, c)| c.finished_at);
    let mut known: BTreeMap<(&str, &str, &str), Vec<&CheckRecord>> = BTreeMap::new();
    let mut out: BTreeMap<String, Repeats> = BTreeMap::new();
    for (run, c) in list {
        let commit = c.commit.as_deref().unwrap_or_default();
        let before = known.entry((commit, &c.check, &run.product)).or_default();
        let same = before.iter().rev().find(|b| {
            let both = b.fingerprint.as_ref().zip(c.fingerprint.as_ref());
            both.is_none_or(|(a, b)| a == b)
        });
        if let Some(earlier) = same.filter(|b| b.status == "passed" && wanted(run)) {
            let r = out.entry(c.check.clone()).or_default();
            r.count += 1;
            r.secs += run_secs(c);
            r.approximate += u32::from(earlier.fingerprint.is_none() || c.fingerprint.is_none());
        }
        before.push(c);
    }
    out
}

/// A later bug about tasks that had been delivered: perhaps it was missed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Escape {
    pub bug: String,
    pub delivered_by: String,
    pub delivered_run: String,
    pub tasks: Vec<String>,
}

/// One for each bug and each delivery it may come from.
pub fn escapes(runs: &[RunFacts]) -> Vec<Escape> {
    let mut out: Vec<Escape> = Vec::new();
    let mut seen = BTreeSet::new();
    for bug in runs.iter().filter(|r| r.issue_type == "bug") {
        for task in &bug.tasks {
            let delivered = runs.iter().filter(|r| {
                r.issue != bug.issue
                    && r.issue_type != "bug"
                    && r.tasks.contains(task)
                    && r.completed_at.is_some_and(|at| at <= bug.created_at)
            });
            // The last delivery before the bug is the one to look at.
            let Some(last) = delivered.max_by_key(|r| r.completed_at) else {
                continue;
            };
            if !seen.insert((task, &bug.issue)) {
                continue;
            }
            let known = out
                .iter_mut()
                .find(|e| e.bug == bug.issue && e.delivered_run == last.run_id);
            match known {
                Some(e) => e.tasks.push(task.clone()),
                None => out.push(Escape {
                    bug: bug.issue.clone(),
                    delivered_by: last.issue.clone(),
                    delivered_run: last.run_id.clone(),
                    tasks: vec![task.clone()],
                }),
            }
        }
    }
    out
}

fn bugs<'a>(escapes: impl IntoIterator<Item = &'a Escape>) -> usize {
    let bugs: BTreeSet<&str> = escapes.into_iter().map(|e| e.bug.as_str()).collect();
    bugs.len()
}

/// The smallest value that `share` of them do not exceed.
fn percentile(values: &[i64], share: f64) -> Option<i64> {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    let rank = (share * sorted.len() as f64).ceil() as usize;
    sorted.get(rank.max(1) - 1).copied()
}

/// Time of machines by issue. Joint time is shared equally by the members.
pub fn machine_time(runs: &[RunFacts], joint: &[(Vec<String>, i64)]) -> BTreeMap<String, i64> {
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for run in runs {
        let secs: i64 = executions(run).into_iter().map(run_secs).sum();
        if secs > 0 {
            *out.entry(run.issue.clone()).or_default() += secs;
        }
    }
    for (members, secs) in joint {
        for m in members {
            *out.entry(m.clone()).or_default() += secs / members.len() as i64;
        }
    }
    out
}

// ---- packs ----

/// What the steps of a run came from.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum Pack {
    /// One content, which its digest names; the version is what it calls itself.
    Fixed {
        name: String,
        version: String,
        digest: String,
    },
    /// The repository's own, which changes from commit to commit.
    Live { name: String },
    /// The run began before runs were locked to a pack.
    #[default]
    Unrecorded,
}

impl Pack {
    fn of(lock: crate::packs::Lock) -> Self {
        let (name, version) = (lock.name, lock.version);
        match lock.digest {
            Some(digest) => Self::Fixed {
                name,
                version,
                digest,
            },
            None => Self::Live { name },
        }
    }

    /// `name@version` of a fixed content. Two contents may share it; which
    /// one it is, its digest says.
    fn version(&self) -> Option<String> {
        match self {
            Self::Fixed { name, version, .. } => Some(format!("{name}@{version}")),
            _ => None,
        }
    }

    fn digest(&self) -> Option<&str> {
        match self {
            Self::Fixed { digest, .. } => Some(digest),
            _ => None,
        }
    }
}

/// What completed runs look like. Quality first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Look {
    pub runs: usize,
    pub first_pass: Rate,
    pub rework_per_run: f64,
    pub machine_secs: Option<i64>,
    /// From the start of the run to its last stage.
    pub elapsed_secs: Option<i64>,
}

fn look(runs: &[&RunFacts]) -> Look {
    let own: Vec<RunFacts> = runs.iter().map(|r| (*r).clone()).collect();
    let secs: Vec<i64> = own
        .iter()
        .map(|r| executions(r).into_iter().map(run_secs).sum())
        .collect();
    let elapsed: Vec<i64> = own
        .iter()
        .filter_map(|r| Some(r.completed_at? - r.created_at))
        .collect();
    Look {
        runs: own.len(),
        first_pass: first_pass(&own),
        rework_per_run: f64::from(retries(&own).rework) / own.len().max(1) as f64,
        machine_secs: percentile(&secs, 0.5),
        elapsed_secs: percentile(&elapsed, 0.5),
    }
}

/// The later runs' figures less the earlier ones'.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Difference {
    pub first_pass: Option<f64>,
    pub rework_per_run: f64,
    pub machine_secs: Option<i64>,
    pub elapsed_secs: Option<i64>,
}

/// The difference between two sets of runs, or why there is none to tell.
///
/// `cli-ux/metrics#ComparePacks`.
pub fn compare(before: &[RunFacts], after: &[RunFacts]) -> Result<Difference, Reason> {
    let done = |runs: &[RunFacts]| -> Vec<RunFacts> {
        let done = runs.iter().filter(|r| r.completed_at.is_some());
        done.cloned().collect()
    };
    let (before, after) = (done(before), done(after));
    if before.len() < ENOUGH_RUNS || after.len() < ENOUGH_RUNS {
        let (a, b) = (before.len(), after.len());
        return Err(Reason::new(
            "too_few_runs",
            json!({ "older": a, "newer": b, "needs": ENOUGH_RUNS }),
            format!("too few runs: {a} and {b}, it takes {ENOUGH_RUNS} of each"),
        ));
    }
    let kinds: BTreeSet<(&str, &str)> = before
        .iter()
        .chain(&after)
        .map(|r| (r.pipeline.as_str(), r.issue_type.as_str()))
        .collect();
    if kinds.len() > 1 {
        let text = "the runs are of different kinds of work";
        return Err(Reason::new("other_work", json!({}), text));
    }
    let one_content = |runs: &[RunFacts]| {
        let packs: BTreeSet<_> = runs.iter().map(|r| &r.pack).collect();
        packs.len() == 1 && packs.iter().all(|p| matches!(p, Pack::Fixed { .. }))
    };
    if !one_content(&before) || !one_content(&after) {
        let text = "each side has to be one content of a pack: the repository's own changes with its commits, and for older runs it was not recorded";
        return Err(Reason::new("not_one_content", json!({}), text));
    }
    let (a, b) = (
        look(&before.iter().collect::<Vec<_>>()),
        look(&after.iter().collect::<Vec<_>>()),
    );
    let less = |x: Option<i64>, y: Option<i64>| Some(y? - x?);
    let share = a.first_pass.value().zip(b.first_pass.value());
    Ok(Difference {
        first_pass: share.map(|(a, b)| b - a),
        rework_per_run: b.rework_per_run - a.rework_per_run,
        machine_secs: less(a.machine_secs, b.machine_secs),
        elapsed_secs: less(a.elapsed_secs, b.elapsed_secs),
    })
}

/// `cli-ux/metrics#GroupRunsByPack`.
fn same(a: &Pack, b: &Pack) -> bool {
    match (a, b) {
        // Of whatever pack it is: what it was at the time is not known.
        (Pack::Live { .. }, Pack::Live { .. }) => true,
        _ => a == b,
    }
}

/// Runs of each kind of work by what their pack contained, in the order the
/// contents came; only fixed ones are compared, each with the next.
pub fn packs(runs: &[RunFacts]) -> Vec<Value> {
    let escaped = escapes(runs);
    let mut kinds: BTreeMap<(&str, &str), Vec<&RunFacts>> = BTreeMap::new();
    for run in runs.iter().filter(|r| r.completed_at.is_some()) {
        let kind = (run.pipeline.as_str(), run.issue_type.as_str());
        kinds.entry(kind).or_default().push(run);
    }
    let mut out = Vec::new();
    for ((pipeline, issue_type), mut runs) in kinds {
        runs.sort_by_key(|r| r.created_at);
        let mut versions: Vec<(&Pack, Vec<RunFacts>)> = Vec::new();
        for run in runs {
            let pack = &run.pack;
            match versions.iter_mut().find(|(p, _)| same(p, pack)) {
                Some((_, list)) => list.push(run.clone()),
                None => versions.push((pack, vec![run.clone()])),
            }
        }
        let known: Vec<_> = versions
            .iter()
            .filter(|(p, _)| matches!(p, Pack::Fixed { .. }))
            .collect();
        let changes: Vec<Value> = known
            .windows(2)
            .map(|pair| {
                let (from, to) = (pair[0], pair[1]);
                let mut change = json!({
                    "from": from.0.version(),
                    "to": to.0.version(),
                    "from_digest": from.0.digest(),
                    "to_digest": to.0.digest(),
                });
                match compare(&from.1, &to.1) {
                    Ok(d) => change["difference"] = json!(d),
                    Err(why) => {
                        change["why_not"] = json!(why.text);
                        change["reason"] = json!(why);
                    }
                }
                change
            })
            .collect();
        let versions: Vec<Value> = versions
            .iter()
            .map(|(pack, list)| {
                let l = look(&list.iter().collect::<Vec<_>>());
                let missed = escaped
                    .iter()
                    .filter(|e| list.iter().any(|r| r.run_id == e.delivered_run));
                json!({
                    "pack": pack.version(),
                    "content": pack,
                    "runs": l.runs,
                    "first_pass": l.first_pass.json(),
                    "rework_per_run": l.rework_per_run,
                    "perhaps_missed": bugs(missed),
                    "machine_secs": l.machine_secs,
                    "elapsed_secs": l.elapsed_secs,
                })
            })
            .collect();
        out.push(json!({
            "pipeline": pipeline,
            "issue_type": issue_type,
            "versions": versions,
            "changes": changes,
        }));
    }
    out
}

// ---- what the workspace has ----

/// An issue whose work is on the default branch while it is still open.
fn merged_but_open(store: &LocalWorkspace) -> Result<Value, WorkspaceError> {
    let root = &store.workspace.root;
    let git = |args: &[&str]| -> Option<String> {
        let out = Command::new("git").args(args).current_dir(root).output();
        let out = out.ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let names = ["origin/HEAD", "origin/main", "origin/master"];
    let Some(main) = names
        .iter()
        .find(|n| git(&["rev-parse", "--verify", "-q", n]).is_some())
    else {
        return Ok(json!({ "why_not": "no default branch of a remote is known here" }));
    };
    let mut open = Vec::new();
    for issue in store.list_issues()? {
        if issue.status == "done" {
            continue;
        }
        let Some(run_id) = store.run_ids_for_issue(&issue.key).pop() else {
            continue;
        };
        let (Some(run), Some(head)) = (store.run_row(&run_id)?, store.run_head(&run_id)?) else {
            continue;
        };
        // Only what the run itself committed.
        let own = head != run.base_sha
            && git(&["merge-base", "--is-ancestor", &head, &run.base_sha]).is_none();
        if own && git(&["merge-base", "--is-ancestor", &head, main]).is_some() {
            open.push(json!({
                "issue": issue.key,
                "title": issue.title,
                "run_id": run_id,
                "stage": store.current_stage(&run_id).ok(),
            }));
        }
    }
    Ok(json!({
        "issues": open,
        "branch": main,
        // What was fetched last; popsicle does not fetch.
        "as_of": git(&["log", "-1", "--format=%cI", main]),
    }))
}

/// How the attempts of this machine's queue ended.
fn attempts(workspace: &Path, since: i64) -> Result<Value, WorkspaceError> {
    let home = crate::global_config::global_home()?;
    let Some(registry) = Registry::open_existing(&home)? else {
        return Ok(Value::Null);
    };
    let id = storage::remote::config::workspace_id_of(workspace);
    let jobs = registry.finished_jobs(JOBS)?;
    let ended: Vec<Outcome> = jobs
        .iter()
        .filter(|j| j.work.workspace_id == id)
        .flat_map(|j| &j.attempts)
        .filter(|a| a.started_at >= since)
        .filter_map(|a| a.outcome)
        .collect();
    if ended.is_empty() {
        return Ok(Value::Null);
    }
    let of = |o: Outcome| ended.iter().filter(|e| **e == o).count();
    Ok(json!({
        "attempts": ended.len(),
        "interrupted": of(Outcome::Interrupted),
        "environment": of(Outcome::Environment),
        "timed_out": of(Outcome::TimedOut),
        "canceled": of(Outcome::Canceled),
    }))
}

fn gather(store: &LocalWorkspace) -> Result<Vec<RunFacts>, WorkspaceError> {
    let ws = &store.workspace;
    let mut out = Vec::new();
    let mut started = Vec::new();
    for issue in store.list_issues()? {
        let runs = store.run_ids_for_issue(&issue.key);
        if !runs.is_empty() {
            started.push((issue, runs));
        }
    }
    let mut tasks = store.tasks_by_issue()?;
    for (issue, runs) in started {
        let tasks = tasks.remove(&issue.key).unwrap_or_default();
        for run_id in runs {
            let Some(run) = store.run_row(&run_id)? else {
                continue;
            };
            let lock = crate::packs::run_lock(ws, &run_id)?;
            out.push(RunFacts {
                issue: issue.key.clone(),
                issue_type: issue.issue_type.clone(),
                product: issue.product_id.clone(),
                pipeline: run.pipeline_name,
                tasks: tasks.clone(),
                pack: lock.map_or(Pack::Unrecorded, |l| Pack::of(l.pack)),
                created_at: parse_rfc3339(&run.created_at).unwrap_or(0),
                completed_at: store.run_completed_at(&run_id)?,
                checks: load_evidence(ws, &run_id).checks,
                run_id,
            });
        }
    }
    Ok(out)
}

/// Everything `popsicle metrics` shows.
pub fn report(
    store: &LocalWorkspace,
    days: Option<u32>,
    product: Option<&str>,
) -> Result<Value, WorkspaceError> {
    let since = days.map_or(0, |d| unix_now() - i64::from(d) * DAY_SECS);
    let all = gather(store)?;
    let wanted = |r: &RunFacts| r.created_at >= since && product.is_none_or(|p| p == r.product);
    let runs: Vec<RunFacts> = all.iter().filter(|r| wanted(r)).cloned().collect();
    let issues: BTreeSet<&str> = runs.iter().map(|r| r.issue.as_str()).collect();
    let mut joint = Vec::new();
    let mut joint_runs = Vec::new();
    for topic in crate::topics::list(store)? {
        let members: Vec<String> = topic.members.iter().map(|m| m.issue.clone()).collect();
        if !members.iter().any(|m| issues.contains(m.as_str())) {
            continue;
        }
        let run = RunFacts {
            checks: load_evidence(&store.workspace, &topic.id).checks,
            run_id: topic.id,
            ..Default::default()
        };
        let secs = executions(&run).into_iter().map(run_secs).sum();
        joint.push((members, secs));
        joint_runs.push(run);
    }
    let counted: Vec<RunFacts> = runs.iter().cloned().chain(joint_runs).collect();
    let repeated = repeats(&all, wanted);
    let sum = |f: fn(&Repeats) -> i64| repeated.values().map(f).sum::<i64>();

    let names: BTreeSet<&str> = counted
        .iter()
        .flat_map(judged)
        .map(|c| c.check.as_str())
        .collect();
    let by_check: Vec<Value> = names
        .into_iter()
        .map(|name| {
            let only: Vec<RunFacts> = counted
                .iter()
                .map(|r| {
                    let mut r = r.clone();
                    r.checks.retain(|c| c.check == name);
                    r
                })
                .collect();
            let t = tally(&only);
            let failed = only.iter().flat_map(judged);
            json!({
                "check": name,
                "executions": t.executions,
                "failed": failed.filter(|c| c.status == "failed").count(),
                "reused": t.reused,
                "run_secs": t.run_secs,
                "first_pass": first_pass(&only).json(),
                "retries": retries(&only),
                "repeats": repeated.get(name).copied().unwrap_or_default(),
            })
        })
        .collect();

    let mut time = machine_time(&runs, &joint);
    time.retain(|issue, _| issues.contains(issue.as_str()));
    let secs: Vec<i64> = time.values().copied().collect();
    let mut most: Vec<(&String, &i64)> = time.iter().collect();
    most.sort_by_key(|(issue, secs)| (std::cmp::Reverse(**secs), (*issue).clone()));
    let most: Vec<Value> = most
        .into_iter()
        .take(10)
        .map(|(issue, secs)| {
            let title = store.get_issue(issue).map(|i| i.title).unwrap_or_default();
            json!({ "issue": issue, "title": title, "secs": secs })
        })
        .collect();
    let mut missed = escapes(&all);
    missed.retain(|e| issues.contains(e.bug.as_str()));
    Ok(json!({
        "days": days,
        "product": product,
        "runs": runs.len(),
        "issues": issues.len(),
        "checks": tally(&counted),
        "first_pass": first_pass(&counted).json(),
        "retries": retries(&counted),
        "repeats": {
            "count": sum(|r| i64::from(r.count)),
            "secs": sum(|r| r.secs),
            "approximate": sum(|r| i64::from(r.approximate)),
        },
        "queue_attempts": attempts(&store.workspace.state, since)?,
        "by_check": by_check,
        "machine_time": {
            "issues": secs.len(),
            "median_secs": percentile(&secs, 0.5),
            "p90_secs": percentile(&secs, 0.9),
            "most": most,
        },
        "merged_but_open": merged_but_open(store)?,
        "perhaps_missed": { "bugs": bugs(&missed), "list": missed },
    }))
}

/// Everything `popsicle metrics packs` shows.
pub fn pack_report(store: &LocalWorkspace) -> Result<Value, WorkspaceError> {
    Ok(json!({ "enough_runs": ENOUGH_RUNS, "kinds": packs(&gather(store)?) }))
}

// ---- text ----

fn duration(secs: i64) -> String {
    let (sign, s) = (if secs < 0 { "-" } else { "" }, secs.abs());
    match s {
        0..60 => format!("{sign}{s}s"),
        60..3600 => format!("{sign}{}m{:02}s", s / 60, s % 60),
        _ => format!("{sign}{}h{:02}m", s / 3600, s % 3600 / 60),
    }
}

/// `popsicle metrics` in a terminal.
pub fn text(response: &crate::CommandResponse) -> Option<String> {
    use std::fmt::Write as _;
    let field = |k: &str| -> Option<Value> {
        serde_json::from_str(response.fields.get(k)?)
            .ok()
            .filter(Value::is_object)
    };
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let s = |v: &Value| v.as_str().unwrap_or("-").to_string();
    let time = |v: &Value| v.as_i64().map_or("no data".into(), duration);
    let rate = |v: &Value| match v["share"].as_f64() {
        Some(share) => format!("{:.0}% ({} of {})", share * 100.0, v["count"], v["of"]),
        None => "no data".to_string(),
    };
    let mut out = String::new();
    if let Some(v) = field("pack_metrics") {
        let named = |version: &Value, digest: &Value| {
            let digest = s(digest);
            format!("{} ({})", s(version), digest.get(..12).unwrap_or(&digest))
        };
        for kind in list(&v["kinds"]) {
            let _ = writeln!(out, "{} · {}", s(&kind["pipeline"]), s(&kind["issue_type"]));
            for p in list(&kind["versions"]) {
                let content = &p["content"];
                let pack = match &*s(&content["source"]) {
                    "fixed" => named(&p["pack"], &content["digest"]),
                    "live" => format!("{} in this repository", s(&content["name"])),
                    _ => "not recorded".into(),
                };
                let _ = writeln!(
                    out,
                    "  {:<24} {} run(s)  first pass {}  rework {:.2} per run  perhaps missed {}  machine {}  elapsed {}",
                    pack,
                    p["runs"],
                    rate(&p["first_pass"]),
                    p["rework_per_run"].as_f64().unwrap_or(0.0),
                    p["perhaps_missed"],
                    time(&p["machine_secs"]),
                    time(&p["elapsed_secs"]),
                );
            }
            for c in list(&kind["changes"]) {
                let (from, to) = (
                    named(&c["from"], &c["from_digest"]),
                    named(&c["to"], &c["to_digest"]),
                );
                let _ = write!(out, "  {from} → {to}: ");
                if let Some(why) = c["why_not"].as_str() {
                    let _ = writeln!(out, "no comparison, {why}");
                    continue;
                }
                let d = &c["difference"];
                let points = d["first_pass"]
                    .as_f64()
                    .map(|p| format!("{:+.0} points", p * 100.0));
                let _ = writeln!(
                    out,
                    "first pass {}, rework {:+.2} per run, machine {}, elapsed {}",
                    points.unwrap_or_else(|| "no data".into()),
                    d["rework_per_run"].as_f64().unwrap_or(0.0),
                    time(&d["machine_secs"]),
                    time(&d["elapsed_secs"]),
                );
            }
        }
        out.push_str("medians; the runs did different work, so a difference need not come from the version\n");
        return Some(out);
    }
    let v = field("metrics")?;
    let c = &v["checks"];
    let _ = writeln!(
        out,
        "{} run(s) of {} issue(s){}",
        v["runs"],
        v["issues"],
        v["days"].as_u64().map_or(String::new(), |d| format!(
            ", started in the last {d} day(s)"
        ))
    );
    let _ = writeln!(
        out,
        "  executed      {} check(s) in {}, and {} red",
        c["executions"],
        time(&c["run_secs"]),
        c["red"]
    );
    let _ = writeln!(
        out,
        "  queued        {}",
        match c["queued_known"].as_u64() {
            Some(0) | None =>
                "no data; a check that waits inside its own command counts as executing".to_string(),
            Some(n) => format!(
                "{} over the {n} execution(s) where it is known",
                time(&c["queued_secs"])
            ),
        }
    );
    let _ = writeln!(
        out,
        "  reused        {} ({} from a joint acceptance), {} not executed again",
        c["reused"],
        c["joint"],
        time(&c["saved_secs"])
    );
    let _ = writeln!(out, "  first pass    {}", rate(&v["first_pass"]));
    let r = &v["retries"];
    let _ = writeln!(
        out,
        "  then passed   {} after another commit, {} on the same commit, {} with uncommitted changes",
        r["rework"], r["unstable"], r["unclear"]
    );
    let r = &v["repeats"];
    let _ = writeln!(
        out,
        "  repeated      {} execution(s) of what had passed, {}{}",
        r["count"],
        time(&r["secs"]),
        match r["approximate"].as_i64() {
            Some(n) if n > 0 => format!("; {n} compared without the configuration"),
            _ => String::new(),
        }
    );
    let q = &v["queue_attempts"];
    if q.is_object() {
        let _ = writeln!(
            out,
            "  in the queue  {} attempt(s): {} interrupted, {} environment, {} timed out, {} canceled",
            q["attempts"], q["interrupted"], q["environment"], q["timed_out"], q["canceled"]
        );
    } else {
        out.push_str("  in the queue  no data; other failures are not told apart\n");
    }
    out.push_str("by check:\n");
    for c in list(&v["by_check"]) {
        let _ = writeln!(
            out,
            "  {:<12} {:>4} executed  {:>3} failed  {:>3} repeated  {:>8}  first pass {}",
            s(&c["check"]),
            c["executions"].as_u64().unwrap_or(0),
            c["failed"].as_u64().unwrap_or(0),
            c["repeats"]["count"].as_u64().unwrap_or(0),
            time(&c["run_secs"]),
            rate(&c["first_pass"])
        );
    }
    let m = &v["machine_time"];
    let _ = writeln!(
        out,
        "machine time per issue: median {}, 9 of 10 within {} ({} issue(s))",
        time(&m["median_secs"]),
        time(&m["p90_secs"]),
        m["issues"]
    );
    for i in list(&m["most"]).iter().take(5) {
        let _ = writeln!(
            out,
            "  {:>8}  {} {}",
            time(&i["secs"]),
            s(&i["issue"]),
            s(&i["title"])
        );
    }
    let open = &v["merged_but_open"];
    if let Some(why) = open["why_not"].as_str() {
        let _ = writeln!(out, "merged but not closed: {why}");
    } else {
        let _ = writeln!(
            out,
            "merged but not closed: {} (by {} of {})",
            list(&open["issues"]).len(),
            s(&open["branch"]),
            s(&open["as_of"])
        );
        for i in list(&open["issues"]) {
            let _ = writeln!(out, "  {} {}", s(&i["issue"]), s(&i["title"]));
        }
    }
    let missed = &v["perhaps_missed"];
    let _ = writeln!(
        out,
        "perhaps missed: {} bug(s) about a task delivered before",
        missed["bugs"]
    );
    for e in list(&missed["list"]).iter().take(10) {
        let tasks: Vec<String> = list(&e["tasks"]).iter().map(s).collect();
        let _ = writeln!(
            out,
            "  {} after {} · {}",
            s(&e["bug"]),
            s(&e["delivered_by"]),
            tasks.join(", ")
        );
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(check: &str, status: &str, at: u64, commit: &str) -> CheckRecord {
        serde_json::from_value(json!({
            "stage": "s", "check": check, "status": status, "commit": commit,
            "started_at": at, "finished_at": at + 10, "detail": "",
        }))
        .unwrap()
    }

    fn run(id: &str, checks: Vec<CheckRecord>) -> RunFacts {
        RunFacts {
            run_id: id.into(),
            issue: format!("I-{id}"),
            completed_at: Some(1000),
            checks,
            ..Default::default()
        }
    }

    #[test]
    fn a_result_taken_twice_was_executed_once() {
        let mut c = record("a", "passed", 1, "x");
        c.job = serde_json::from_value(json!({
            "id": "J", "attempt": 1, "machine_id": "m", "queued_secs": 30,
        }))
        .unwrap();
        let t = tally(&[run("1", vec![c.clone(), c])]);
        assert_eq!((t.executions, t.run_secs), (1, 10));
        assert_eq!((t.queued_secs, t.queued_known), (30, 1));
    }

    #[test]
    fn a_red_check_is_there_to_fail() {
        let runs = [run("1", vec![record(RED_CHECK, "failed", 1, "x")])];
        assert_eq!(first_pass(&runs).value(), None);
        assert_eq!((tally(&runs).executions, tally(&runs).red), (0, 1));
    }

    #[test]
    fn only_what_had_passed_is_a_repeat() {
        let mut other = record("a", "passed", 40, "x");
        other.fingerprint = Some("2".into());
        let mut first = record("a", "passed", 1, "x");
        first.fingerprint = Some("1".into());
        let mut dirty = record("a", "passed", 60, "x");
        dirty.dirty = true;
        let runs = [
            run("1", vec![first, record("b", "failed", 5, "x")]),
            // The same check configured differently; after a failure; on
            // another commit; with changes: each had to run.
            run("2", vec![other, record("b", "passed", 45, "x")]),
            run("3", vec![record("a", "passed", 50, "y"), dirty]),
        ];
        assert!(repeats(&runs, |_| true).is_empty());
        let again = [
            runs[0].clone(),
            run("4", vec![record("a", "failed", 70, "x")]),
        ];
        let r = repeats(&again, |_| true)["a"];
        assert_eq!((r.count, r.secs, r.approximate), (1, 10, 1));
        assert!(repeats(&again, |r| r.run_id == "1").is_empty());
    }

    #[test]
    fn joint_time_is_shared() {
        let runs = [run("1", vec![record("a", "passed", 1, "x")])];
        let joint = [(vec!["I-1".to_string(), "I-2".to_string()], 100)];
        let t = machine_time(&runs, &joint);
        assert_eq!((t["I-1"], t["I-2"]), (60, 50));
        assert_eq!(percentile(&[], 0.5), None);
        assert_eq!(percentile(&[1, 2, 3, 4], 0.5), Some(2));
        assert_eq!(percentile(&[1, 2, 3, 4], 0.9), Some(4));
    }

    #[test]
    fn a_later_bug_about_the_same_task_was_perhaps_missed() {
        let of = |id: &str, kind: &str, created: i64, done: i64| RunFacts {
            issue_type: kind.into(),
            tasks: vec!["T-1".into()],
            created_at: created,
            completed_at: Some(done),
            ..run(id, vec![])
        };
        let all = [
            of("1", "product", 0, 10),
            of("2", "product", 20, 30),
            of("3", "bug", 40, 50),
            // Reported while it was being built: not missed.
            of("4", "bug", 5, 8),
        ];
        let found = escapes(&all);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((&*found[0].delivered_by, &*found[0].bug), ("I-2", "I-3"));
    }

    #[test]
    fn unfinished_runs_do_not_make_up_the_number() {
        let version = |v: &str, done: bool| {
            let mut r = run(v, vec![record("a", "passed", 1, "x")]);
            r.pack = Pack::Fixed {
                name: "p".into(),
                version: v.into(),
                digest: format!("{v:0>64}"),
            };
            r.completed_at = done.then_some(9);
            r
        };
        let five = |v: &str| vec![version(v, true); ENOUGH_RUNS];
        assert!(compare(&five("1"), &five("2")).is_ok());
        let mut four = five("2");
        four[0] = version("2", false);
        let why = compare(&five("1"), &four).unwrap_err();
        assert_eq!(why.code, "too_few_runs");
        let mut mixed = five("2");
        mixed[0] = version("3", true);
        assert!(compare(&five("1"), &mixed).is_err());
    }
}
