//! `topic.intent` on topics, dependencies, worktrees and joint acceptance.

use std::path::{Path, PathBuf};

use cli_ux::next::{next, Next};
use cli_ux::{topics, LocalWorkspace, Workspace};
use storage::WorkspaceStore;

use crate::{git, served, some_of, Dir, Outcome, Rejected, SetUp};

#[derive(Debug, Clone)]
pub struct Dependency {
    pub would_cycle: bool,
    pub known: bool,
    pub recorded: bool,
}

#[derive(Debug, Clone)]
pub struct Joining {
    pub topic_open: bool,
    pub issue_open: bool,
    pub elsewhere: bool,
    pub under_way: bool,
    pub topic_under_way: bool,
    pub members: i64,
}

#[derive(Debug, Clone)]
pub struct TopicHome {
    pub worktrees: i64,
    pub asks_own: bool,
    pub inside: bool,
}

#[derive(Debug, Clone)]
pub struct Work {
    pub dependencies: i64,
    pub satisfied: i64,
    pub started: bool,
    pub offered: bool,
    pub directory_free: bool,
}

#[derive(Debug, Clone)]
pub struct Directory {
    pub managed: bool,
    pub held_by_self: bool,
    pub held_by_other: bool,
    pub holders: i64,
}

#[derive(Debug, Clone)]
pub struct Joint {
    pub members: i64,
    pub waiting: i64,
    pub clean: bool,
    pub executions: i64,
    pub verified: bool,
}

#[derive(Debug, Clone)]
pub struct Member {
    pub all_clauses_hold: bool,
    pub same_commit: bool,
    pub completed: bool,
    pub evidence_named: bool,
}

/// A repository whose one-stage pipeline is gated on `accept`. The check
/// counts its executions and reports what the file `clause` says.
struct World {
    dir: Dir,
    root: PathBuf,
    store: LocalWorkspace,
}

impl World {
    fn new() -> Self {
        let dir = Dir::new("topic");
        let root = dir.0.join("repo");
        for d in ["products/demo", ".popsicle/pipelines"] {
            std::fs::create_dir_all(root.join(d)).expect("dir");
        }
        cli_ux::test_support::write_project_yaml(
            &root,
            &format!(
                "checks:\n  accept:\n    run: \"echo x >> {count}; cp report.json {{evidence_dir}}/r.json\"\n",
                count = dir.0.join("executions").display()
            ),
        );
        let write = |rel: &str, text: &str| std::fs::write(root.join(rel), text).expect("write");
        write(
            ".popsicle/pipelines/one.pipeline.yaml",
            "name: one\ndescription: d\nstages:\n  - {name: verify, description: d, gate: [check: accept]}\n",
        );
        write("report.json", &report("passed"));
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "one"]);
        let store = LocalWorkspace::open_at(root.clone()).expect("store");
        Self { dir, root, store }
    }

    fn ws(&self) -> Workspace {
        Workspace::at(self.root.clone()).expect("workspace")
    }

    fn issue(&mut self) -> String {
        self.store
            .create_issue(
                "technical",
                "t",
                "demo",
                Some("one"),
                "medium",
                "",
                &[],
                &[],
            )
            .expect("issue")
            .key
    }

    fn close(&mut self, key: &str) {
        self.store.close_issue(key, Some("set-up")).expect("close");
    }

    fn executions(&self) -> i64 {
        std::fs::read_to_string(self.dir.0.join("executions"))
            .map_or(0, |t| t.lines().count() as i64)
    }

    /// A topic with these members.
    fn topic(&mut self, issues: &[String]) -> String {
        topics::create(&mut self.store, "t", "", issues).set_up().id
    }

    fn start(&mut self, key: &str) -> Result<(String, PathBuf), Rejected> {
        let (run, place) = topics::start(&mut self.store, key, "", None)?;
        Ok((run.run_id, place.map_or(self.root.clone(), |p| p.path)))
    }
}

fn report(status: &str) -> String {
    serde_json::json!({
        "kind": "intent.acceptance_report", "schema_version": 2,
        "tool": {"name": "intent", "version": "0.6.0"},
        "file": "products/demo/intents/d.intent",
        "sources": [{"kind": "binding", "file": "report.json"}],
        "clauses": [{"id": "A/x", "status": status, "gap": null}],
        "gate": {"mode": "lenient", "expect": "pass", "verdict": "pass"},
    })
    .to_string()
}

/// Complete the stage from the directory the work is in.
fn finish(dir: &Path, run: &str) -> Outcome {
    let mut store = LocalWorkspace::open_at(dir.to_path_buf()).set_up();
    store.complete_stage("verify", run, false)?;
    Ok(())
}

pub fn depend(d: &mut Dependency) -> Outcome {
    let mut w = World::new();
    let (a, b, between) = (w.issue(), w.issue(), w.issue());
    if d.would_cycle {
        // Not directly, which would be easy to see.
        topics::depend(&mut w.store, &a, std::slice::from_ref(&between)).set_up();
        topics::depend(&mut w.store, &between, std::slice::from_ref(&b)).set_up();
    }
    let on = if d.known { a } else { "PROJ-404".into() };
    topics::depend(&mut w.store, &b, std::slice::from_ref(&on))?;
    d.recorded = topics::dependencies(&w.store, &b).set_up().contains(&on);
    Ok(())
}

/// The issue `w` is about, with its dependencies and directory.
fn work(w: &Work) -> Result<(World, String), Rejected> {
    let mut world = World::new();
    let dependencies = u32::try_from(w.dependencies)?.min(4);
    let satisfied = some_of(w.satisfied, w.dependencies)?.min(4);
    let key = world.issue();
    let other = world.issue();
    world.topic(&[key.clone(), other.clone()]);
    let on: Vec<String> = (0..dependencies).map(|_| world.issue()).collect();
    if !on.is_empty() {
        topics::depend(&mut world.store, &key, &on).set_up();
    }
    if w.started {
        for k in &on {
            world.close(k);
        }
        world.start(&key).set_up();
        return Ok((world, key));
    }
    for k in on.iter().take(satisfied as usize) {
        world.close(k);
    }
    if w.directory_free {
        // Nobody else in the topic is left to do.
        world.close(&other);
    } else {
        world.start(&other).set_up();
    }
    Ok((world, key))
}

pub fn start(w: &mut Work) -> Outcome {
    let (mut world, key) = work(w)?;
    world.start(&key)?;
    w.started = world.store.active_run_id(&key).set_up().is_some();
    Ok(())
}

pub fn offer(w: &mut Work) -> Outcome {
    let (world, key) = work(w)?;
    let start = format!("popsicle issue start {key}");
    match next(&world.store, None, None)? {
        Next::Do { offer, .. } if offer.command == start => {
            w.offered = true;
            Ok(())
        }
        _ => Err(Rejected),
    }
}

/// Members as another command sees them.
fn members(w: &World, topic: &str) -> Result<i64, Rejected> {
    let store = LocalWorkspace::open_at(w.root.clone()).set_up();
    Ok(topics::get(&store, topic).set_up().members.len() as i64)
}

pub fn join(j: &mut Joining) -> Outcome {
    let mut w = World::new();
    let keys: Vec<String> = (0..j.members.clamp(0, 3)).map(|_| w.issue()).collect();
    let id = w.topic(&keys);
    let key = w.issue();
    if j.elsewhere {
        w.topic(std::slice::from_ref(&key));
    }
    if !j.issue_open {
        w.close(&key);
    } else if j.under_way {
        w.start(&key).set_up();
    }
    if !j.topic_open {
        for k in &keys {
            w.close(k);
        }
        topics::close(&mut w.store, &id).set_up();
    } else if j.topic_under_way && !keys.is_empty() {
        for k in &keys {
            let (run, dir) = w.start(k).set_up();
            // Each waits for the others, and is verified with them.
            assert!(finish(&dir, &run).is_err());
        }
        topics::verify(&mut w.store, &id, true).set_up();
    }
    let before = members(&w, &id).set_up();
    topics::add(&mut w.store, &id, &key, false)?;
    j.members += members(&w, &id)? - before;
    Ok(())
}

/// Worktrees of the repository besides the checkout itself.
fn worktrees(root: &Path) -> i64 {
    let out = std::process::Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(root)
        .output()
        .expect("git");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.lines().filter(|l| l.starts_with("worktree ")).count() as i64 - 1
}

pub fn start_inside(h: &mut TopicHome) -> Outcome {
    let mut w = World::new();
    let (first, key) = (w.issue(), w.issue());
    let id = w.topic(&[first.clone(), key.clone()]);
    if h.worktrees > 0 {
        let (run, _) = w.start(&first).set_up();
        topics::release(&mut w.store, &run).set_up();
    }
    let own = w.dir.0.join("own").display().to_string();
    let (run, _) = topics::start(&mut w.store, &key, "", h.asks_own.then_some(&*own))?;
    let place = topics::get(&w.store, &id).set_up().place.expect("set-up");
    let row = w.store.run_row(&run.run_id).set_up().expect("set-up");
    h.inside = row.worktree_path == Some(place.path);
    h.worktrees = worktrees(&w.root);
    Ok(())
}

/// Two members of a topic; the first one writes in its directory.
fn two(w: &mut World) -> Result<(String, String, PathBuf), Rejected> {
    let (a, b) = (w.issue(), w.issue());
    w.topic(&[a.clone(), b.clone()]);
    let (first, dir) = w.start(&a).set_up();
    topics::release(&mut w.store, &first).set_up();
    let (second, _) = w.start(&b).set_up();
    let mut there = LocalWorkspace::open_at(dir.clone()).set_up();
    topics::take(&mut there, &first, true).set_up();
    Ok((first, second, dir))
}

fn holder(dir: &Path) -> Result<Option<String>, Rejected> {
    let home = cli_ux::test_support::isolate_home();
    let registry = storage::machines::Registry::open(&home).set_up();
    let path = std::fs::canonicalize(dir).set_up().display().to_string();
    let tree = registry.worktree(&path).set_up();
    Ok(tree.and_then(|t| t.holder).map(|h| h.run_id))
}

pub fn take(d: &mut Directory, explicit: bool) -> Outcome {
    let mut w = World::new();
    let (first, second, dir) = two(&mut w)?;
    // `second` is the one that asks; `first` is the other.
    let place = if d.managed {
        dir.clone()
    } else {
        w.root.clone()
    };
    let mut there = LocalWorkspace::open_at(place).set_up();
    if !d.held_by_other {
        topics::release(&mut there, &first).set_up();
    }
    if d.held_by_self && !d.held_by_other {
        topics::take(&mut there, &second, true).set_up();
    }
    topics::take(&mut there, &second, explicit)?;
    let now = holder(&dir).set_up();
    d.held_by_self = now.as_deref() == Some(&*second);
    d.held_by_other = now.as_deref() == Some(&*first);
    d.holders = i64::from(now.is_some());
    Ok(())
}

pub fn deliver(d: &Directory, m: &mut Member) -> Outcome {
    let mut w = World::new();
    if !d.managed {
        let key = w.issue();
        let (run, dir) = w.start(&key).set_up();
        finish(&dir, &run)?;
        m.completed = true;
        return Ok(());
    }
    let key = w.issue();
    let path = w.dir.0.join("own").display().to_string();
    let (run, place) = topics::start(&mut w.store, &key, "", Some(&path)).set_up();
    let dir = place.expect("set-up").path;
    if d.held_by_other {
        let other = w.issue();
        let (second, _) = w.start(&other).set_up();
        topics::take(
            &mut LocalWorkspace::open_at(dir.clone()).set_up(),
            &second,
            true,
        )
        .set_up();
    }
    finish(&dir, &run.run_id)?;
    m.completed = w.store.active_run_id(&key).set_up().is_none();
    Ok(())
}

pub fn verify(j: &mut Joint) -> Outcome {
    let mut w = World::new();
    let (members, waiting) = (u32::try_from(j.members)?, some_of(j.waiting, j.members)?);
    let keys: Vec<String> = (0..members.min(4)).map(|_| w.issue()).collect();
    let id = w.topic(&keys);
    let all = waiting == members;
    let ready = if all {
        keys.len()
    } else {
        (waiting as usize).min(keys.len() - 1)
    };
    let mut dir = w.root.clone();
    for key in &keys[..ready] {
        let (run, place) = w.start(key).set_up();
        dir = place;
        // It does not complete: it waits for the others.
        assert!(finish(&dir, &run).is_err());
    }
    if j.verified {
        topics::verify(&mut w.store, &id, true).set_up();
    }
    if !j.clean {
        std::fs::write(dir.join("untracked"), "x").expect("dirty");
    }
    let before = w.executions();
    let result = topics::verify(&mut w.store, &id, true)?;
    if !result.executed {
        return Err(Rejected);
    }
    j.executions += w.executions() - before;
    j.verified = result.passed;
    Ok(())
}

pub fn complete(m: &mut Member) -> Outcome {
    let mut w = World::new();
    let (a, b, late) = (w.issue(), w.issue(), w.issue());
    let id = w.topic(&[a.clone(), b.clone()]);
    let mut dir = w.root.clone();
    let mut runs = Vec::new();
    for key in [&a, &b] {
        let (run, place) = w.start(key).set_up();
        dir = place;
        assert!(finish(&dir, &run).is_err());
        runs.push(run);
    }
    if !m.all_clauses_hold {
        std::fs::write(dir.join("report.json"), report("failed")).expect("report");
        git(&dir, &["commit", "-qam", "worse"]);
    }
    let run = if m.same_commit {
        let result = topics::verify(&mut w.store, &id, true)?;
        if !result.completed.contains(&b) {
            return Err(Rejected);
        }
        runs.remove(1)
    } else {
        // Verified, and then the work went on: a member that comes later
        // cannot use that result.
        topics::verify(&mut w.store, &id, true).set_up();
        topics::add(&mut w.store, &id, &late, false).set_up();
        let (run, _) = w.start(&late).set_up();
        git(&dir, &["commit", "-q", "--allow-empty", "-m", "more"]);
        finish(&dir, &run)?;
        run
    };
    let evidence = cli_ux::load_evidence(&w.ws(), &run);
    let last = evidence.checks.last().ok_or(Rejected)?;
    m.completed = last.status == "passed";
    m.evidence_named = last.reused_from.iter().any(|r| r.run_id == id);
    Ok(())
}

pub use cli_ux::board::Column;

#[derive(Debug, Clone)]
pub struct IssueFacts {
    pub closed: bool,
    pub needs_person: bool,
    pub awaiting_joint: bool,
    pub unmet: i64,
    pub started: bool,
    pub column: Column,
}

/// An issue of which all this is true.
fn with_facts(i: &IssueFacts) -> Result<(World, String), Rejected> {
    let mut w = World::new();
    let unmet = u32::try_from(i.unmet)?.min(3);
    let (key, other) = (w.issue(), w.issue());
    if i.awaiting_joint {
        // Every stage is done, and the other member has not come yet.
        w.topic(&[key.clone(), other]);
        let (run, dir) = w.start(&key).set_up();
        assert!(finish(&dir, &run).is_err());
    } else if i.started {
        w.start(&key).set_up();
    }
    // It may turn out only later that it has to wait.
    for _ in 0..unmet {
        let on = w.issue();
        topics::depend(&mut w.store, &key, std::slice::from_ref(&on)).set_up();
    }
    if i.needs_person {
        // Not the first one the question is about.
        let first = w.issue();
        let question = cli_ux::decisions::Question {
            question: "Which one?".into(),
            options: vec!["a".into(), "b".into()],
            issues: vec![first, key.clone()],
            ..Default::default()
        };
        cli_ux::decisions::ask(&w.store, &question, None).set_up();
    }
    if i.closed {
        w.close(&key);
    }
    Ok((w, key))
}

pub fn place(i: &mut IssueFacts) -> Outcome {
    let (w, key) = with_facts(i)?;
    let placed = cli_ux::board::place(&w.store)?;
    let all = w.store.list_issues().set_up().len();
    served(placed.len() == all, "an issue has no place, or two")?;
    i.column = placed[&key].column;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Remaining {
    pub issues: i64,
    pub deliveries: i64,
    pub says_nothing: bool,
}

pub fn nothing_left(r: &mut Remaining) -> Outcome {
    let mut w = World::new();
    let (issues, deliveries) = (u32::try_from(r.issues)?, u32::try_from(r.deliveries)?);
    for _ in 0..deliveries.min(2) {
        // Every member is closed; the topic is not.
        let key = w.issue();
        w.topic(std::slice::from_ref(&key));
        w.close(&key);
    }
    for _ in 0..issues.min(2) {
        w.issue();
    }
    r.says_nothing = next(&w.store, None, None)? == Next::None;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claim, claim_eq};

    fn waiting_for(dependencies: i64, satisfied: i64) -> Work {
        Work {
            dependencies,
            satisfied,
            started: false,
            offered: false,
            directory_free: true,
        }
    }

    #[test]
    fn an_issue_does_not_start_while_a_dependency_is_open() {
        for (dependencies, satisfied) in [(1, 0), (2, 1), (3, 0)] {
            let mut w = waiting_for(dependencies, satisfied);
            claim!(start(&mut w).is_err() && !w.started, "{w:?}");
        }
        claim!(start(&mut waiting_for(2, 2)).is_ok());
    }

    /// Joining changes the topic's members and nothing of the issue: whoever
    /// looks at it still sees all of it.
    #[test]
    fn an_issue_that_joined_is_still_shown_as_itself() {
        let mut w = World::new();
        let key = w.issue();
        let id = w.topic(&[]);
        let show = |w: &World| {
            let root = w.root.display().to_string();
            let mut domain =
                cli_ux::workspace::WorkspaceDomain::open_with(Some(&root)).expect("open");
            let command = cli_ux::parse_args(["issue", "show", &key]).expect("command");
            cli_ux::run_command(&mut domain, command).expect("show")
        };
        let before = show(&w);
        topics::add(&mut w.store, &id, &key, false).expect("add");
        let mut after = show(&w);
        // Not printed as if it were the topic.
        claim_eq!(cli_ux::topic_cli::text(&after), None);
        claim!(after.fields.remove("topic").is_some());
        claim_eq!(after.fields, before.fields);
    }

    #[test]
    fn an_issue_is_not_offered_while_a_dependency_is_open() {
        for (dependencies, satisfied) in [(1, 0), (2, 1), (3, 0)] {
            let mut w = waiting_for(dependencies, satisfied);
            claim!(offer(&mut w).is_err() && !w.offered, "{w:?}");
        }
        claim!(offer(&mut waiting_for(2, 2)).is_ok());
    }

    #[test]
    fn a_topic_is_not_verified_while_a_member_is_not_ready() {
        for (members, waiting) in [(2, 1), (3, 2), (1, 0)] {
            let mut j = Joint {
                members,
                waiting,
                clean: true,
                executions: 0,
                verified: false,
            };
            claim!(verify(&mut j).is_err() && !j.verified, "{j:?}");
            claim_eq!(j.executions, 0);
        }
    }

    #[test]
    fn an_issue_is_in_the_first_column_that_fits() {
        // closed, needs a person, awaits the joint acceptance, unmet, started
        for (facts, column) in [
            ((true, true, false, 2, false), Column::Done),
            ((false, true, true, 1, true), Column::NeedsPerson),
            ((false, true, false, 0, false), Column::NeedsPerson),
            ((false, false, true, 1, true), Column::AwaitingJoint),
            ((false, false, false, 1, true), Column::UnderWay),
            ((false, false, false, 2, false), Column::Waiting),
            ((false, false, false, 0, false), Column::Ready),
        ] {
            let (closed, needs_person, awaiting_joint, unmet, started) = facts;
            let mut i = IssueFacts {
                closed,
                needs_person,
                awaiting_joint,
                unmet,
                started,
                column: Column::Done,
            };
            place(&mut i).expect("placed");
            claim_eq!(i.column, column, "{i:?}");
        }
    }

    #[test]
    fn nothing_is_left_only_when_issues_and_topics_are_closed() {
        for (issues, deliveries, nothing) in
            [(0, 0, true), (1, 0, false), (0, 1, false), (2, 2, false)]
        {
            let mut r = Remaining {
                issues,
                deliveries,
                says_nothing: !nothing,
            };
            nothing_left(&mut r).expect("answered");
            claim_eq!(r.says_nothing, nothing, "{r:?}");
        }
    }

    /// What the home page lists is in that column, and the other way round.
    #[test]
    fn the_board_and_the_inbox_agree() {
        let facts = IssueFacts {
            closed: false,
            needs_person: true,
            awaiting_joint: false,
            unmet: 0,
            started: true,
            column: Column::Ready,
        };
        let (w, key) = with_facts(&facts).expect("world");
        let placed = cli_ux::board::place(&w.store).expect("placed");
        for item in w.store.inbox().expect("inbox") {
            claim_eq!(
                placed[&item.issue_key].column,
                Column::NeedsPerson,
                "{item:?}"
            );
        }
        claim_eq!(placed[&key].column, Column::NeedsPerson);
    }
}
