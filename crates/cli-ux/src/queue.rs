//! Background checks and the local queue (PDR-020).
//!
//! `stage complete` submits a check as a job ([`settle`]). One scheduler per
//! `$POPSICLE_HOME` ([`schedule`]) hands out the slots; every attempt runs in
//! a process of its own ([`run_attempt`]), in a checkout of its own, so
//! neither the terminal nor the scheduler has to stay. After a restart the
//! scheduler first finds out what became of the attempts under way.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{File, TryLockError};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use skill_runtime::GateSpec;
use storage::machines::{Host, Registry};
use storage::queue::{plan, Attempt, Job, JobState, Outcome, Wait, Work};
use storage::time::{rfc3339, unix_now};
use storage::WorkspaceError;

use crate::gate::{self, CheckRecord, GateContext, GateReport, JobRef};
use crate::process;
use crate::project_config::CheckBinding;
use crate::ssh_view::{self, Part, Ssh};
use crate::workspace::ws_err;
use crate::{CliError, CommandResponse};

pub const USAGE: &str = "popsicle queue list [--limit <n>] [--local|--cached] | show <job> | log <job> [--attempt <n>] [--bytes <n>] | wait <job> [--timeout <seconds>] | cancel <job> | retry <job>";

const SCHEDULER_LOCK: &str = "scheduler.lock";
/// How often the scheduler looks, and how often it re-reads the machine.
const TICK: Duration = Duration::from_millis(500);
const OBSERVE_EVERY: Duration = Duration::from_secs(30);
/// An attempt whose process never reported in is given up after this long.
const START_GRACE_SECS: i64 = 30;
/// `EX_TEMPFAIL`: a check says its surroundings failed, not the code.
const EXIT_ENVIRONMENT: i32 = 75;

/// How much of a log one answer carries.
const LOG_BYTES: u64 = 64 * 1024;
const MOST_LOG_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) fn log_bytes(asked: Option<u64>) -> u64 {
    asked.unwrap_or(LOG_BYTES).clamp(1, MOST_LOG_BYTES)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueAction {
    List {
        limit: usize,
        ssh: Ssh,
    },
    Show {
        job: String,
    },
    Log {
        job: String,
        attempt: Option<u32>,
        bytes: u64,
    },
    Wait {
        job: String,
        timeout_secs: Option<u64>,
    },
    Cancel {
        job: String,
    },
    Retry {
        job: String,
    },
    /// Internal: be the scheduler until there is nothing to do.
    Work,
    /// Internal: carry out one attempt.
    RunAttempt {
        attempt: String,
    },
}

pub fn parse(args: &[String]) -> Result<QueueAction, CliError> {
    let invalid = |object: &str, message: String| {
        CliError::actionable("invalid-args", object, USAGE, message)
    };
    let word = |i: usize| args.get(i).map(String::as_str);
    let job = || {
        word(2)
            .filter(|a| !a.starts_with("--"))
            .map(str::to_string)
            .ok_or_else(|| invalid("job", "a job id is needed".into()))
    };
    let number = |flag: &str| -> Result<Option<u64>, CliError> {
        let Some(at) = args.iter().position(|a| a == flag) else {
            return Ok(None);
        };
        word(at + 1)
            .and_then(|v| v.parse().ok())
            .map(Some)
            .ok_or_else(|| invalid(flag, format!("{flag} needs a number")))
    };
    Ok(match word(1) {
        Some("list") => QueueAction::List {
            limit: number("--limit")?.unwrap_or(10) as usize,
            ssh: Ssh::of_flags(args).map_err(|e| invalid("list", e))?,
        },
        Some("show") => QueueAction::Show { job: job()? },
        Some("log") => QueueAction::Log {
            job: job()?,
            attempt: number("--attempt")?.map(|n| n as u32),
            bytes: log_bytes(number("--bytes")?),
        },
        Some("wait") => QueueAction::Wait {
            job: job()?,
            timeout_secs: number("--timeout")?,
        },
        Some("cancel") => QueueAction::Cancel { job: job()? },
        Some("retry") => QueueAction::Retry { job: job()? },
        Some("work") => QueueAction::Work,
        Some("run-attempt") => QueueAction::RunAttempt { attempt: job()? },
        _ => return Err(invalid("queue", "unknown queue subcommand".into())),
    })
}

fn home() -> Result<PathBuf, WorkspaceError> {
    crate::global_config::global_home()
}

fn io(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

/// The registry, which background checks cannot do without.
fn registry(home: &Path) -> Result<Registry, WorkspaceError> {
    Registry::open_existing(home)?.ok_or_else(|| {
        WorkspaceError::InvalidState(
            "queue:no machine is registered; run `popsicle machine register` and `popsicle machine link`"
                .into(),
        )
    })
}

fn lock_file(path: &Path) -> Result<File, WorkspaceError> {
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(io)
}

/// Start the scheduler unless one is running.
fn ensure_scheduler(home: &Path) -> Result<(), WorkspaceError> {
    let lock = lock_file(&home.join(SCHEDULER_LOCK))?;
    match lock.try_lock() {
        // Someone schedules, and looks again after giving up the lock.
        Err(TryLockError::WouldBlock) => Ok(()),
        Err(TryLockError::Error(e)) => Err(io(e)),
        Ok(()) => {
            drop(lock);
            process::start_detached(&["queue", "work"])
                .map(|_| ())
                .map_err(|e| io(format!("start the scheduler: {e}")))
        }
    }
}

// ---- submitting ----

/// Who a stage's checks are run for.
pub struct Requester<'a> {
    pub workspace_id: &'a str,
    pub project: &'a str,
    pub issue_key: &'a str,
}

/// A background check that has no result yet.
pub struct Pending {
    pub check: String,
    pub job: Job,
    pub waits: Vec<Wait>,
}

impl Pending {
    fn describe(&self) -> String {
        let state = match self.job.state {
            JobState::Running => "running".to_string(),
            _ if self.waits.is_empty() => "about to start".into(),
            _ => {
                let why: Vec<String> = self.waits.iter().map(Wait::message).collect();
                let kind = if self.waits.iter().all(Wait::is_lasting) {
                    "no machine can take it"
                } else {
                    "waiting"
                };
                format!("{kind} ({})", why.join("; "))
            }
        };
        format!("{} job {}: {state}", self.check, self.job.id)
    }
}

pub fn describe(pending: &[Pending]) -> String {
    pending
        .iter()
        .map(Pending::describe)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Results of finished background checks of the workspace on `commit`.
pub fn finished_records(
    workspace_id: &str,
    commit: &str,
) -> Result<Vec<(String, CheckRecord)>, WorkspaceError> {
    let Some(registry) = Registry::open_existing(&home()?)? else {
        return Ok(Vec::new());
    };
    Ok(registry
        .finished_on(workspace_id, commit)?
        .into_iter()
        .filter_map(|job| {
            let record = serde_json::from_str(job.latest()?.record.as_deref()?).ok()?;
            Some((job.work.run_id, record))
        })
        .collect())
}

/// Why a check cannot be a job: a job is tied to a commit.
pub fn needs_commit(record: &CheckRecord) -> Option<&'static str> {
    (record.dirty || record.commit.is_none())
        .then_some("a background check runs on a commit: commit (or remove) your changes first")
}

fn work_for(
    ctx: &GateContext,
    name: &str,
    binding: &CheckBinding,
    record: &CheckRecord,
    requester: &Requester,
) -> Result<Work, WorkspaceError> {
    let git_dir = gate::git(
        ctx.root,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok_or_else(|| WorkspaceError::InvalidState("queue:not a git repository".into()))?;
    Ok(Work {
        workspace_id: requester.workspace_id.into(),
        project: requester.project.into(),
        git_dir,
        path_env: std::env::var("PATH").unwrap_or_default(),
        issue_key: requester.issue_key.into(),
        product: ctx.product.into(),
        run_id: ctx.run_id.into(),
        stage: ctx.stage.into(),
        check: name.into(),
        commit: record.commit.clone().unwrap_or_default(),
        base_sha: ctx.base_sha.into(),
        fingerprint: record.fingerprint.clone().unwrap_or_default(),
        binding: serde_json::to_string(binding).map_err(io)?,
        needs: binding.resources.clone().unwrap_or_default(),
        shareable: crate::check_reuse::enabled(name, binding),
        no_reuse: ctx.no_reuse,
        retries: binding.retries.unwrap_or(1),
        timeout_secs: binding.timeout_minutes.map(|m| i64::from(m) * 60),
    })
}

/// The result of a finished job as the stage's gate sees it.
fn report_of(job: &Job, attempt: &Attempt, name: &str, ctx: &GateContext) -> GateReport {
    let mut record: CheckRecord = attempt
        .record
        .as_deref()
        .and_then(|r| serde_json::from_str(r).ok())
        .unwrap_or_else(|| gate::new_record(ctx, name));
    let outcome = job.outcome.unwrap_or(Outcome::Unknown);
    if outcome != Outcome::Passed {
        let what = match outcome {
            Outcome::Environment => "the machine was not fit to run it",
            Outcome::Interrupted => "it was interrupted",
            Outcome::TimedOut => "it took too long",
            Outcome::Unknown => "its result is unknown",
            _ => "",
        };
        record.status = "failed".into();
        let detail = attempt.detail.clone().unwrap_or_default();
        record.detail = match what {
            "" => detail,
            what => format!(
                "{what}: {detail} (job {id}; `popsicle queue retry {id}` runs it again)",
                id = job.id
            ),
        };
    }
    record.job = Some(JobRef {
        id: job.id.clone(),
        attempt: attempt.number,
        machine_id: attempt.machine_id.clone(),
        queued_secs: attempt.started_at - attempt.queued_at,
    });
    GateReport {
        name: format!("check:{name}"),
        passed: record.status == "passed",
        detail: record.detail.clone(),
        record: Some(record),
    }
}

/// Results of the stage's background checks: take what is there, submit the
/// rest, and with `wait` stay until all are finished.
pub fn settle(
    ctx: &GateContext,
    gates: &[GateSpec],
    requester: &Requester,
    wait: bool,
) -> Result<(BTreeMap<String, GateReport>, Vec<Pending>), WorkspaceError> {
    let mut reports = BTreeMap::new();
    let mut jobs: Vec<(String, String)> = Vec::new();
    let names = gates.iter().filter_map(GateSpec::check_name);
    let background: Vec<(&str, &CheckBinding)> = names
        .filter_map(|n| Some((n, ctx.checks.get(n)?)))
        .filter(|(_, b)| b.background && b.skip.is_none() && b.run.is_some())
        .collect();
    if background.is_empty() {
        return Ok((reports, Vec::new()));
    }
    let home = home()?;
    let mut registry = registry(&home)?;
    for (name, binding) in background {
        let mut record = gate::new_record(ctx, name);
        if let Some(why) = needs_commit(&record) {
            record.status = "failed".into();
            record.detail = why.into();
            reports.insert(
                name.to_string(),
                GateReport {
                    name: format!("check:{name}"),
                    passed: false,
                    detail: record.detail.clone(),
                    record: Some(record),
                },
            );
            continue;
        }
        let problem = gate::identify(ctx, name, binding, &mut record);
        let work = work_for(ctx, name, binding, &record, requester)?;
        let now = unix_now();
        let known = registry.job_for(&work)?;
        if let Some(job) = known.as_ref().filter(|j| j.state == JobState::Done) {
            if ctx.no_reuse {
                registry.retry(&job.id, now)?;
            } else if let Some(attempt) = job.latest() {
                reports.insert(name.to_string(), report_of(job, attempt, name, ctx));
                continue;
            }
        }
        let under_way =
            known.is_some_and(|j| matches!(j.state, JobState::Queued | JobState::Running));
        if !under_way && work.shareable && !ctx.no_reuse && problem.is_none() {
            if let Some(report) = gate::take_over(ctx, name, binding, &record) {
                reports.insert(name.to_string(), report);
                continue;
            }
        }
        let job = registry.submit(&work, &ulid::Ulid::generate().to_string(), now)?;
        jobs.push((name.to_string(), job.id));
    }
    if jobs.is_empty() {
        return Ok((reports, Vec::new()));
    }
    registry.observe(&Host::current(&home)?, unix_now())?;
    ensure_scheduler(&home)?;
    if wait {
        for (_, id) in &jobs {
            wait_for(&registry, &home, id, None)?;
        }
    }
    let mut pending = Vec::new();
    for (name, id) in jobs {
        let job = registry.job(&id)?;
        match (job.state, job.latest()) {
            (JobState::Done, Some(attempt)) => {
                let report = report_of(&job, attempt, &name, ctx);
                reports.insert(name, report);
            }
            _ => {
                let waits = waits_of(&registry, &id)?;
                pending.push(Pending {
                    check: name,
                    job,
                    waits,
                });
            }
        }
    }
    Ok((reports, pending))
}

fn waits_of(registry: &Registry, id: &str) -> Result<Vec<Wait>, WorkspaceError> {
    Ok(
        plan(&registry.open_jobs()?, &registry.machines()?, unix_now())
            .into_iter()
            .find(|(job, _)| job == id)
            .map(|(_, waits)| waits)
            .unwrap_or_default(),
    )
}

/// Stay until the job is finished; `false` when `limit` passes first.
fn wait_for(
    registry: &Registry,
    home: &Path,
    id: &str,
    limit: Option<Duration>,
) -> Result<bool, WorkspaceError> {
    let started = Instant::now();
    let mut looked = Instant::now();
    loop {
        if matches!(registry.job(id)?.state, JobState::Done | JobState::Canceled) {
            return Ok(true);
        }
        if limit.is_some_and(|l| started.elapsed() >= l) {
            return Ok(false);
        }
        // The scheduler may have been killed.
        if looked.elapsed() >= Duration::from_secs(5) {
            ensure_scheduler(home)?;
            looked = Instant::now();
        }
        std::thread::sleep(TICK);
    }
}

// ---- scheduling ----

/// What became of an attempt that has no outcome yet.
#[derive(Debug, PartialEq, Eq)]
enum Fate {
    Alive,
    /// Its process is gone; others of its group may be left.
    Gone,
}

fn fate(attempt: &Attempt, now: i64) -> Fate {
    let alive = match (attempt.pid, &attempt.pid_started) {
        (Some(pid), Some(started)) => process::started_at(pid).as_ref() == Some(started),
        _ => now - attempt.started_at < START_GRACE_SECS,
    };
    if alive {
        Fate::Alive
    } else {
        Fate::Gone
    }
}

/// Whether an attempt that has no outcome will not get one from its process.
pub(crate) fn is_gone(attempt: &Attempt, now: i64) -> bool {
    attempt.outcome.is_none() && fate(attempt, now) == Fate::Gone
}

/// End whatever is left of an attempt. The group's number still belongs to it
/// unless a new process with that pid has taken its place.
fn end_attempt(attempt: &Attempt) {
    let Some(pid) = attempt.pid else { return };
    let taken = process::started_at(pid).is_some_and(|s| Some(s) != attempt.pid_started);
    if !taken {
        process::end_group(pid);
    }
}

/// Settle the attempts on this machine that ended without a word, ran out of
/// time, or are to be canceled. Slots are only returned here once the
/// attempt's processes are gone.
pub fn reconcile(registry: &mut Registry, machine_id: &str) -> Result<(), WorkspaceError> {
    for job in registry.open_jobs()? {
        let Some(attempt) = job
            .latest()
            .filter(|a| job.state == JobState::Running && a.outcome.is_none())
        else {
            continue;
        };
        if attempt.machine_id != machine_id {
            continue;
        }
        let now = unix_now();
        let overdue = job
            .work
            .timeout_secs
            .is_some_and(|t| now - attempt.started_at > t);
        let (outcome, detail) = match fate(attempt, now) {
            Fate::Gone => (
                Outcome::Interrupted,
                "its process ended without a result".to_string(),
            ),
            Fate::Alive if job.cancel => (Outcome::Canceled, "canceled".into()),
            Fate::Alive if overdue => (
                Outcome::TimedOut,
                format!(
                    "ended after {} minutes",
                    job.work.timeout_secs.unwrap_or_default() / 60
                ),
            ),
            Fate::Alive => continue,
        };
        // It may have finished between reading and now.
        if fate(attempt, now) == Fate::Gone
            && registry
                .job(&job.id)?
                .attempts
                .iter()
                .any(|a| a.id == attempt.id && a.outcome.is_some())
        {
            continue;
        }
        end_attempt(attempt);
        registry.finish_attempt(&attempt.id, outcome, &detail, None, unix_now())?;
    }
    Ok(())
}

/// Be the scheduler: reconcile, start what can start, and leave when nothing
/// is under way and nothing can start without someone changing something.
fn schedule(home: &Path) -> Result<(), WorkspaceError> {
    loop {
        let lock = lock_file(&home.join(SCHEDULER_LOCK))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(()),
            Err(TryLockError::Error(e)) => return Err(io(e)),
        }
        schedule_locked(home)?;
        drop(lock);
        // Someone who submitted while the lock was still held relies on this.
        if !work_left(&registry(home)?)? {
            return Ok(());
        }
    }
}

fn work_left(registry: &Registry) -> Result<bool, WorkspaceError> {
    let jobs = registry.open_jobs()?;
    Ok(jobs.iter().any(|j| j.state == JobState::Running)
        || plan(&jobs, &registry.machines()?, unix_now())
            .iter()
            .any(|(_, waits)| waits.is_empty() || !waits.iter().all(Wait::is_lasting)))
}

fn schedule_locked(home: &Path) -> Result<(), WorkspaceError> {
    let mut registry = registry(home)?;
    let mut observed = Instant::now();
    let mut host = Host::current(home)?;
    registry.observe(&host, unix_now())?;
    // Ended children stay around until they are collected, and would look
    // alive to anyone who asks for them.
    let mut children: Vec<std::process::Child> = Vec::new();
    loop {
        children.retain_mut(|c| !matches!(c.try_wait(), Ok(Some(_))));
        if observed.elapsed() >= OBSERVE_EVERY {
            host = Host::current(home)?;
            registry.observe(&host, unix_now())?;
            observed = Instant::now();
        }
        let Some(me) = registry.of_host(&host.key)? else {
            return Ok(());
        };
        reconcile(&mut registry, &me.id)?;
        let decided = plan(&registry.open_jobs()?, &registry.machines()?, unix_now());
        for (job_id, waits) in decided {
            if !waits.is_empty() {
                continue;
            }
            let attempt_id = ulid::Ulid::generate().to_string();
            // Another command may have canceled it, or taken the machine out,
            // since the plan was made.
            let Ok(Ok(attempt)) = registry.begin_attempt(&job_id, &attempt_id, unix_now()) else {
                continue;
            };
            match process::start_detached(&["queue", "run-attempt", &attempt.id]) {
                Ok(child) => {
                    if let Some(started) = process::started_at(child.id()) {
                        registry.set_process(&attempt.id, child.id(), &started)?;
                    }
                    children.push(child);
                }
                Err(e) => {
                    let detail = format!("could not be started: {e}");
                    registry.finish_attempt(
                        &attempt.id,
                        Outcome::Environment,
                        &detail,
                        None,
                        unix_now(),
                    )?;
                }
            }
        }
        if !work_left(&registry)? {
            return Ok(());
        }
        std::thread::sleep(TICK);
    }
}

// ---- running ----

/// A checkout only this attempt uses. Dropping the lock gives it back.
struct Checkout {
    dir: PathBuf,
    _lock: File,
}

fn run_git(git_dir: &str, dir: Option<&Path>, args: &[&str]) -> Result<(), String> {
    let mut command = Command::new("git");
    match dir {
        Some(dir) => command.current_dir(dir),
        None => command.arg("--git-dir").arg(git_dir),
    };
    let out = command.args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Take a free checkout of the project and put it on `commit`. Ignored files
/// stay: they are the build caches. Untracked ones go.
fn take_checkout(home: &Path, work: &Work) -> Result<Checkout, String> {
    let base = home.join("checkouts").join(&work.workspace_id);
    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let (dir, lock) = (1..)
        .find_map(|n: u32| {
            let lock = match lock_file(&base.join(format!("{n}.lock"))) {
                Ok(lock) => lock,
                Err(e) => return Some(Err(e.to_string())),
            };
            match lock.try_lock() {
                Ok(()) => Some(Ok((base.join(n.to_string()), lock))),
                Err(TryLockError::WouldBlock) => None,
                Err(TryLockError::Error(e)) => Some(Err(e.to_string())),
            }
        })
        .ok_or("no checkout")??;
    let update = || -> Result<(), String> {
        run_git(
            &work.git_dir,
            Some(&dir),
            &["checkout", "--quiet", "--detach", "--force", &work.commit],
        )?;
        run_git(&work.git_dir, Some(&dir), &["clean", "-ffdq"])
    };
    if !dir.join(".git").exists() || update().is_err() {
        // New, or its repository moved: make it anew. It is ours alone.
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        run_git(
            &work.git_dir,
            None,
            &[
                "worktree",
                "add",
                "--quiet",
                "--force",
                "--detach",
                &dir.display().to_string(),
                &work.commit,
            ],
        )?;
    }
    if dir.join(".gitmodules").exists() {
        run_git(
            &work.git_dir,
            Some(&dir),
            &["submodule", "update", "--init", "--recursive", "--quiet"],
        )?;
    }
    Ok(Checkout { dir, _lock: lock })
}

/// What the check's record means for the job.
fn outcome_of(record: &CheckRecord) -> Outcome {
    match (record.status.as_str(), record.exit_code) {
        ("passed", _) => Outcome::Passed,
        (_, Some(EXIT_ENVIRONMENT)) => Outcome::Environment,
        // `sh` reports a command ended by HUP, INT, KILL or TERM as 128 + n.
        (_, Some(129 | 130 | 137 | 143)) => Outcome::Interrupted,
        (_, Some(_)) => Outcome::Failed,
        // It ran (there is a log) but a signal ended the shell itself.
        (_, None) if record.log.is_some() => Outcome::Interrupted,
        (_, None) => Outcome::Environment,
    }
}

/// Carry out one attempt: checkout, preflight, check.
fn attempt_check(
    home: &Path,
    registry: &Registry,
    attempt_id: &str,
    work: &Work,
) -> Result<(Outcome, CheckRecord), (Outcome, String)> {
    let environment = |detail: String| (Outcome::Environment, detail);
    let mut binding: CheckBinding = serde_json::from_str(&work.binding)
        .map_err(|e| environment(format!("unreadable check configuration: {e}")))?;
    let checkout = take_checkout(home, work).map_err(environment)?;
    let _ = registry.set_checkout(attempt_id, &checkout.dir.display().to_string());
    let preflight = binding.preflight.take();
    let checks = BTreeMap::from([(work.check.clone(), binding)]);
    let state = home.join("workspaces").join(&work.workspace_id);
    let ctx = GateContext {
        root: &checkout.dir,
        state_dir: &state,
        product: &work.product,
        run_id: &work.run_id,
        stage: &work.stage,
        base_sha: &work.base_sha,
        checks: &checks,
        machine: storage::machines::check_origin(home).ok(),
        finished: finished_records(&work.workspace_id, &work.commit).unwrap_or_default(),
        no_reuse: work.no_reuse,
    };
    if let Some(command) = preflight {
        let command = ctx.interpolate(&command);
        let out = Command::new("sh")
            .arg("-c")
            .arg(&command)
            .current_dir(&checkout.dir)
            .envs(ctx.command_env())
            .output()
            .map_err(|e| environment(format!("preflight `{command}`: {e}")))?;
        if !out.status.success() {
            return Err(environment(format!(
                "preflight `{command}` failed: {}",
                gate::tail(&String::from_utf8_lossy(&out.stderr), 5)
            )));
        }
    }
    let record = gate::eval_check(&ctx, &work.check)
        .record
        .ok_or_else(|| (Outcome::Unknown, "the check left no record".to_string()))?;
    Ok((outcome_of(&record), record))
}

fn run_attempt(home: &Path, attempt_id: &str) -> Result<(), WorkspaceError> {
    let mut registry = registry(home)?;
    let job = registry.job_of_attempt(attempt_id)?;
    let me = std::process::id();
    if let Some(started) = process::started_at(me) {
        registry.set_process(attempt_id, me, &started)?;
    }
    if !job.work.path_env.is_empty() {
        std::env::set_var("PATH", &job.work.path_env);
    }
    let (outcome, detail, record) = match attempt_check(home, &registry, attempt_id, &job.work) {
        Ok((outcome, record)) => (
            outcome,
            record.detail.clone(),
            serde_json::to_string(&record).ok(),
        ),
        Err((outcome, detail)) => (outcome, detail, None),
    };
    registry.finish_attempt(attempt_id, outcome, &detail, record.as_deref(), unix_now())?;
    // Slots are free now; the scheduler may be gone.
    ensure_scheduler(home)
}

// ---- commands ----

fn job_json(job: &Job, waits: &[Wait], machines: &BTreeMap<String, String>) -> Value {
    let w = &job.work;
    let now = unix_now();
    let attempts: Vec<Value> = job
        .attempts
        .iter()
        .map(|a| {
            json!({
                "id": a.id,
                "number": a.number,
                "machine": machines.get(&a.machine_id).unwrap_or(&a.machine_id),
                "machine_id": a.machine_id,
                "executor": a.executor,
                "queued_secs": a.started_at - a.queued_at,
                "run_secs": a.finished_at.unwrap_or(now) - a.started_at,
                "started_at": rfc3339(a.started_at),
                "finished_at": a.finished_at.map(rfc3339),
                "outcome": a.outcome,
                "detail": a.detail,
                "checkout": a.checkout,
                "log": a.record.as_deref()
                    .and_then(|r| serde_json::from_str::<Value>(r).ok())
                    .map(|r| r["log"].clone()),
            })
        })
        .collect();
    json!({
        "id": job.id,
        "project": w.project,
        "workspace_id": w.workspace_id,
        "issue_key": w.issue_key,
        "run_id": w.run_id,
        "stage": w.stage,
        "check": w.check,
        "product": w.product,
        "commit": w.commit,
        "needs": w.needs,
        "state": job.state,
        "outcome": job.outcome,
        "note": job.note,
        "submitted_at": rfc3339(job.submitted_at),
        "finished_at": job.finished_at.map(rfc3339),
        "waiting_secs": (job.state == JobState::Queued).then(|| now - job.queued_since()),
        "waiting_for": waits.iter().map(|w| json!({
            "message": w.message(),
            "reasons": crate::reason::of_wait(w),
            "lasting": w.is_lasting(),
        })).collect::<Vec<_>>(),
        "no_compatible_machine": !waits.is_empty() && waits.iter().all(Wait::is_lasting),
        "attempts": attempts,
    })
}

fn machine_names(registry: &Registry) -> Result<BTreeMap<String, String>, WorkspaceError> {
    Ok(registry
        .machines()?
        .into_iter()
        .map(|m| (m.id, m.name))
        .collect())
}

/// What `queue list` shows.
pub struct Listing {
    pub jobs: Vec<Job>,
    /// Finished jobs it does not show.
    pub more: usize,
}

/// `cli-ux/queue#ListJobs`: every open job, then the latest `limit` finished ones.
pub fn listing(registry: &Registry, limit: usize) -> Result<Listing, WorkspaceError> {
    let mut jobs = registry.open_jobs()?;
    let finished = registry.finished_jobs(limit)?;
    let more = registry.finished_count()?.saturating_sub(finished.len());
    jobs.extend(finished);
    Ok(Listing { jobs, more })
}

/// The end of what an attempt wrote.
#[derive(Debug, Clone)]
pub struct LogPart {
    pub attempt: u32,
    pub path: String,
    pub text: String,
    /// Bytes of the whole log, and of `text` in it.
    pub size: u64,
    pub given: u64,
    /// There is more before `text`.
    pub cut: bool,
}

/// `cli-ux/queue#ReadLog`: the last `limit` bytes an attempt wrote, of the
/// latest attempt unless one is named.
pub fn read_log(
    registry: &Registry,
    home: &Path,
    job: &str,
    attempt: Option<u32>,
    limit: u64,
) -> Result<LogPart, WorkspaceError> {
    let found = registry.job(job)?;
    let of = match attempt {
        Some(n) => found.attempts.iter().find(|a| a.number == n),
        None => found.latest(),
    };
    let Some(of) = of else {
        return Err(WorkspaceError::NotFound(match attempt {
            Some(n) => format!("attempt {n} of job {job}"),
            None => format!("job {job} has not run yet, so it has no log"),
        }));
    };
    let record: Option<CheckRecord> = of
        .record
        .as_deref()
        .and_then(|r| serde_json::from_str(r).ok());
    let Some(path) = record.and_then(|r| r.log) else {
        return Err(WorkspaceError::NotFound(match of.outcome {
            None => format!("job {job} is still running; its log is written when it ends"),
            Some(_) => format!(
                "attempt {} of job {job} ended before it wrote a log",
                of.number
            ),
        }));
    };
    // Evidence of this job's workspace, whatever the record says.
    let evidence = home.join("workspaces").join(&found.work.workspace_id);
    let gone = |_| WorkspaceError::NotFound(format!("the log {path} is no longer there"));
    let real = Path::new(&path).canonicalize().map_err(gone)?;
    if !evidence
        .canonicalize()
        .is_ok_and(|dir| real.starts_with(dir))
    {
        return Err(WorkspaceError::InvalidState(format!(
            "{path} is not a log of this queue"
        )));
    }
    let mut file = File::open(&real).map_err(io)?;
    let size = file.metadata().map_err(io)?.len();
    let from = size.saturating_sub(limit);
    file.seek(SeekFrom::Start(from)).map_err(io)?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes).map_err(io)?;
    Ok(LogPart {
        attempt: of.number,
        path,
        text: String::from_utf8_lossy(&bytes).into_owned(),
        size,
        given: bytes.len() as u64,
        cut: from > 0,
    })
}

fn show(registry: &Registry, id: &str) -> Result<CommandResponse, WorkspaceError> {
    let job = registry.job(id)?;
    let value = job_json(&job, &waits_of(registry, id)?, &machine_names(registry)?);
    let next = match job.state {
        JobState::Queued | JobState::Running => format!("popsicle queue wait {id}"),
        JobState::Done if job.outcome == Some(Outcome::Passed) => format!(
            "popsicle pipeline stage complete {} --run {}",
            job.work.stage, job.work.run_id
        ),
        _ => format!("popsicle queue retry {id}"),
    };
    Ok(CommandResponse {
        status: "ok",
        next_step: Some(next),
        fields: BTreeMap::from([("job".into(), value.to_string())]),
    })
}

fn run(action: &QueueAction) -> Result<CommandResponse, WorkspaceError> {
    let home = home()?;
    let empty = |status| CommandResponse {
        status,
        next_step: None,
        fields: BTreeMap::new(),
    };
    match action {
        QueueAction::Work => return schedule(&home).map(|()| empty("ok")),
        QueueAction::RunAttempt { attempt } => {
            return run_attempt(&home, attempt).map(|()| empty("ok"))
        }
        _ => {}
    }
    let Some(mut registry) = Registry::open_existing(&home)? else {
        if let QueueAction::List { ssh, .. } = action {
            let mut response = empty("ok");
            response.fields.insert("jobs".into(), "[]".into());
            response.fields.insert("more".into(), "0".into());
            ssh_view::attach(&mut response.fields, &home, *ssh, Part::Queue, None);
            return Ok(response);
        }
        return Err(WorkspaceError::NotFound("the queue is empty".into()));
    };
    // Whoever looks also makes sure that someone is working on it.
    if registry
        .open_jobs()?
        .iter()
        .any(|j| j.state == JobState::Running)
        || work_left(&registry)?
    {
        ensure_scheduler(&home)?;
    }
    match action {
        QueueAction::List { limit, ssh } => {
            let names = machine_names(&registry)?;
            let listing = listing(&registry, *limit)?;
            let waits: BTreeMap<String, Vec<Wait>> =
                plan(&registry.open_jobs()?, &registry.machines()?, unix_now())
                    .into_iter()
                    .collect();
            let jobs: Vec<Value> = listing
                .jobs
                .iter()
                .map(|j| job_json(j, waits.get(&j.id).map_or(&[], Vec::as_slice), &names))
                .collect();
            let mut fields = BTreeMap::from([
                ("jobs".into(), Value::from(jobs).to_string()),
                ("more".into(), json!(listing.more).to_string()),
            ]);
            ssh_view::attach(&mut fields, &home, *ssh, Part::Queue, None);
            Ok(CommandResponse {
                status: "ok",
                next_step: Some("popsicle queue show <job>".into()),
                fields,
            })
        }
        QueueAction::Show { job } => show(&registry, job),
        QueueAction::Log {
            job,
            attempt,
            bytes,
        } => {
            let part = read_log(&registry, &home, job, *attempt, *bytes)?;
            let log = json!({
                "job": job, "attempt": part.attempt, "path": part.path, "text": part.text,
                "size": part.size, "given": part.given, "cut": part.cut,
            });
            Ok(CommandResponse {
                status: "ok",
                next_step: None,
                fields: BTreeMap::from([("log".into(), log.to_string())]),
            })
        }
        QueueAction::Wait { job, timeout_secs } => {
            let limit = timeout_secs.map(Duration::from_secs);
            let finished = wait_for(&registry, &home, job, limit)?;
            let mut response = show(&registry, job)?;
            if !finished || registry.job(job)?.outcome != Some(Outcome::Passed) {
                response.status = "failed";
            }
            Ok(response)
        }
        QueueAction::Cancel { job } => {
            let canceled = registry.request_cancel(job, unix_now())?;
            // A running one is ended by the scheduler, which owns its slots.
            if canceled.state == JobState::Running {
                ensure_scheduler(&home)?;
                wait_for(&registry, &home, job, Some(Duration::from_secs(20)))?;
            }
            show(&registry, job)
        }
        QueueAction::Retry { job } => {
            registry.retry(job, unix_now())?;
            ensure_scheduler(&home)?;
            show(&registry, job)
        }
        QueueAction::Work | QueueAction::RunAttempt { .. } => unreachable!("handled above"),
    }
}

/// Run a `queue` command.
pub fn execute(action: &QueueAction) -> Result<CommandResponse, CliError> {
    let (verb, job) = match action {
        QueueAction::Show { job } => ("show", job),
        QueueAction::Log { job, .. } => ("log", job),
        QueueAction::Wait { job, .. } => ("wait", job),
        QueueAction::Cancel { job } => ("cancel", job),
        QueueAction::Retry { job } => ("retry", job),
        _ => return run(action).map_err(ws_err),
    };
    // `<alias>/<job>` is how the lists name a job of another machine.
    if let Some((alias, id)) = job.split_once('/') {
        let command = format!("popsicle queue {verb} {id}");
        return Err(ssh_view::view_only(job, alias, &command));
    }
    run(action).map_err(ws_err)
}

/// Wake the scheduler after something it waits for changed.
pub fn wake() {
    let wake = || -> Result<(), WorkspaceError> {
        let home = home()?;
        match Registry::open_existing(&home)? {
            Some(r) if work_left(&r)? => ensure_scheduler(&home),
            _ => Ok(()),
        }
    };
    if let Err(e) = wake() {
        eprintln!("queue: {e}");
    }
}

/// The terminal form of a `queue` response.
pub fn text(response: &CommandResponse) -> Option<String> {
    let field = |k: &str| -> Option<Value> { serde_json::from_str(response.fields.get(k)?).ok() };
    let s = |v: &Value| v.as_str().unwrap_or("-").to_string();
    let line = |j: &Value| {
        let state = match (s(&j["state"]).as_str(), j["outcome"].as_str()) {
            ("done", Some(outcome)) => outcome.replace('_', " "),
            (state, _) => state.to_string(),
        };
        let commit = s(&j["commit"]);
        format!(
            "{}  {state:<11} {} {} {} @ {}",
            j["ref"].as_str().unwrap_or(&s(&j["id"])),
            s(&j["project"]),
            s(&j["issue_key"]),
            s(&j["check"]),
            &commit[..commit.len().min(10)]
        )
    };
    let waiting = |j: &Value| -> String {
        let why: Vec<String> = j["waiting_for"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|w| s(&w["message"]))
            .collect();
        match (why.is_empty(), j["no_compatible_machine"] == true) {
            (true, _) => String::new(),
            (_, true) => format!("    no machine can take it: {}\n", why.join("; ")),
            _ => format!("    waiting {}s: {}\n", j["waiting_secs"], why.join("; ")),
        }
    };
    let mut out = String::new();
    if let Some(jobs) = field("jobs") {
        let ssh = field("ssh_machines");
        if ssh.is_some() {
            out.push_str("on this machine\n");
        }
        let jobs = jobs.as_array()?.clone();
        if jobs.is_empty() {
            out.push_str("the queue is empty\n");
        }
        for j in &jobs {
            let _ = writeln!(out, "{}", line(j));
            out.push_str(&waiting(j));
        }
        if let Some(more) = field("more").and_then(|m| m.as_u64()).filter(|m| *m > 0) {
            let _ = writeln!(
                out,
                "{more} more finished; see them with --limit {}",
                jobs.len() as u64 + more
            );
        }
        if let Some(all) = &ssh {
            let line = |j: &Value| format!("{}\n{}", line(j), waiting(j));
            out.push_str(&ssh_view::queue_text(all.as_array()?, line));
        }
        if let Some(e) = response.fields.get("ssh_error") {
            let _ = writeln!(out, "ssh machines: {e}");
        }
        return Some(out);
    }
    if let Some(log) = field("log") {
        if log["cut"] == true {
            let _ = writeln!(
                out,
                "[the last {} of {} bytes of {}]",
                log["given"],
                log["size"],
                s(&log["path"])
            );
        }
        out.push_str(log["text"].as_str()?);
        return Some(out);
    }
    let j = field("job")?;
    if j["check"].is_null() {
        return None;
    }
    let _ = writeln!(out, "{}", line(&j));
    out.push_str(&waiting(&j));
    if let Some(note) = j["note"].as_str() {
        let _ = writeln!(out, "    {note}");
    }
    for a in j["attempts"].as_array()? {
        let _ = writeln!(
            out,
            "  attempt {} on {}: {}, queued {}s, ran {}s",
            a["number"],
            s(&a["machine"]),
            a["outcome"].as_str().unwrap_or("running"),
            a["queued_secs"],
            a["run_secs"]
        );
        for (label, value) in [("log", &a["log"]), ("detail", &a["detail"])] {
            if let Some(v) = value.as_str() {
                let _ = writeln!(out, "    {label}: {v}");
            }
        }
    }
    if let Some(next) = &response.next_step {
        let _ = writeln!(out, "next: {next}");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_refuses_what_it_does_not_understand() {
        let args = |l: &str| l.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(
            parse(&args("queue wait J --timeout 5")).unwrap(),
            QueueAction::Wait {
                job: "J".into(),
                timeout_secs: Some(5)
            }
        );
        assert_eq!(
            parse(&args("queue log J --attempt 2 --bytes 99999999999")).unwrap(),
            QueueAction::Log {
                job: "J".into(),
                attempt: Some(2),
                bytes: MOST_LOG_BYTES
            }
        );
        for bad in [
            "queue",
            "queue log",
            "queue show",
            "queue wait J --timeout x",
            "queue x",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn exit_codes_tell_code_from_environment_from_interruption() {
        let record = |status: &str, exit_code: Option<i32>, log: Option<&str>| {
            CheckRecord {
            status: status.into(),
            exit_code,
            log: log.map(str::to_string),
            ..serde_json::from_value(json!({
                "stage": "s", "check": "c", "status": "", "started_at": 0, "finished_at": 0, "detail": ""
            }))
            .unwrap()
        }
        };
        for (r, expected) in [
            (record("passed", Some(0), Some("l")), Outcome::Passed),
            (record("failed", Some(1), Some("l")), Outcome::Failed),
            // Exit 0 without the promised evidence is the check's fault.
            (record("failed", Some(0), Some("l")), Outcome::Failed),
            (record("failed", Some(75), Some("l")), Outcome::Environment),
            (record("failed", Some(143), Some("l")), Outcome::Interrupted),
            (record("failed", None, Some("l")), Outcome::Interrupted),
            (record("failed", None, None), Outcome::Environment),
        ] {
            assert_eq!(outcome_of(&r), expected, "{r:?}");
        }
    }
}
