//! `queue.intent` on the job queue (`storage::queue`, `cli_ux::queue`).

use cli_ux::gate::CheckRecord;
use storage::machines::Registry;
use storage::queue::{Job as Record, JobState, Outcome as Ending, Work};
use storage::resources::Needs;
use storage::time::unix_now;

use crate::machine::host;
use crate::{Dir, Outcome, Rejected};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    NotStarted,
    Running,
    Passed,
    Failed,
    Interrupted,
    Canceled,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub records: i64,
    pub attempts: i64,
    pub state: State,
    pub canceled: bool,
    pub slots_held: i64,
    pub cost: i64,
}

#[derive(Debug, Clone)]
pub struct Attempt {
    pub is_latest: bool,
    pub has_outcome: bool,
    pub process_alive: bool,
}

#[derive(Debug, Clone)]
pub struct Proof {
    pub job_passed: bool,
    pub same_commit: bool,
    pub same_configuration: bool,
    pub worktree_clean: bool,
    pub accepted: bool,
}

fn work(commit: &str, fingerprint: &str, slots: u32) -> Work {
    Work {
        workspace_id: "W1".into(),
        project: "p".into(),
        git_dir: "/nowhere".into(),
        path_env: String::new(),
        issue_key: "P-1".into(),
        product: "p".into(),
        run_id: "R1".into(),
        stage: "verify".into(),
        check: "accept".into(),
        commit: commit.into(),
        base_sha: String::new(),
        fingerprint: fingerprint.into(),
        binding: "{}".into(),
        needs: Needs {
            slots,
            ..Default::default()
        },
        shareable: false,
        no_reuse: false,
        retries: 9,
        timeout_secs: None,
    }
}

struct World {
    _home: Dir,
    registry: Registry,
    now: i64,
}

const JOB: &str = "J1";

impl World {
    fn empty() -> Self {
        let home = Dir::new("queue");
        let mut registry = Registry::open(&home.0).expect("registry");
        let now = unix_now();
        registry
            .register(&host(), None, "M1", now)
            .expect("register");
        registry.link("M1", "W1", "p", now).expect("link");
        registry
            .configure("M1", Some(u32::MAX), None, None)
            .expect("configure");
        Self {
            _home: home,
            registry,
            now,
        }
    }

    fn begin(&mut self, attempt: &str) {
        self.registry
            .begin_attempt(JOB, attempt, self.now)
            .expect("begin")
            .expect("slots");
    }

    fn end(&mut self, attempt: &str, how: Ending) -> bool {
        self.registry
            .finish_attempt(attempt, how, "", None, self.now)
            .expect("finish")
    }

    /// The job of `j`; none when it says there is none.
    fn new(j: &Job) -> Self {
        let mut w = Self::empty();
        if j.records != 1 {
            return w;
        }
        let cost = u32::try_from(j.cost.max(1)).expect("cost");
        w.registry
            .submit(&work("c1", "f1", cost), JOB, w.now)
            .expect("submit");
        // Only a job under way holds slots.
        let state = if j.slots_held > 0 {
            State::Running
        } else {
            j.state
        };
        if state != State::NotStarted && state != State::Canceled {
            w.begin("T1");
        }
        match state {
            State::NotStarted | State::Running => {}
            State::Passed => assert!(w.end("T1", Ending::Passed)),
            State::Failed => assert!(w.end("T1", Ending::Failed)),
            State::Interrupted => assert!(w.end("T1", Ending::Interrupted)),
            State::Canceled => {
                w.registry.request_cancel(JOB, w.now).expect("cancel");
            }
        }
        if j.canceled && !matches!(state, State::Passed | State::Canceled) {
            w.registry.request_cancel(JOB, w.now).expect("cancel");
        }
        w
    }

    fn job(&self) -> Option<Record> {
        self.registry.job(JOB).ok()
    }

    fn held(&self) -> i64 {
        i64::from(self.registry.list().expect("list")[0].used_slots())
    }

    fn state(&self) -> State {
        let job = self.job().expect("job");
        match (job.state, job.latest().and_then(|a| a.outcome)) {
            (JobState::Canceled, _) => State::Canceled,
            (JobState::Running, _) => State::Running,
            (_, None) => State::NotStarted,
            (_, Some(Ending::Passed)) => State::Passed,
            (_, Some(Ending::Interrupted)) => State::Interrupted,
            (_, Some(Ending::Canceled)) => State::Canceled,
            _ => State::Failed,
        }
    }
}

/// A record of a check about to run in a worktree like that of `p`.
fn record(p: &Proof) -> CheckRecord {
    serde_json::from_value(serde_json::json!({
        "stage": "verify", "check": "accept", "status": "", "detail": "",
        "started_at": 0, "finished_at": 0, "commit": "c1", "dirty": !p.worktree_clean,
    }))
    .expect("record")
}

pub fn submit(j: &mut Job, p: &Proof) -> Outcome {
    if cli_ux::queue::needs_commit(&record(p)).is_some() {
        return Err(Rejected);
    }
    let mut w = World::empty();
    let count = |w: &World| w.registry.open_jobs().map(|jobs| jobs.len() as i64);
    for i in 0..j.records.clamp(0, 3) {
        w.registry
            .submit(&work("c1", "f1", 1), &format!("J{}", i + 1), w.now)?;
    }
    // The registry keeps one job for the same work; it did not take the others.
    if count(&w)? != j.records {
        return Err(Rejected);
    }
    w.registry.submit(&work("c1", "f1", 1), "new", w.now)?;
    j.records = count(&w)?;
    Ok(())
}

pub fn start(j: &mut Job) -> Outcome {
    let mut w = World::new(j);
    let cost = u32::try_from(j.cost)?;
    if cost == 0 {
        // A task that takes nothing cannot be written down in the first place.
        serde_json::from_value::<Needs>(serde_json::json!({ "slots": cost }))?;
    }
    let before = w.job().map_or(0, |job| job.attempts.len());
    if matches!(j.state, State::Failed | State::Canceled) && !j.canceled {
        // It has ended; being wanted, it is queued again first.
        w.registry.retry(JOB, w.now)?;
    }
    w.registry
        .begin_attempt(JOB, "next", w.now)?
        .map_err(|_| Rejected)?;
    let after = w.job().expect("job").attempts.len();
    j.attempts += (after - before) as i64;
    j.state = w.state();
    j.slots_held = w.held();
    Ok(())
}

/// The state of `j`, with an attempt as `a` describes it: `(world, attempt)`.
fn with_attempt(j: &Job, a: &Attempt) -> (World, &'static str) {
    let mut present = j.clone();
    present.records = 1;
    present.canceled = false;
    present.state = if a.has_outcome && j.state == State::Running {
        State::Interrupted
    } else {
        j.state
    };
    present.slots_held = 0;
    let mut w = World::new(&present);
    if a.is_latest {
        return (w, "T1");
    }
    // A second attempt makes the first one a former one.
    if w.state() == State::Running {
        w.end("T1", Ending::Interrupted);
    }
    if w.state() == State::Interrupted {
        w.begin("T2");
    }
    (w, "T1")
}

pub fn finish(j: &mut Job, a: &mut Attempt, passed: bool) -> Outcome {
    let (mut w, attempt) = with_attempt(j, a);
    let how = if passed {
        Ending::Passed
    } else {
        Ending::Failed
    };
    if !w.end(attempt, how) {
        return Err(Rejected);
    }
    j.state = w.state();
    j.slots_held = w.held();
    let job = w.job().expect("job");
    a.has_outcome = job
        .attempts
        .iter()
        .any(|t| t.id == attempt && t.outcome.is_some());
    Ok(())
}

pub fn reconcile(j: &mut Job, a: &mut Attempt) -> Outcome {
    let (mut w, attempt) = with_attempt(j, a);
    // This process for one that is there; a pid no system gives for one gone.
    let (pid, started) = if a.process_alive {
        let me = std::process::id();
        (me, cli_ux::process::started_at(me).expect("our own start"))
    } else {
        (i32::MAX as u32, "long ago".into())
    };
    let job = w.job().expect("job");
    if let Some(open) = job.latest().filter(|t| t.outcome.is_none()) {
        w.registry.set_process(&open.id, pid, &started)?;
    }
    let outcome = |w: &World| -> Option<Ending> {
        let job = w.job()?;
        let of = job.attempts.iter().find(|t| t.id == attempt)?;
        of.outcome
    };
    let before = outcome(&w);
    cli_ux::queue::reconcile(&mut w.registry, "M1")?;
    let after = outcome(&w);
    if after == before {
        return Err(Rejected);
    }
    j.state = w.state();
    j.slots_held = w.held();
    a.has_outcome = after.is_some();
    Ok(())
}

pub fn cancel(j: &mut Job) -> Outcome {
    let mut w = World::new(j);
    let job = w.registry.request_cancel(JOB, w.now)?;
    if job.state == JobState::Running {
        // The scheduler ends the process and reports that it is gone.
        let id = job.latest().expect("attempt").id.clone();
        w.end(&id, Ending::Interrupted);
    }
    j.canceled = w.job().expect("job").cancel;
    j.state = w.state();
    j.slots_held = w.held();
    Ok(())
}

pub fn prove(p: &mut Proof) -> Outcome {
    let mut w = World::empty();
    w.registry.submit(&work("c1", "f1", 1), JOB, w.now)?;
    w.begin("T1");
    w.end(
        "T1",
        if p.job_passed {
            Ending::Passed
        } else {
            Ending::Failed
        },
    );
    if cli_ux::queue::needs_commit(&record(p)).is_some() {
        return Err(Rejected);
    }
    let commit = if p.same_commit { "c1" } else { "c2" };
    let fingerprint = if p.same_configuration { "f1" } else { "f2" };
    // What `stage complete` looks up for the work it needs.
    let found = w.registry.job_for(&work(commit, fingerprint, 1))?;
    match found {
        Some(job) if job.outcome == Some(Ending::Passed) => {
            p.accepted = true;
            Ok(())
        }
        _ => Err(Rejected),
    }
}
