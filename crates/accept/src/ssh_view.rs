//! `ssh-view.intent` on what is kept of SSH machines (`storage::ssh_machines`,
//! `cli_ux::ssh_view`) and on what one answers (`cli_ux::snapshot`). No `ssh`
//! runs here: a reply is what would have come back.

use std::collections::BTreeMap;
use std::path::Path;

use cli_ux::snapshot::{self, Answer, Question};
use cli_ux::ssh_view::{self as view, Part, Problem};
use cli_ux::CliError;
use serde_json::{json, Value};
use storage::machines::{host_key, view_key, Host, Registry};
use storage::queue::Work;
use storage::resources::Needs;
use storage::ssh_machines::{Identity, SshMachine, SshMachines};
use storage::time::unix_now;

use crate::machine::host;
use crate::{served, some_of, Dir, Outcome, Rejected, SetUp};

const MINE: &str = "W1";
const ALIAS: &str = "build";

#[derive(Debug, Clone)]
pub struct Watch {
    pub entries: i64,
    pub plain_alias: bool,
    pub answered: bool,
    pub is_here: bool,
}

#[derive(Debug, Clone)]
pub struct Sight {
    pub identity: i64,
    pub last_success: i64,
    pub jobs: i64,
    pub current: bool,
    pub explained: bool,
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub arrived: bool,
    pub identity: i64,
    pub jobs: i64,
    pub at: i64,
}

#[derive(Debug, Clone)]
pub struct LocalQueue {
    pub records: i64,
    pub jobs: i64,
    pub slots_held: i64,
}

#[derive(Debug, Clone)]
pub struct RemoteHome {
    pub registered: bool,
    pub watching: i64,
    pub changes: i64,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub asked: i64,
    pub spoken: i64,
    pub machines: i64,
}

#[derive(Debug, Clone)]
pub struct JobScope {
    pub mine: i64,
    pub others: i64,
    pub detailed: i64,
    pub counted: i64,
}

#[derive(Debug, Clone)]
pub struct KeptJobs {
    pub detailed: i64,
    pub counted: i64,
    pub hidden: i64,
    pub shown: i64,
    pub summed: i64,
}

/// A refusal with a reason and a next step. Anything else is a test that broke.
fn refused(e: CliError) -> Rejected {
    let known = ["invalid-args", "not-found", "ssh", "lock"];
    assert!(known.contains(&e.category), "the test broke: {e}");
    Rejected
}

fn who(n: i64) -> Identity {
    Identity {
        host: format!("H{n}"),
        machine_id: format!("M{n}"),
    }
}

/// What the machine `who` says with the job number `job` on it. The number
/// stands for what is listed, so that any number will do.
fn says(who: &Identity, job: i64) -> Answer {
    serde_json::from_value(json!({
        "protocol": snapshot::PROTOCOL, "version": "1",
        "machine": {
            "host": who.host, "id": who.machine_id, "name": "box", "os": "linux", "arch": "x86_64",
            "slots": 2, "slots_used": 1, "acceptance": "accepting", "linked": [],
        },
        "jobs": [{
            "id": "J1", "workspace_id": MINE, "project": "p", "issue_key": format!("P{job}"),
            "stage": "verify", "check": "unit", "commit": "c1", "state": "running",
            "submitted_at": 0, "queued_secs": 0, "waits": [],
        }],
    }))
    .set_up()
}

fn scope() -> Vec<String> {
    vec![MINE.into()]
}

fn kept(alias: &str, who: &Identity, at: i64, job: i64) -> SshMachine {
    SshMachine {
        alias: alias.into(),
        identity: who.clone(),
        added_at: at,
        asked_at: at,
        problem: None,
        seen_at: at,
        snapshot: json!(says(who, job)).to_string(),
    }
}

fn timeout() -> Problem {
    Problem::new("timeout", json!({"secs": 8}))
}

/// The machine of `w`, listed `w.entries` times as far as it can be.
fn watching(w: &Watch, home: &Path) -> Result<Identity, Rejected> {
    let mut machine = who(1);
    if w.is_here {
        machine.host = view_key(&host_key(home).set_up());
    }
    let store = SshMachines::open(home).set_up();
    for i in 0..w.entries.clamp(0, 3) {
        store
            .add(&kept(&format!("first-{i}"), &machine, 100, 1))
            .set_up();
    }
    // One machine is listed once; the others were not taken.
    if store.list().set_up().len() as i64 != w.entries {
        return Err(Rejected);
    }
    Ok(machine)
}

fn entries(home: &Path) -> i64 {
    SshMachines::open(home).set_up().list().set_up().len() as i64
}

pub fn add(w: &mut Watch) -> Outcome {
    let home = Dir::new("ssh-add");
    let machine = watching(w, &home.0)?;
    let reply = view::Reply {
        at: 200,
        got: if w.answered {
            Ok(says(&machine, 1))
        } else {
            Err(timeout())
        },
    };
    let alias = if w.plain_alias {
        ALIAS
    } else {
        "-oProxyCommand=sh"
    };
    view::add(&home.0, alias, &reply, &scope()).map_err(refused)?;
    w.entries = entries(&home.0);
    Ok(())
}

pub fn remove(w: &mut Watch) -> Outcome {
    let home = Dir::new("ssh-remove");
    watching(w, &home.0)?;
    view::remove(&home.0, "first-0").map_err(refused)?;
    w.entries = entries(&home.0);
    Ok(())
}

/// A registry with one machine and one job that runs on it.
fn local_queue(home: &Path) -> Registry {
    let mut registry = Registry::open(home).set_up();
    let now = unix_now();
    registry.register(&host(), None, "M1", now).set_up();
    registry.link("M1", MINE, "p", now).set_up();
    registry.submit(&work(MINE, 0), "J1", now).set_up();
    let begun = registry.begin_attempt("J1", "T1", now).set_up();
    begun.set_up();
    registry
}

/// `(machines, jobs, slots in use)`.
fn local_numbers(registry: &Registry) -> (i64, i64, i64) {
    let machines = registry.list().set_up();
    let slots: u32 = machines.iter().map(|m| m.used_slots()).sum();
    let jobs = registry.open_jobs().set_up().len();
    (machines.len() as i64, jobs as i64, i64::from(slots))
}

/// What is shown of the machine, asked at `now`: back into `s`.
fn shown(s: &mut Sight, store: &SshMachines, now: i64) {
    let m = store.get(ALIAS).set_up().expect("it is listed");
    let v = view::machine_json(&m, Part::Queue, &scope(), None, now);
    let number = |text: &str, before: char| -> i64 {
        let n = text.trim_start_matches(before);
        n.parse().expect("our number")
    };
    s.identity = number(&m.identity.machine_id, 'M');
    s.last_success = m.seen_at;
    s.jobs = number(v["jobs"][0]["issue_key"].as_str().expect("a job"), 'P');
    s.current = v["current"] == true;
    s.explained = !v["problem"].is_null();
}

fn listed(s: &Sight, home: &Path) -> (SshMachines, SshMachine) {
    let mut machine = kept(ALIAS, &who(s.identity), s.last_success, s.jobs);
    if s.explained || !s.current {
        machine.problem = Some(json!(timeout()).to_string());
    }
    let store = SshMachines::open(home).set_up();
    assert!(store.add(&machine).set_up());
    (store, machine)
}

fn reply_of(r: &Reply) -> view::Reply {
    view::Reply {
        at: r.at,
        got: if r.arrived {
            Ok(says(&who(r.identity), r.jobs))
        } else {
            Err(timeout())
        },
    }
}

pub fn look(s: &mut Sight, r: &Reply, l: &mut LocalQueue) -> Outcome {
    let home = Dir::new("ssh-look");
    let registry = local_queue(&home.0);
    let before = local_numbers(&registry);
    let (store, mut machine) = listed(s, &home.0);
    if !view::keep(&store, &mut machine, &reply_of(r), &scope())? {
        return Err(Rejected);
    }
    shown(s, &store, r.at);
    let after = local_numbers(&registry);
    l.records += after.0 - before.0;
    l.jobs += after.1 - before.1;
    l.slots_held += after.2 - before.2;
    Ok(())
}

pub fn confirm(s: &mut Sight, r: &Reply, claimed: i64) -> Outcome {
    let home = Dir::new("ssh-confirm");
    let (store, _) = listed(s, &home.0);
    let claimed = view::short(&who(claimed));
    view::confirm(&home.0, ALIAS, &claimed, &reply_of(r), &scope()).map_err(refused)?;
    shown(s, &store, r.at);
    Ok(())
}

/// Every file below `dir` with what is in it.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).set_up() {
        let path = entry.set_up().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else {
            out.insert(path.display().to_string(), std::fs::read(&path).set_up());
        }
    }
    out
}

fn question() -> Question {
    Question {
        protocol: snapshot::PROTOCOL,
        workspaces: scope(),
    }
}

pub fn answer(h: &mut RemoteHome, a: &mut Snapshot) -> Outcome {
    let home = Dir::new("ssh-answer");
    let mut registry = Registry::open(&home.0).set_up();
    if h.registered {
        let here = Host::current(&home.0).set_up();
        registry.register(&here, None, "HERE", 1).set_up();
    }
    drop(registry);
    let store = SshMachines::open(&home.0).set_up();
    for i in 0..h.watching.clamp(0, 3) {
        store
            .add(&kept(&format!("beyond-{i}"), &who(i), 100, 1))
            .set_up();
    }
    drop(store);
    let mut asked = question();
    if a.asked != a.spoken {
        asked.protocol += 1;
    }
    let before = files(&home.0);
    let given = snapshot::answer(&home.0, &asked);
    let after = files(&home.0);
    let same = before.iter().filter(|(k, v)| after.get(*k) == Some(*v));
    h.changes += (before.len().max(after.len()) - same.count()) as i64;
    if given.problem.is_some() {
        return Err(Rejected);
    }
    let text = json!(given).to_string();
    a.machines = i64::from(given.machine.is_some()) + text.matches("beyond-").count() as i64;
    Ok(())
}

fn work(workspace_id: &str, n: u32) -> Work {
    Work {
        workspace_id: workspace_id.into(),
        project: format!("{workspace_id}-project"),
        git_dir: "/nowhere".into(),
        path_env: String::new(),
        issue_key: format!("{workspace_id}-{n}"),
        product: "p".into(),
        run_id: format!("R{n}"),
        stage: "verify".into(),
        check: "unit".into(),
        commit: "c1".into(),
        base_sha: String::new(),
        fingerprint: "f1".into(),
        binding: "{}".into(),
        needs: Needs::default(),
        shareable: false,
        no_reuse: false,
        retries: 0,
        timeout_secs: None,
    }
}

/// A home with `mine` open jobs of the reader's project and `others` of a
/// project called SECRET; every other one runs.
fn with_jobs(mine: u32, others: u32) -> Dir {
    let home = Dir::new("ssh-share");
    let mut registry = Registry::open(&home.0).set_up();
    let (here, now) = (Host::current(&home.0).set_up(), unix_now());
    registry.register(&here, None, "HERE", now).set_up();
    registry
        .configure("HERE", Some(u32::MAX), None, None)
        .set_up();
    for (project, count) in [(MINE, mine), ("SECRET", others)] {
        registry.link("HERE", project, project, now).set_up();
        for n in 0..count {
            let id = format!("{project}-J{n}");
            registry.submit(&work(project, n), &id, now).set_up();
            if n.is_multiple_of(2) {
                let begun = registry.begin_attempt(&id, &format!("{id}-T"), now);
                begun.set_up().set_up();
            }
        }
    }
    home
}

pub fn share(j: &mut JobScope) -> Outcome {
    let (mine, others) = (u32::try_from(j.mine)?, u32::try_from(j.others)?);
    let home = with_jobs(mine, others);
    let given = snapshot::answer(&home.0, &question());
    j.detailed = given.jobs.len() as i64;
    j.counted = (given.others.queued + given.others.running) as i64;
    let theirs = given.jobs.iter().all(|job| job.workspace_id == MINE);
    let text = json!(given).to_string();
    served(theirs && !text.contains("SECRET"), text)
}

/// A project that was here when the machine was seen, and is not any more.
const GONE: &str = "GONE";

/// An open job as it was seen; every other one runs.
fn seen_job(workspace_id: &str, n: u32) -> Value {
    json!({
        "id": format!("{workspace_id}-J{n}"), "workspace_id": workspace_id,
        "project": format!("{workspace_id}-project"), "issue_key": format!("{workspace_id}-{n}"),
        "stage": "verify", "check": "unit", "commit": "c1", "submitted_at": 0, "queued_secs": 0,
        "state": if n.is_multiple_of(2) { "running" } else { "queued" },
    })
}

/// What is shown of a machine that is out of sight, as it was seen with `jobs`
/// and `others` `(queued, running)` without details.
fn shown_of(jobs: Vec<Value>, others: (u32, u32)) -> Value {
    let mut seen = json!(says(&who(1), 1));
    seen["jobs"] = jobs.into();
    seen["others"] = json!({"queued": others.0, "running": others.1});
    let mut machine = kept(ALIAS, &who(1), 100, 1);
    machine.snapshot = seen.to_string();
    machine.problem = Some(json!(timeout()).to_string());
    view::machine_json(&machine, Part::Queue, &scope(), None, 200)
}

pub fn show_kept(k: &mut KeptJobs) -> Outcome {
    let hidden = some_of(k.hidden, k.detailed)?;
    let (mine, counted) = (
        u32::try_from(k.detailed)? - hidden,
        u32::try_from(k.counted)?,
    );
    let jobs = (0..mine).map(|n| seen_job(MINE, n));
    let jobs: Vec<Value> = jobs.chain((0..hidden).map(|n| seen_job(GONE, n))).collect();
    let others = (counted / 2, counted - counted / 2);
    let v = shown_of(jobs, others);
    let sum = |v: &Value| v["queued"].as_i64().zip(v["running"].as_i64());
    let (queued, running) = sum(&v["open_jobs"]["other_projects"]).expect("numbers");
    k.shown = v["jobs"].as_array().expect("jobs").len() as i64;
    k.summed = queued + running;
    served(!v.to_string().contains(GONE), v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claim, claim_eq};

    fn sight() -> Sight {
        Sight {
            identity: 1,
            last_success: 100,
            jobs: 2,
            current: true,
            explained: false,
        }
    }

    /// The cases that matter most, whatever the solver picks.
    #[test]
    fn a_lost_connection_keeps_what_was_seen_and_says_so() {
        let mut local = LocalQueue {
            records: 1,
            jobs: 1,
            slots_held: 1,
        };
        let mut s = sight();
        let lost = Reply {
            arrived: false,
            identity: 0,
            jobs: 0,
            at: 200,
        };
        look(&mut s, &lost, &mut local).expect("looked");
        claim_eq!((s.jobs, s.last_success), (2, 100), "{s:?}");
        claim!(!s.current && s.explained, "{s:?}");
        let back = Reply {
            arrived: true,
            identity: 1,
            jobs: 3,
            at: 300,
        };
        look(&mut s, &back, &mut local).expect("looked");
        claim_eq!((s.jobs, s.last_success), (3, 300), "{s:?}");
        claim!(s.current && !s.explained, "{s:?}");
        claim_eq!((local.jobs, local.slots_held), (1, 1));
    }

    #[test]
    fn another_machine_behind_the_alias_is_not_taken_for_the_one_confirmed() {
        let mut local = LocalQueue {
            records: 1,
            jobs: 1,
            slots_held: 1,
        };
        let mut s = sight();
        let other = Reply {
            arrived: true,
            identity: 2,
            jobs: 9,
            at: 200,
        };
        look(&mut s, &other, &mut local).expect("looked");
        claim_eq!((s.identity, s.jobs, s.last_success), (1, 2, 100), "{s:?}");
        claim!(!s.current && s.explained, "{s:?}");
        claim!(confirm(&mut s.clone(), &other, 3).is_err());
        confirm(&mut s, &other, 2).expect("confirmed");
        claim_eq!((s.identity, s.jobs, s.current), (2, 9, true), "{s:?}");
    }

    #[test]
    fn a_second_alias_of_one_machine_adds_nothing() {
        let mut w = Watch {
            entries: 1,
            plain_alias: true,
            answered: true,
            is_here: false,
        };
        add(&mut w).expect("answered");
        claim_eq!(w.entries, 1);
    }

    /// Running and queued ones are told apart, and looking twice adds nothing.
    #[test]
    fn a_project_gone_from_here_leaves_its_jobs_in_the_count() {
        let jobs = || vec![seen_job(MINE, 0), seen_job(GONE, 0), seen_job(GONE, 1)];
        for _ in 0..2 {
            let v = shown_of(jobs(), (2, 1));
            let open = &v["open_jobs"];
            claim_eq!(v["jobs"].as_array().map(Vec::len), Some(1), "{v}");
            claim_eq!(open["other_projects"], json!({"queued": 3, "running": 2}));
            claim_eq!((&open["queued"], &open["running"]), (&json!(0), &json!(1)));
            claim_eq!(v["current"], false);
        }
    }

    #[test]
    fn a_job_left_does_not_name_the_one_it_waits_for() {
        let mut left = seen_job(MINE, 1);
        left["waits"] = json!([
            {"message": "box: gpu is in use by GONE-project GONE-0 unit", "lasting": false, "reasons": [
                {"code": "exclusive_in_use", "args": {"name": "gpu", "holder": "GONE-project GONE-0 unit"}}]},
            {"message": "box: kept for the older job GONE-J1", "lasting": false, "reasons": [
                {"code": "kept_for", "args": {"machine": "box", "job": "GONE-J1"}}]},
        ]);
        let v = shown_of(vec![left, seen_job(GONE, 0), seen_job(GONE, 1)], (0, 0));
        claim!(!v.to_string().contains(GONE), "{v}");
        let why = &v["jobs"][0]["waiting_for"];
        claim_eq!(why[0]["reasons"][0]["args"]["name"], "gpu", "{v}");
    }

    /// What one of the reader's jobs waits for may be someone else's.
    #[test]
    fn a_reason_to_wait_does_not_name_another_project() {
        let home = Dir::new("ssh-waits");
        let mut registry = Registry::open(&home.0).set_up();
        let (here, now) = (Host::current(&home.0).set_up(), unix_now());
        registry.register(&here, None, "HERE", now).set_up();
        registry.configure("HERE", Some(4), None, None).set_up();
        for (project, n) in [("SECRET", 1), (MINE, 2)] {
            registry.link("HERE", project, project, now).set_up();
            let mut w = work(project, n);
            w.needs.exclusive = vec!["gpu".into()];
            registry.submit(&w, &format!("{project}-J"), now).set_up();
        }
        let begun = registry.begin_attempt("SECRET-J", "T", now).set_up();
        begun.set_up();
        let given = snapshot::answer(&home.0, &question());
        let text = json!(given).to_string();
        claim_eq!(given.jobs.len(), 1, "{text}");
        claim!(!text.contains("SECRET"), "{text}");
        let why = given.jobs.first().and_then(|j| j.waits.first());
        let code = why.and_then(|w| w.reasons.first()).map(|r| r.code.as_str());
        claim_eq!(code, Some("exclusive_in_use"), "{text}");
    }
}
