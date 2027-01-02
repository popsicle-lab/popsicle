//! Background checks on this machine (PDR-020): jobs, their attempts, and the
//! rule for which job starts next.
//!
//! A job is a check that has to be done for a run on a fixed commit. An
//! attempt is one execution of it. Results are written once: a report for an
//! attempt that already has an outcome, or that is not the job's latest,
//! changes nothing.

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::machines::{db_err, load, Machine, Registry};
use crate::resources::{denials, reserve_in, Denial, Denied, Needs, Request, Reservation};
use crate::WorkspaceError;

/// Registry format 3, on top of format 2.
pub(crate) const SCHEMA_3: &str = "
CREATE TABLE jobs (
    id           TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    project      TEXT NOT NULL,
    git_dir      TEXT NOT NULL,
    path_env     TEXT NOT NULL,
    issue_key    TEXT NOT NULL,
    product      TEXT NOT NULL,
    run_id       TEXT NOT NULL,
    stage        TEXT NOT NULL,
    check_name   TEXT NOT NULL,
    commit_sha   TEXT NOT NULL,
    base_sha     TEXT NOT NULL,
    fingerprint  TEXT NOT NULL,
    binding      TEXT NOT NULL,
    needs        TEXT NOT NULL,
    shareable    INTEGER NOT NULL,
    no_reuse     INTEGER NOT NULL,
    retries      INTEGER NOT NULL,
    timeout_secs INTEGER,
    state        TEXT NOT NULL,
    outcome      TEXT,
    cancel       INTEGER NOT NULL DEFAULT 0,
    note         TEXT,
    submitted_at INTEGER NOT NULL,
    finished_at  INTEGER,
    UNIQUE (workspace_id, run_id, stage, check_name, commit_sha, fingerprint)
);
CREATE INDEX jobs_by_state ON jobs (state, submitted_at);
CREATE TABLE attempts (
    id           TEXT PRIMARY KEY,
    job_id       TEXT NOT NULL REFERENCES jobs(id),
    number       INTEGER NOT NULL,
    machine_id   TEXT NOT NULL,
    executor     TEXT NOT NULL,
    queued_at    INTEGER NOT NULL,
    started_at   INTEGER NOT NULL,
    pid          INTEGER,
    pid_started  TEXT,
    checkout     TEXT,
    finished_at  INTEGER,
    outcome      TEXT,
    detail       TEXT,
    record       TEXT,
    UNIQUE (job_id, number)
);
";

/// A job waiting this long for slots is not overtaken any more.
pub const OVERTAKE_LIMIT_SECS: i64 = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Canceled,
}

/// How an attempt ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Passed,
    /// The check ran and says no.
    Failed,
    /// The machine or its surroundings were not fit to run it.
    Environment,
    /// Its process disappeared or was killed from outside.
    Interrupted,
    Canceled,
    TimedOut,
    Unknown,
}

impl Outcome {
    /// Worth another try without anyone changing anything.
    fn is_retryable(self) -> bool {
        matches!(self, Self::Environment | Self::Interrupted)
    }
}

/// `snake_case` name ⇄ value, through serde.
fn name_of<T: Serialize>(v: T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn named<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(name.into()).ok()
}

/// What to run, fixed when it is submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    pub workspace_id: String,
    pub project: String,
    /// The repository's common git directory.
    pub git_dir: String,
    /// `PATH` of whoever submitted it.
    pub path_env: String,
    pub issue_key: String,
    pub product: String,
    pub run_id: String,
    pub stage: String,
    pub check: String,
    pub commit: String,
    pub base_sha: String,
    pub fingerprint: String,
    /// The check's configuration as JSON.
    pub binding: String,
    pub needs: Needs,
    /// Its result may serve other jobs with the same commit and fingerprint.
    pub shareable: bool,
    pub no_reuse: bool,
    /// Further attempts after environment failures and interruptions.
    pub retries: u32,
    pub timeout_secs: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub work: Work,
    pub state: JobState,
    pub outcome: Option<Outcome>,
    /// Someone asked to cancel it.
    pub cancel: bool,
    pub note: Option<String>,
    pub submitted_at: i64,
    pub finished_at: Option<i64>,
    /// Oldest first.
    pub attempts: Vec<Attempt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    pub id: String,
    pub number: u32,
    pub machine_id: String,
    pub executor: String,
    /// When the job (re-)entered the queue for this attempt.
    pub queued_at: i64,
    pub started_at: i64,
    pub pid: Option<u32>,
    /// When the process with `pid` started; tells a reused pid apart.
    pub pid_started: Option<String>,
    pub checkout: Option<String>,
    pub finished_at: Option<i64>,
    pub outcome: Option<Outcome>,
    pub detail: Option<String>,
    /// The check record it produced, as JSON.
    pub record: Option<String>,
}

impl Job {
    pub fn latest(&self) -> Option<&Attempt> {
        self.attempts.last()
    }

    /// Since when it has been waiting for its next attempt.
    pub fn queued_since(&self) -> i64 {
        self.latest()
            .and_then(|a| a.finished_at)
            .unwrap_or(self.submitted_at)
            .max(self.submitted_at)
    }

    pub fn holder(&self) -> String {
        format!(
            "{} {} {}",
            self.work.project, self.work.issue_key, self.work.check
        )
    }

    fn same_check(&self, other: &Self) -> bool {
        self.work.shareable
            && other.work.shareable
            && !self.work.no_reuse
            && self.work.workspace_id == other.work.workspace_id
            && self.work.commit == other.work.commit
            && self.work.fingerprint == other.work.fingerprint
    }
}

/// Why a queued job does not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wait {
    /// No machine is registered.
    NoMachine,
    /// `(machine name, its reasons)`.
    Machine(String, Vec<Denial>),
    /// Free, but kept for an older job that has waited long enough.
    KeptFor { machine: String, job: String },
    /// The same check on the same commit is ahead; its result will do.
    SameCheck { job: String },
}

impl Wait {
    /// Whether waiting does not help.
    pub fn is_lasting(&self) -> bool {
        match self {
            Self::NoMachine => true,
            Self::Machine(_, why) => why.iter().any(Denial::is_lasting),
            Self::KeptFor { .. } | Self::SameCheck { .. } => false,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::NoMachine => "no machine is registered".into(),
            Self::Machine(name, why) => {
                let why: Vec<String> = why.iter().map(Denial::message).collect();
                format!("{name}: {}", why.join("; "))
            }
            Self::KeptFor { machine, job } => format!("{machine}: kept for the older job {job}"),
            Self::SameCheck { job } => format!("the same check is already ahead as job {job}"),
        }
    }
}

/// Decide every queued job, oldest first: no reasons means it starts now.
/// `jobs` are the queued and running ones in submission order.
pub fn plan(jobs: &[Job], machines: &[Machine], now: i64) -> Vec<(String, Vec<Wait>)> {
    let mut machines = machines.to_vec();
    // Per machine, the job it is kept for.
    let mut kept: Vec<Option<String>> = vec![None; machines.len()];
    let mut out = Vec::new();
    for (i, job) in jobs.iter().enumerate() {
        if job.state != JobState::Queued {
            continue;
        }
        let ahead = jobs
            .iter()
            .enumerate()
            .find(|(k, j)| job.same_check(j) && (j.state == JobState::Running || *k < i));
        if let Some((_, other)) = ahead {
            let job_id = other.id.clone();
            out.push((job.id.clone(), vec![Wait::SameCheck { job: job_id }]));
            continue;
        }
        let mut waits = Vec::new();
        let mut best: Option<usize> = None;
        for (k, machine) in machines.iter().enumerate() {
            let why = denials(machine, &job.work.needs, &job.work.workspace_id, now);
            if !why.is_empty() {
                waits.push(Wait::Machine(machine.name.clone(), why));
            } else if let Some(older) = &kept[k] {
                waits.push(Wait::KeptFor {
                    machine: machine.name.clone(),
                    job: older.clone(),
                });
            } else if best.is_none_or(|b| machine.free_slots() > machines[b].free_slots()) {
                best = Some(k);
            }
        }
        if machines.is_empty() {
            waits.push(Wait::NoMachine);
        }
        if let Some(k) = best {
            let machine = &mut machines[k];
            machine.reservations.push(Reservation {
                id: job.id.clone(),
                machine_id: machine.id.clone(),
                executor: String::new(),
                pool: None,
                workspace_id: job.work.workspace_id.clone(),
                holder: job.holder(),
                slots: job.work.needs.slots,
                exclusive: job.work.needs.exclusive.clone(),
                acquired_at: now,
            });
            out.push((job.id.clone(), Vec::new()));
            continue;
        }
        if now - job.queued_since() >= OVERTAKE_LIMIT_SECS {
            for (k, machine) in machines.iter().enumerate() {
                let why = denials(machine, &job.work.needs, &job.work.workspace_id, now);
                if kept[k].is_none() && !why.iter().any(Denial::is_lasting) {
                    kept[k] = Some(job.id.clone());
                }
            }
        }
        out.push((job.id.clone(), waits));
    }
    out
}

const JOB_COLUMNS: &str = "id, workspace_id, project, git_dir, path_env, issue_key, product, run_id, stage, check_name, commit_sha, base_sha, fingerprint, binding, needs, shareable, no_reuse, retries, timeout_secs, state, outcome, cancel, note, submitted_at, finished_at";

fn job_row(r: &Row) -> rusqlite::Result<Job> {
    let needs: String = r.get("needs")?;
    let state: String = r.get("state")?;
    let outcome: Option<String> = r.get("outcome")?;
    Ok(Job {
        id: r.get("id")?,
        work: Work {
            workspace_id: r.get("workspace_id")?,
            project: r.get("project")?,
            git_dir: r.get("git_dir")?,
            path_env: r.get("path_env")?,
            issue_key: r.get("issue_key")?,
            product: r.get("product")?,
            run_id: r.get("run_id")?,
            stage: r.get("stage")?,
            check: r.get("check_name")?,
            commit: r.get("commit_sha")?,
            base_sha: r.get("base_sha")?,
            fingerprint: r.get("fingerprint")?,
            binding: r.get("binding")?,
            needs: serde_json::from_str(&needs).unwrap_or_default(),
            shareable: r.get("shareable")?,
            no_reuse: r.get("no_reuse")?,
            retries: r.get("retries")?,
            timeout_secs: r.get("timeout_secs")?,
        },
        // Unreadable: not ours to start.
        state: named(&state).unwrap_or(JobState::Canceled),
        outcome: outcome.map(|o| named(&o).unwrap_or(Outcome::Unknown)),
        cancel: r.get("cancel")?,
        note: r.get("note")?,
        submitted_at: r.get("submitted_at")?,
        finished_at: r.get("finished_at")?,
        attempts: Vec::new(),
    })
}

fn attempts_of(db: &Connection, job_id: &str) -> Result<Vec<Attempt>, WorkspaceError> {
    let mut stmt = db
        .prepare("SELECT * FROM attempts WHERE job_id = ?1 ORDER BY number")
        .map_err(db_err)?;
    let attempts = stmt
        .query_map([job_id], |r| {
            let outcome: Option<String> = r.get("outcome")?;
            Ok(Attempt {
                id: r.get("id")?,
                number: r.get("number")?,
                machine_id: r.get("machine_id")?,
                executor: r.get("executor")?,
                queued_at: r.get("queued_at")?,
                started_at: r.get("started_at")?,
                pid: r.get("pid")?,
                pid_started: r.get("pid_started")?,
                checkout: r.get("checkout")?,
                finished_at: r.get("finished_at")?,
                outcome: outcome.map(|o| named(&o).unwrap_or(Outcome::Unknown)),
                detail: r.get("detail")?,
                record: r.get("record")?,
            })
        })
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(db_err)?;
    Ok(attempts)
}

fn select(db: &Connection, tail: &str, args: &[&str]) -> Result<Vec<Job>, WorkspaceError> {
    let mut stmt = db
        .prepare(&format!("SELECT {JOB_COLUMNS} FROM jobs {tail}"))
        .map_err(db_err)?;
    let jobs = stmt
        .query_map(rusqlite::params_from_iter(args), job_row)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(db_err)?;
    jobs.into_iter()
        .map(|mut job| {
            job.attempts = attempts_of(db, &job.id)?;
            Ok(job)
        })
        .collect()
}

fn one(db: &Connection, id: &str) -> Result<Job, WorkspaceError> {
    select(db, "WHERE id = ?1", &[id])?
        .pop()
        .ok_or_else(|| WorkspaceError::NotFound(format!("job {id}")))
}

impl Registry {
    fn queue_tx(&mut self) -> Result<rusqlite::Transaction<'_>, WorkspaceError> {
        self.conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)
    }

    /// Ask for `work` to be done. The same work is the same job; a canceled
    /// one is taken up again. Jobs of the same run, stage and check for
    /// another commit that have not started are canceled.
    pub fn submit(&mut self, work: &Work, new_id: &str, now: i64) -> Result<Job, WorkspaceError> {
        let tx = self.queue_tx()?;
        let needs =
            serde_json::to_string(&work.needs).map_err(|e| WorkspaceError::Io(e.to_string()))?;
        tx.execute(
            "INSERT INTO jobs (id, workspace_id, project, git_dir, path_env, issue_key, product, run_id, stage, check_name, commit_sha, base_sha, fingerprint, binding, needs, shareable, no_reuse, retries, timeout_secs, state, submitted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, 'queued', ?20)
             ON CONFLICT(workspace_id, run_id, stage, check_name, commit_sha, fingerprint)
             DO UPDATE SET state = 'queued', cancel = 0, outcome = NULL, finished_at = NULL, note = NULL, submitted_at = excluded.submitted_at
             WHERE jobs.state = 'canceled'",
            params![
                new_id,
                work.workspace_id,
                work.project,
                work.git_dir,
                work.path_env,
                work.issue_key,
                work.product,
                work.run_id,
                work.stage,
                work.check,
                work.commit,
                work.base_sha,
                work.fingerprint,
                work.binding,
                needs,
                work.shareable,
                work.no_reuse,
                work.retries,
                work.timeout_secs,
                now
            ],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE jobs SET state = 'canceled', cancel = 1, outcome = 'canceled', finished_at = ?6, note = 'replaced by a newer commit'
             WHERE workspace_id = ?1 AND run_id = ?2 AND stage = ?3 AND check_name = ?4 AND commit_sha != ?5 AND state = 'queued'",
            params![work.workspace_id, work.run_id, work.stage, work.check, work.commit, now],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        self.job_for(work)?
            .ok_or_else(|| WorkspaceError::Io("machine registry: job vanished".into()))
    }

    /// The job for `work`, if it was ever submitted.
    pub fn job_for(&self, work: &Work) -> Result<Option<Job>, WorkspaceError> {
        Ok(select(
            &self.conn,
            "WHERE workspace_id = ?1 AND run_id = ?2 AND stage = ?3 AND check_name = ?4 AND commit_sha = ?5 AND fingerprint = ?6",
            &[
                &work.workspace_id,
                &work.run_id,
                &work.stage,
                &work.check,
                &work.commit,
                &work.fingerprint,
            ],
        )?
        .pop())
    }

    pub fn job(&self, id: &str) -> Result<Job, WorkspaceError> {
        one(&self.conn, id)
    }

    /// Queued and running jobs in submission order.
    pub fn open_jobs(&self) -> Result<Vec<Job>, WorkspaceError> {
        select(
            &self.conn,
            "WHERE state IN ('queued', 'running') ORDER BY submitted_at, id",
            &[],
        )
    }

    /// Finished jobs of a workspace on one commit.
    pub fn finished_on(
        &self,
        workspace_id: &str,
        commit: &str,
    ) -> Result<Vec<Job>, WorkspaceError> {
        select(
            &self.conn,
            "WHERE state = 'done' AND workspace_id = ?1 AND commit_sha = ?2",
            &[workspace_id, commit],
        )
    }

    /// The latest finished jobs, newest first.
    pub fn finished_jobs(&self, limit: usize) -> Result<Vec<Job>, WorkspaceError> {
        select(
            &self.conn,
            &format!("WHERE state IN ('done', 'canceled') ORDER BY finished_at DESC, id DESC LIMIT {limit}"),
            &[],
        )
    }

    /// The latest finished jobs of these workspaces, newest first, and how many
    /// have finished in all.
    pub fn finished_of(
        &self,
        workspaces: &[String],
        limit: usize,
    ) -> Result<(Vec<Job>, usize), WorkspaceError> {
        let theirs = format!(
            "WHERE state IN ('done', 'canceled') AND workspace_id IN ({})",
            vec!["?"; workspaces.len()].join(", ")
        );
        let args: Vec<&str> = workspaces.iter().map(String::as_str).collect();
        let jobs = select(
            &self.conn,
            &format!("{theirs} ORDER BY finished_at DESC, id DESC LIMIT {limit}"),
            &args,
        )?;
        let all: i64 = self
            .conn
            .query_row(
                &format!("SELECT count(*) FROM jobs {theirs}"),
                rusqlite::params_from_iter(&args),
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok((jobs, all as usize))
    }

    /// How many jobs have finished.
    pub fn finished_count(&self) -> Result<usize, WorkspaceError> {
        self.conn
            .query_row(
                "SELECT count(*) FROM jobs WHERE state IN ('done', 'canceled')",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n as usize)
            .map_err(db_err)
    }

    /// Reserve slots for a queued job and begin its next attempt; `Err` with
    /// the machines' reasons when none can take it now.
    pub fn begin_attempt(
        &mut self,
        job_id: &str,
        attempt_id: &str,
        now: i64,
    ) -> Result<Result<Attempt, Denied>, WorkspaceError> {
        let tx = self.queue_tx()?;
        let job = one(&tx, job_id)?;
        if job.state != JobState::Queued || job.cancel {
            return Err(WorkspaceError::InvalidState(format!(
                "job {job_id} is not waiting to start"
            )));
        }
        let holder = job.holder();
        let request = Request {
            id: attempt_id,
            workspace_id: &job.work.workspace_id,
            holder: &holder,
            needs: &job.work.needs,
        };
        let reservation = match reserve_in(&tx, &request, now)? {
            Ok(r) => r,
            Err(denied) => return Ok(Err(denied)),
        };
        tx.execute(
            "INSERT INTO attempts (id, job_id, number, machine_id, executor, queued_at, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                attempt_id,
                job_id,
                job.attempts.len() as i64 + 1,
                reservation.machine_id,
                reservation.executor,
                job.queued_since(),
                now
            ],
        )
        .map_err(db_err)?;
        tx.execute("UPDATE jobs SET state = 'running' WHERE id = ?1", [job_id])
            .map_err(db_err)?;
        let attempt = attempts_of(&tx, job_id)?.pop();
        tx.commit().map_err(db_err)?;
        attempt
            .map(Ok)
            .ok_or_else(|| WorkspaceError::Io("machine registry: attempt vanished".into()))
    }

    /// The job an attempt belongs to.
    pub fn job_of_attempt(&self, attempt_id: &str) -> Result<Job, WorkspaceError> {
        let id: Option<String> = self
            .conn
            .query_row(
                "SELECT job_id FROM attempts WHERE id = ?1",
                [attempt_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        one(
            &self.conn,
            &id.ok_or_else(|| WorkspaceError::NotFound(format!("attempt {attempt_id}")))?,
        )
    }

    pub fn set_process(
        &self,
        attempt_id: &str,
        pid: u32,
        started: &str,
    ) -> Result<(), WorkspaceError> {
        self.update_one(
            attempt_id,
            "UPDATE attempts SET pid = ?2, pid_started = ?3 WHERE id = ?1",
            params![attempt_id, pid, started],
        )
    }

    pub fn set_checkout(&self, attempt_id: &str, checkout: &str) -> Result<(), WorkspaceError> {
        self.update_one(
            attempt_id,
            "UPDATE attempts SET checkout = ?2 WHERE id = ?1",
            params![attempt_id, checkout],
        )
    }

    /// Report how an attempt ended. The first report counts: it returns the
    /// slots and settles the job, or queues it again when the outcome is worth
    /// another try. `false` when the attempt already had an outcome.
    pub fn finish_attempt(
        &mut self,
        attempt_id: &str,
        outcome: Outcome,
        detail: &str,
        record: Option<&str>,
        now: i64,
    ) -> Result<bool, WorkspaceError> {
        let tx = self.queue_tx()?;
        // A canceled job stays canceled whatever its process still says.
        let asked: Option<bool> = tx
            .query_row(
                "SELECT cancel FROM jobs JOIN attempts ON attempts.job_id = jobs.id WHERE attempts.id = ?1",
                [attempt_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let outcome = match asked {
            Some(true) if outcome != Outcome::Passed => Outcome::Canceled,
            _ => outcome,
        };
        let first = tx
            .execute(
                "UPDATE attempts SET outcome = ?2, detail = ?3, record = ?4, finished_at = ?5
                 WHERE id = ?1 AND outcome IS NULL",
                params![attempt_id, name_of(outcome), detail, record, now],
            )
            .map_err(db_err)?
            == 1;
        if !first {
            return Ok(false);
        }
        tx.execute("DELETE FROM reservations WHERE id = ?1", [attempt_id])
            .map_err(db_err)?;
        let job_id: String = tx
            .query_row(
                "SELECT job_id FROM attempts WHERE id = ?1",
                [attempt_id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let job = one(&tx, &job_id)?;
        if job.latest().is_some_and(|a| a.id == attempt_id) {
            let tries = job
                .attempts
                .iter()
                .rev()
                .take_while(|a| {
                    a.outcome.is_some_and(Outcome::is_retryable) && a.queued_at >= job.submitted_at
                })
                .count() as u32;
            let again = outcome.is_retryable() && !job.cancel && tries <= job.work.retries;
            let state = match outcome {
                _ if again => JobState::Queued,
                Outcome::Canceled => JobState::Canceled,
                _ => JobState::Done,
            };
            tx.execute(
                "UPDATE jobs SET state = ?2, outcome = ?3, finished_at = ?4 WHERE id = ?1",
                params![
                    job_id,
                    name_of(state),
                    (!again).then(|| name_of(outcome)),
                    (!again).then_some(now)
                ],
            )
            .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(true)
    }

    /// Ask to cancel a job. One that has not started is canceled at once; for
    /// a running one the caller ends the process and then reports it.
    pub fn request_cancel(&mut self, id: &str, now: i64) -> Result<Job, WorkspaceError> {
        let tx = self.queue_tx()?;
        let job = one(&tx, id)?;
        if job.outcome == Some(Outcome::Passed) {
            return Err(WorkspaceError::InvalidState(format!(
                "job {id} has passed already"
            )));
        }
        tx.execute(
            "UPDATE jobs SET cancel = 1,
                 state = CASE state WHEN 'running' THEN state ELSE 'canceled' END,
                 outcome = CASE state WHEN 'running' THEN outcome ELSE 'canceled' END,
                 finished_at = CASE state WHEN 'queued' THEN ?2 ELSE finished_at END
             WHERE id = ?1",
            params![id, now],
        )
        .map_err(db_err)?;
        let job = one(&tx, id)?;
        tx.commit().map_err(db_err)?;
        Ok(job)
    }

    /// Queue a finished or canceled job again, with its retries renewed.
    pub fn retry(&mut self, id: &str, now: i64) -> Result<Job, WorkspaceError> {
        let tx = self.queue_tx()?;
        let job = one(&tx, id)?;
        if matches!(job.state, JobState::Queued | JobState::Running) {
            return Err(WorkspaceError::InvalidState(format!(
                "job {id} is not finished"
            )));
        }
        // The caller wants an execution, not an earlier result.
        tx.execute(
            "UPDATE jobs SET state = 'queued', outcome = NULL, finished_at = NULL, cancel = 0, note = NULL, no_reuse = 1, submitted_at = ?2 WHERE id = ?1",
            params![id, now],
        )
        .map_err(db_err)?;
        let job = one(&tx, id)?;
        tx.commit().map_err(db_err)?;
        Ok(job)
    }

    /// Machines as the planner sees them.
    pub fn machines(&self) -> Result<Vec<Machine>, WorkspaceError> {
        load(&self.conn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::tests::{host, registry, NOW};

    fn work(run: &str, commit: &str, slots: u32) -> Work {
        Work {
            workspace_id: "WA".into(),
            project: "a".into(),
            git_dir: "/a/.git".into(),
            path_env: String::new(),
            issue_key: "A-1".into(),
            product: "p".into(),
            run_id: run.into(),
            stage: "verify".into(),
            check: "unit".into(),
            commit: commit.into(),
            base_sha: String::new(),
            fingerprint: "f".into(),
            binding: "{}".into(),
            needs: Needs {
                slots,
                ..Default::default()
            },
            shareable: false,
            no_reuse: false,
            retries: 1,
            timeout_secs: None,
        }
    }

    fn queue(slots: u32) -> (std::path::PathBuf, Registry) {
        let (home, mut r) = registry();
        r.register(&host("a"), None, "M1", NOW).unwrap();
        r.link("M1", "WA", "A", NOW).unwrap();
        r.configure("M1", Some(slots), None, None).unwrap();
        (home, r)
    }

    fn used(r: &Registry) -> u32 {
        r.list().unwrap()[0].used_slots()
    }

    fn begin(r: &mut Registry, job: &str, attempt: &str) -> Attempt {
        r.begin_attempt(job, attempt, NOW).unwrap().unwrap()
    }

    /// `(job, starts now)` in planning order.
    fn starts(r: &Registry, now: i64) -> Vec<(String, bool)> {
        plan(&r.open_jobs().unwrap(), &r.machines().unwrap(), now)
            .into_iter()
            .map(|(id, waits)| (id, waits.is_empty()))
            .collect()
    }

    /// `cli-ux/queue#SubmitCheck/one_job`.
    #[test]
    fn submitting_again_is_the_same_job() {
        let (_h, mut r) = queue(1);
        let first = r.submit(&work("R1", "c1", 1), "J1", NOW).unwrap();
        assert_eq!(
            r.submit(&work("R1", "c1", 1), "J2", NOW + 9).unwrap(),
            first
        );
        begin(&mut r, "J1", "T1");
        let again = r.submit(&work("R1", "c1", 1), "J3", NOW).unwrap();
        assert_eq!((&*again.id, again.state), ("J1", JobState::Running));
        assert_eq!(used(&r), 1);
        r.finish_attempt("T1", Outcome::Failed, "", None, NOW)
            .unwrap();
        let done = r.submit(&work("R1", "c1", 1), "J4", NOW).unwrap();
        assert_eq!((&*done.id, done.outcome), ("J1", Some(Outcome::Failed)));
    }

    #[test]
    fn a_new_commit_cancels_what_has_not_started() {
        let (_h, mut r) = queue(4);
        r.submit(&work("R1", "c1", 1), "J1", NOW).unwrap();
        begin(&mut r, "J1", "T1");
        r.submit(&work("R1", "c2", 1), "J2", NOW).unwrap();
        r.submit(&work("R2", "c2", 1), "J9", NOW).unwrap();
        r.submit(&work("R1", "c3", 1), "J3", NOW).unwrap();
        let state = |id: &str| r.job(id).unwrap().state;
        assert_eq!(state("J1"), JobState::Running, "already running");
        assert_eq!(state("J2"), JobState::Canceled);
        assert_eq!(state("J9"), JobState::Queued, "another run");
        assert_eq!(state("J3"), JobState::Queued);
        // Going back to the old commit takes the job up again.
        let mut r = r;
        let back = r.submit(&work("R1", "c2", 1), "J5", NOW).unwrap();
        assert_eq!(
            (&*back.id, back.state, back.cancel),
            ("J2", JobState::Queued, false)
        );
    }

    /// `cli-ux/queue#FinishAttempt`: written once, and only by the latest.
    #[test]
    fn late_and_repeated_reports_change_nothing() {
        let (_h, mut r) = queue(2);
        r.submit(&work("R1", "c1", 2), "J1", NOW).unwrap();
        begin(&mut r, "J1", "T1");
        assert!(r.begin_attempt("J1", "TX", NOW).is_err(), "one at a time");
        assert!(r
            .finish_attempt("T1", Outcome::Interrupted, "", None, NOW)
            .unwrap());
        assert_eq!(used(&r), 0);
        assert_eq!(r.job("J1").unwrap().state, JobState::Queued, "retried");
        begin(&mut r, "J1", "T2");
        // The first process was only out of sight and reports now.
        assert!(!r
            .finish_attempt("T1", Outcome::Passed, "", Some("{}"), NOW)
            .unwrap());
        let job = r.job("J1").unwrap();
        assert_eq!((job.state, job.outcome), (JobState::Running, None));
        assert_eq!(used(&r), 2, "the second attempt keeps its slots");
        assert!(r
            .finish_attempt("T2", Outcome::Failed, "", None, NOW)
            .unwrap());
        assert!(!r
            .finish_attempt("T2", Outcome::Passed, "", None, NOW)
            .unwrap());
        let job = r.job("J1").unwrap();
        assert_eq!(
            (job.state, job.outcome),
            (JobState::Done, Some(Outcome::Failed))
        );
        assert_eq!(used(&r), 0);
    }

    #[test]
    fn only_environment_failures_and_interruptions_are_retried_and_not_forever() {
        for (outcome, attempts) in [
            (Outcome::Environment, 2),
            (Outcome::Interrupted, 2),
            (Outcome::Failed, 1),
            (Outcome::TimedOut, 1),
        ] {
            let (_h, mut r) = queue(1);
            r.submit(&work("R1", "c1", 1), "J1", NOW).unwrap();
            for n in 1..=attempts {
                begin(&mut r, "J1", &format!("T{n}"));
                r.finish_attempt(&format!("T{n}"), outcome, "", None, NOW)
                    .unwrap();
            }
            let job = r.job("J1").unwrap();
            assert_eq!(job.state, JobState::Done, "{outcome:?}");
            assert_eq!(job.outcome, Some(outcome));
            // Asked for by hand, it gets its retries back.
            r.retry("J1", NOW + 1).unwrap();
            begin(&mut r, "J1", "T9");
            r.finish_attempt("T9", outcome, "", None, NOW + 1).unwrap();
            let expected = if attempts == 2 {
                JobState::Queued
            } else {
                JobState::Done
            };
            assert_eq!(r.job("J1").unwrap().state, expected, "{outcome:?}");
        }
    }

    /// `cli-ux/queue#CancelJob`.
    #[test]
    fn canceling_frees_the_slots_and_is_not_retried() {
        let (_h, mut r) = queue(1);
        r.submit(&work("R1", "c1", 1), "J1", NOW).unwrap();
        assert_eq!(
            r.request_cancel("J1", NOW).unwrap().state,
            JobState::Canceled
        );
        assert!(r.begin_attempt("J1", "T0", NOW).is_err());

        r.submit(&work("R2", "c1", 1), "J2", NOW).unwrap();
        begin(&mut r, "J2", "T1");
        assert_eq!(
            r.request_cancel("J2", NOW).unwrap().state,
            JobState::Running
        );
        assert_eq!(used(&r), 1, "held until the process is gone");
        // The reconciler sees the process gone before the canceler reports.
        r.finish_attempt("T1", Outcome::Interrupted, "", None, NOW)
            .unwrap();
        let job = r.job("J2").unwrap();
        assert_eq!(
            (job.state, job.outcome),
            (JobState::Canceled, Some(Outcome::Canceled))
        );
        assert_eq!(used(&r), 0);
        assert!(r.request_cancel("J2", NOW).is_ok());
    }

    #[test]
    fn two_projects_take_turns_on_the_heavy_slot_and_light_work_goes_beside_it() {
        let (_h, mut r) = queue(4);
        r.link("M1", "WB", "B", NOW).unwrap();
        let of_b = |mut w: Work| {
            w.workspace_id = "WB".into();
            w
        };
        r.submit(&work("R1", "c1", 3), "J1", NOW).unwrap();
        r.submit(&of_b(work("R2", "c1", 3)), "J2", NOW + 1).unwrap();
        r.submit(&of_b(work("R3", "c1", 1)), "J3", NOW + 2).unwrap();
        let s = |id: &str, b: bool| (id.to_string(), b);
        assert_eq!(
            starts(&r, NOW + 2),
            [s("J1", true), s("J2", false), s("J3", true)]
        );
        begin(&mut r, "J1", "T1");
        begin(&mut r, "J3", "T3");
        assert_eq!(starts(&r, NOW + 2), [s("J2", false)]);
        r.finish_attempt("T1", Outcome::Passed, "", None, NOW + 9)
            .unwrap();
        assert_eq!(starts(&r, NOW + 9), [s("J2", true)]);
    }

    #[test]
    fn an_old_heavy_job_is_not_overtaken_for_ever() {
        let (_h, mut r) = queue(4);
        r.submit(&work("R0", "c1", 1), "J0", NOW).unwrap();
        begin(&mut r, "J0", "T0");
        r.submit(&work("R1", "c1", 4), "J1", NOW).unwrap();
        let later = NOW + OVERTAKE_LIMIT_SECS;
        r.observe(&host("a"), later).unwrap();
        r.submit(&work("R2", "c1", 1), "J2", later - 1).unwrap();
        r.observe(&host("a"), later - 1).unwrap();
        assert_eq!(
            starts(&r, later - 1),
            [("J1".to_string(), false), ("J2".into(), true)]
        );
        let decided = plan(&r.open_jobs().unwrap(), &r.machines().unwrap(), later);
        assert_eq!(
            decided[1].1,
            [Wait::KeptFor {
                machine: "a.local".into(),
                job: "J1".into()
            }]
        );
    }

    #[test]
    fn the_same_check_is_not_run_twice_side_by_side() {
        let (_h, mut r) = queue(4);
        let shared = |run: &str| Work {
            shareable: true,
            ..work(run, "c1", 1)
        };
        r.submit(&shared("R1"), "J1", NOW).unwrap();
        r.submit(&shared("R2"), "J2", NOW + 1).unwrap();
        let forced = Work {
            no_reuse: true,
            ..shared("R3")
        };
        r.submit(&forced, "J3", NOW + 2).unwrap();
        let expect = |id: &str, b: bool| (id.to_string(), b);
        assert_eq!(
            starts(&r, NOW + 2),
            [expect("J1", true), expect("J2", false), expect("J3", true)]
        );
        begin(&mut r, "J1", "T1");
        r.finish_attempt("T1", Outcome::Passed, "", None, NOW + 3)
            .unwrap();
        assert_eq!(
            starts(&r, NOW + 3)[0],
            expect("J2", true),
            "looks for J1's result"
        );
    }

    #[test]
    fn reasons_tell_no_machine_from_a_busy_one() {
        let (_h, mut r) = registry();
        r.submit(&work("R1", "c1", 2), "J1", NOW).unwrap();
        let waits = |r: &Registry| {
            plan(&r.open_jobs().unwrap(), &r.machines().unwrap(), NOW)
                .remove(0)
                .1
        };
        assert_eq!(waits(&r), [Wait::NoMachine]);
        r.register(&host("a"), None, "M1", NOW).unwrap();
        assert!(
            waits(&r).iter().all(Wait::is_lasting),
            "not linked, too large"
        );
        r.link("M1", "WA", "A", NOW).unwrap();
        r.configure("M1", Some(2), None, None).unwrap();
        r.submit(&work("R0", "c1", 1), "J0", NOW - 1).unwrap();
        begin(&mut r, "J0", "T0");
        assert!(waits(&r).iter().all(|w| !w.is_lasting()), "busy");
    }
}
