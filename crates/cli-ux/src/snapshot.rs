//! `popsicle machine snapshot` (PDR-037): what this machine says of itself to
//! someone who looks at it over SSH.
//!
//! One question on stdin, one answer on stdout. The answer is read from the
//! registry without writing anything, speaks of this machine only, and gives
//! details only for the projects the question names. Both ends use these types,
//! so nothing else travels.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use storage::machines::{view_key, Host, Machine, Registry};
use storage::queue::{plan, Job, JobState, Wait};
use storage::time::unix_now;
use storage::WorkspaceError;

/// Raised when an older reader would misunderstand an answer.
pub const PROTOCOL: u32 = 1;
/// How many finished jobs an answer lists.
const FINISHED: usize = 10;
/// What takes the place of names that are not the reader's business.
const SOMEONE_ELSE: [&str; 3] = ["a", "task", "of another project"];
const LONGEST_TEXT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub protocol: u32,
    /// The projects the reader has; of others it learns only how many jobs.
    #[serde(default)]
    pub workspaces: Vec<String>,
}

/// Why there is no machine in an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoAnswer {
    /// The two ends speak different protocols.
    Protocol,
    NotRegistered,
    /// The registry belongs to another version of popsicle than the one asked.
    OtherFormat,
    Unreadable,
}

/// Times are Unix seconds of the machine that answers, sizes bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub protocol: u32,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<NoAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<Seen>,
    #[serde(default)]
    pub jobs: Vec<SeenJob>,
    /// Finished jobs that are not listed.
    #[serde(default)]
    pub more: usize,
    /// Open jobs without details: of projects the reader does not have.
    #[serde(default)]
    pub others: Others,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub host: String,
    pub id: String,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub cpus: Option<u32>,
    pub memory_total: Option<u64>,
    pub memory_available: Option<u64>,
    /// Of the volume with popsicle's own files. Where projects work is not known.
    pub disk_total: Option<u64>,
    pub disk_available: Option<u64>,
    pub slots: u32,
    pub slots_used: u32,
    pub acceptance: String,
    pub acceptance_reason: Option<String>,
    /// The reader's projects that may use the machine.
    #[serde(default)]
    pub linked: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Others {
    pub queued: usize,
    pub running: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenJob {
    pub id: String,
    pub workspace_id: String,
    pub project: String,
    pub issue_key: String,
    pub stage: String,
    pub check: String,
    /// Its first ten characters.
    pub commit: String,
    pub state: JobState,
    pub outcome: Option<storage::queue::Outcome>,
    pub submitted_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// How long it waited, or has been waiting.
    pub queued_secs: i64,
    pub run_secs: Option<i64>,
    pub attempt: Option<u32>,
    /// Noted as running, but its process is not there any more.
    #[serde(default)]
    pub process_gone: bool,
    #[serde(default)]
    pub waits: Vec<SeenWait>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenWait {
    pub message: String,
    pub reasons: Vec<SeenReason>,
    /// Waiting does not help.
    pub lasting: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenReason {
    pub code: String,
    pub args: Value,
}

impl Answer {
    fn without(problem: NoAnswer) -> Self {
        Self {
            protocol: PROTOCOL,
            version: env!("CARGO_PKG_VERSION").into(),
            problem: Some(problem),
            machine: None,
            jobs: Vec::new(),
            more: 0,
            others: Others::default(),
        }
    }

    /// Keep the details of `workspaces` only, and what is safe to show: the
    /// other end is not trusted to have left the rest out, or to send plain text.
    /// `workspaces` is what the reader wants to see, not a permission.
    pub fn cleaned(mut self, workspaces: &[String]) -> Self {
        let plain = |t: &mut String| {
            *t = t
                .chars()
                .filter(|c| !c.is_control())
                .take(LONGEST_TEXT)
                .collect();
        };
        plain(&mut self.version);
        if let Some(m) = &mut self.machine {
            for t in [
                &mut m.host,
                &mut m.id,
                &mut m.name,
                &mut m.os,
                &mut m.arch,
                &mut m.acceptance,
            ] {
                plain(t);
            }
            m.acceptance_reason.iter_mut().for_each(plain);
            m.linked.retain(|w| workspaces.contains(w));
        }
        self.hide_others(workspaces);
        for j in &mut self.jobs {
            for t in [
                &mut j.id,
                &mut j.project,
                &mut j.issue_key,
                &mut j.stage,
                &mut j.check,
                &mut j.commit,
            ] {
                plain(t);
            }
            for w in &mut j.waits {
                plain(&mut w.message);
                for r in &mut w.reasons {
                    plain(&mut r.code);
                    r.args = plain_args(&r.args, &plain);
                }
            }
        }
        self
    }

    /// `cli-ux/ssh-view#ShowKeptJobs`: jobs of projects that are not in
    /// `workspaces` lose their details and are counted instead, so the sum
    /// stays what it was.
    fn hide_others(&mut self, workspaces: &[String]) {
        let (shown, hidden): (Vec<SeenJob>, Vec<SeenJob>) = std::mem::take(&mut self.jobs)
            .into_iter()
            .partition(|j| workspaces.contains(&j.workspace_id));
        self.jobs = shown;
        for job in &hidden {
            let count = match job.state {
                JobState::Queued => &mut self.others.queued,
                JobState::Running => &mut self.others.running,
                JobState::Done | JobState::Canceled => &mut self.more,
            };
            *count = count.saturating_add(1);
        }
        // What a job left here waits for may be one of them.
        let names: Vec<String> = hidden
            .iter()
            .flat_map(|j| {
                let holder = format!("{} {} {}", j.project, j.issue_key, j.check);
                [holder, j.id.clone()]
            })
            .filter(|name| !name.trim().is_empty())
            .collect();
        for wait in self.jobs.iter_mut().flat_map(|j| &mut j.waits) {
            let args = wait.reasons.iter_mut();
            for arg in args
                .filter_map(|r| r.args.as_object_mut())
                .flat_map(Map::values_mut)
            {
                if let Some(name) = names.iter().find(|n| *arg == n.as_str()) {
                    wait.message = wait.message.replace(name, &SOMEONE_ELSE.join(" "));
                    *arg = SOMEONE_ELSE.join(" ").into();
                }
            }
        }
    }
}

/// Numbers, texts and lists of texts; nothing else belongs in a reason.
fn plain_args(args: &Value, plain: &impl Fn(&mut String)) -> Value {
    let text = |v: &Value| {
        let mut t = v.as_str()?.to_string();
        plain(&mut t);
        Some(t)
    };
    let mut out = Map::new();
    for (key, value) in args.as_object().into_iter().flatten() {
        let kept = match value {
            Value::Number(_) => Some(value.clone()),
            Value::String(_) => text(value).map(Value::from),
            Value::Array(list) => Some(json!(list.iter().filter_map(text).collect::<Vec<_>>())),
            _ => None,
        };
        if let Some(v) = kept {
            out.insert(key.clone(), v);
        }
    }
    Value::Object(out)
}

/// `cli-ux/ssh-view#AnswerSnapshot`: what `question` is told, from the registry
/// in `home`. Changes nothing there.
pub fn answer(home: &Path, question: &Question) -> Answer {
    if question.protocol != PROTOCOL {
        return Answer::without(NoAnswer::Protocol);
    }
    match look(home, question) {
        Ok(Some(answer)) => answer,
        Ok(None) => Answer::without(NoAnswer::NotRegistered),
        Err(WorkspaceError::InvalidState(_)) => Answer::without(NoAnswer::OtherFormat),
        Err(_) => Answer::without(NoAnswer::Unreadable),
    }
}

fn look(home: &Path, question: &Question) -> Result<Option<Answer>, WorkspaceError> {
    let Some(registry) = Registry::open_read_only(home)? else {
        return Ok(None);
    };
    let Some(host) = Host::observed(home)? else {
        return Ok(None);
    };
    let now = unix_now();
    let mut machines = registry.list()?;
    let Some(me) = machines.iter_mut().find(|m| m.host_key == host.key) else {
        return Ok(None);
    };
    // It is here, answering; the registry may not have heard of it for a while.
    (me.last_seen_at, me.observed_at) = (now, now);
    (me.memory_available, me.disk_available) = (host.memory_available, host.disk_available);
    let me = me.clone();

    let mine = |workspace_id: &str| question.workspaces.iter().any(|w| w == workspace_id);
    let mut open = registry.open_jobs()?;
    let (jobs, others) = share(&open, mine);
    let waits = waits(&mut open, &mut machines, mine, now);
    let mut jobs: Vec<SeenJob> = jobs
        .into_iter()
        .map(|j| {
            let waits = waits.iter().find(|(id, _)| *id == j.id);
            seen_job(&j, waits.map_or(&[], |(_, w)| w.as_slice()), now)
        })
        .collect();
    let (finished, all) = registry.finished_of(&question.workspaces, FINISHED)?;
    jobs.extend(finished.iter().map(|j| seen_job(j, &[], now)));
    Ok(Some(Answer {
        problem: None,
        machine: Some(seen(&me, &host, mine)),
        jobs,
        more: all.saturating_sub(finished.len()),
        others,
        ..Answer::without(NoAnswer::NotRegistered)
    }))
}

/// `cli-ux/ssh-view#ShareJobs`: the open jobs of the reader's projects, and how
/// many others there are.
pub fn share(open: &[Job], mine: impl Fn(&str) -> bool) -> (Vec<Job>, Others) {
    let (jobs, rest): (Vec<Job>, Vec<Job>) = open
        .iter()
        .cloned()
        .partition(|j| mine(&j.work.workspace_id));
    let running = rest.iter().filter(|j| j.state == JobState::Running).count();
    let others = Others {
        queued: rest.len() - running,
        running,
    };
    (jobs, others)
}

/// What the reader's queued jobs wait for. The plan is made with every job;
/// those of other projects lose their names first.
fn waits(
    open: &mut [Job],
    machines: &mut [Machine],
    mine: impl Fn(&str) -> bool,
    now: i64,
) -> Vec<(String, Vec<Wait>)> {
    for job in open.iter_mut().filter(|j| !mine(&j.work.workspace_id)) {
        job.id = SOMEONE_ELSE.join(" ");
        [job.work.project, job.work.issue_key, job.work.check] = SOMEONE_ELSE.map(str::to_string);
    }
    for held in machines.iter_mut().flat_map(|m| &mut m.reservations) {
        if !mine(&held.workspace_id) {
            held.holder = SOMEONE_ELSE.join(" ");
        }
    }
    plan(open, machines, now)
}

fn seen(m: &Machine, host: &Host, mine: impl Fn(&str) -> bool) -> Seen {
    Seen {
        host: view_key(&host.key),
        id: m.id.clone(),
        name: m.name.clone(),
        os: m.os.clone(),
        arch: m.arch.clone(),
        cpus: host.cpus.or(m.cpus),
        memory_total: host.memory_total.or(m.memory_total),
        memory_available: m.memory_available,
        disk_total: host.disk_total.or(m.disk_total),
        disk_available: m.disk_available,
        slots: m.slots,
        slots_used: m.used_slots(),
        acceptance: m.acceptance.as_str().into(),
        acceptance_reason: m.acceptance_reason.clone(),
        linked: m
            .projects
            .iter()
            .filter(|p| mine(&p.workspace_id))
            .map(|p| p.workspace_id.clone())
            .collect(),
    }
}

fn seen_job(job: &Job, waits: &[Wait], now: i64) -> SeenJob {
    let (w, last) = (&job.work, job.latest());
    let queued = job.state == JobState::Queued;
    // Waiting for its next attempt it has none under way.
    let last = last.filter(|_| !queued);
    SeenJob {
        id: job.id.clone(),
        workspace_id: w.workspace_id.clone(),
        project: w.project.clone(),
        issue_key: w.issue_key.clone(),
        stage: w.stage.clone(),
        check: w.check.clone(),
        commit: w.commit.chars().take(10).collect(),
        state: job.state,
        outcome: job.outcome,
        submitted_at: job.submitted_at,
        started_at: last.map(|a| a.started_at),
        finished_at: job.finished_at,
        queued_secs: last.map_or_else(
            || job.finished_at.unwrap_or(now) - job.queued_since(),
            |a| a.started_at - a.queued_at,
        ),
        run_secs: last.map(|a| a.finished_at.unwrap_or(now) - a.started_at),
        attempt: last.map(|a| a.number),
        process_gone: job.state == JobState::Running
            && last.is_some_and(|a| crate::queue::is_gone(a, now)),
        waits: waits
            .iter()
            .map(|w| SeenWait {
                message: w.message(),
                reasons: crate::reason::of_wait(w)
                    .into_iter()
                    .map(|r| SeenReason {
                        code: r.code.into(),
                        args: r.args,
                    })
                    .collect(),
                lasting: w.is_lasting(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer_with(job: Value) -> Answer {
        serde_json::from_value(json!({
            "protocol": PROTOCOL, "version": "1", "jobs": [job],
            "machine": {
                "host": "h", "id": "m", "name": "b\u{1b}[31mox\n", "os": "linux", "arch": "arm64",
                "slots": 1, "slots_used": 0, "acceptance": "accepting", "linked": ["W1", "W2"],
            },
        }))
        .unwrap()
    }

    fn job(workspace_id: &str) -> Value {
        json!({
            "id": "J", "workspace_id": workspace_id, "project": "p", "issue_key": "P-1",
            "stage": "s", "check": "c", "commit": "c1", "state": "queued", "submitted_at": 0,
            "queued_secs": 0, "secret": "left out",
            "waits": [{"message": "m", "lasting": false, "reasons": [
                {"code": "slots_full", "args": {"needs": 2, "tools": ["a\tb"], "deep": {"x": 1}}},
            ]}],
        })
    }

    /// The other end may be anything that answers to the alias.
    #[test]
    fn an_answer_is_cut_down_to_what_was_asked_and_can_be_printed() {
        let mine = ["W1".to_string()];
        let a = answer_with(job("W1")).cleaned(&mine);
        let m = a.machine.as_ref().unwrap();
        assert_eq!((&*m.name, &m.linked), ("b[31mox", &vec!["W1".to_string()]));
        assert_eq!(
            a.jobs[0].waits[0].reasons[0].args,
            json!({"needs": 2, "tools": ["ab"]})
        );
        assert!(!json!(a).to_string().contains("left out"));
        assert!(answer_with(job("W2")).cleaned(&mine).jobs.is_empty());
    }

    /// The registry of a machine that was switched off still says "running".
    #[test]
    fn a_job_whose_process_is_gone_is_told_from_one_that_runs() {
        let home = crate::test_support::unique_temp_path("snapshot");
        let mut r = Registry::open(&home).unwrap();
        let (host, now) = (Host::current(&home).unwrap(), unix_now());
        r.register(&host, None, "M", now).unwrap();
        r.link("M", "W1", "p", now).unwrap();
        let work = storage::queue::Work {
            workspace_id: "W1".into(),
            project: "p".into(),
            git_dir: "/git".into(),
            path_env: String::new(),
            issue_key: "P-1".into(),
            product: "p".into(),
            run_id: "R".into(),
            stage: "s".into(),
            check: "c".into(),
            commit: "0123456789abcdef".into(),
            base_sha: String::new(),
            fingerprint: String::new(),
            binding: "{}".into(),
            needs: Default::default(),
            shareable: false,
            no_reuse: false,
            retries: 0,
            timeout_secs: None,
        };
        r.submit(&work, "J", now).unwrap();
        r.begin_attempt("J", "T", now).unwrap().unwrap();
        let question = Question {
            protocol: PROTOCOL,
            workspaces: vec!["W1".into()],
        };
        let me = std::process::id();
        for (started, gone) in [
            (crate::process::started_at(me).unwrap(), false),
            ("another time".into(), true),
        ] {
            r.set_process("T", me, &started).unwrap();
            let a = answer(&home, &question);
            let job = &a.jobs[0];
            assert_eq!((job.state, job.process_gone), (JobState::Running, gone));
            assert_eq!(job.commit, "0123456789");
        }
        assert_eq!(r.job("J").unwrap().state, JobState::Running);
        let _ = std::fs::remove_dir_all(&home);
    }
}
