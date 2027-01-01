//! `external.intent` on external results, delegation and the mainline.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cli_ux::external;
use cli_ux::gate::GateContext;
use cli_ux::github::Host;
use cli_ux::mainline::{self, Open, State, Step};
use cli_ux::project_config::CheckBinding;
use serde_json::{json, Value};
use storage::WorkspaceError;

use crate::{git, some_of, Dir, Outcome, Rejected};

#[derive(Debug, Clone)]
pub struct ExternalResult {
    pub declared: bool,
    pub same_repository: bool,
    pub event_allowed: bool,
    pub succeeded: bool,
    pub workflow_unchanged: bool,
    pub checked_out_wanted: bool,
    pub same_configuration: bool,
    pub files_intact: bool,
    pub accepted: bool,
    pub source_named: bool,
}

#[derive(Debug, Clone)]
pub struct Delegation {
    pub allowed: bool,
    pub published: bool,
    pub pending: bool,
    pub triggered: i64,
}

#[derive(Debug, Clone)]
pub struct Break {
    pub has_last_good: bool,
    pub has_first_bad: bool,
    pub merges_between: i64,
    pub blamed: bool,
}

#[derive(Debug, Clone)]
pub struct MergeCandidate {
    pub dependencies: i64,
    pub dependencies_merged: i64,
    pub checks_passed: bool,
    pub up_to_date: bool,
    pub mergeable: bool,
    pub suggested: bool,
    pub merged: bool,
}

const WORKFLOW: &str = ".github/workflows/verify.yml";
const RUN: u64 = 77;

/// A repository, and GitHub as far as popsicle asks it.
struct World {
    dir: Dir,
    root: PathBuf,
    commit: String,
    runs: RefCell<Vec<Value>>,
    published: bool,
    /// Blob of the workflow on the default branch.
    workflow_blob: String,
    dispatched: RefCell<i64>,
}

fn output(root: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).expect("text").trim().into()
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).expect("dir").flatten();
    let paths: Vec<PathBuf> = entries.map(|e| e.path()).collect();
    paths.iter().find_map(|p| match p.is_dir() {
        true => find(p, name),
        false => p.ends_with(name).then(|| p.clone()),
    })
}

fn config(dispatch: bool, note: &str) -> Value {
    json!({
        "run": format!("echo {note}; echo proof > {{evidence_dir}}/proof"),
        "evidence": "{evidence_dir}/proof",
        "external": {"workflow": WORKFLOW, "artifact": "result", "dispatch": dispatch},
    })
}

impl World {
    fn new(config: &Value) -> Self {
        let dir = Dir::new("external");
        let root = dir.0.join("repo");
        std::fs::create_dir_all(root.join(".github/workflows")).expect("dir");
        std::fs::write(root.join(WORKFLOW), "name: verify\n").expect("workflow");
        let yaml = format!("checks:\n  accept: {config}\n");
        cli_ux::test_support::write_project_yaml(&root, &yaml);
        git(&root, &["init", "-q", "-b", "work"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "one"]);
        let commit = output(&root, &["rev-parse", "HEAD"]);
        let workflow_blob = output(&root, &["rev-parse", &format!("HEAD:{WORKFLOW}")]);
        Self {
            dir,
            root,
            commit,
            runs: RefCell::new(Vec::new()),
            published: true,
            workflow_blob,
            dispatched: RefCell::new(0),
        }
    }

    fn result(&self) -> PathBuf {
        self.dir.0.join("result")
    }

    fn run(&self, repository: &str, event: &str, status: &str, conclusion: Option<&str>) {
        self.runs.borrow_mut().push(json!({
            "id": RUN, "run_attempt": 1, "event": event, "status": status,
            "conclusion": conclusion, "head_sha": self.commit, "path": WORKFLOW,
            "head_repository": {"full_name": repository},
            "html_url": "https://example.invalid/runs/77",
            "created_at": "2026-12-31T00:00:00Z", "run_started_at": "2026-12-31T00:00:05Z",
            "updated_at": "2026-12-31T00:01:05Z",
        }));
    }

    fn with<T>(
        &self,
        checks: &BTreeMap<String, CheckBinding>,
        f: impl FnOnce(&GateContext) -> T,
    ) -> T {
        f(&GateContext {
            root: &self.root,
            state_dir: &self.dir.0.join("state"),
            product: "p",
            run_id: "R1",
            stage: "verify",
            base_sha: "",
            checks,
            machine: Some("here".into()),
            finished: Vec::new(),
            no_reuse: false,
        })
    }
}

impl Host for World {
    fn repository(&self) -> &str {
        "us/ours"
    }

    fn default_branch(&self) -> &str {
        "main"
    }

    fn api(
        &self,
        method: &str,
        path: &str,
        _body: Option<&Value>,
    ) -> Result<Value, WorkspaceError> {
        if method == "POST" && path.ends_with("/dispatches") {
            *self.dispatched.borrow_mut() += 1;
            self.run("us/ours", "workflow_dispatch", "queued", None);
            return Ok(Value::Null);
        }
        if path.contains("/actions/workflows/") {
            return Ok(json!({ "workflow_runs": *self.runs.borrow() }));
        }
        if path.contains("/contents/") {
            return Ok(json!({ "sha": self.workflow_blob }));
        }
        if path.contains("/branches/") && self.published {
            return Ok(json!({ "commit": {"sha": self.commit} }));
        }
        if path.contains("/artifacts") {
            return Ok(json!({ "artifacts": [{"name": "result", "expired": false}] }));
        }
        Err(WorkspaceError::NotFound(path.into()))
    }

    fn download(&self, run: u64, artifact: &str, to: &Path) -> Result<(), WorkspaceError> {
        assert_eq!((run, artifact), (RUN, "result"));
        let copied = std::process::Command::new("cp")
            .arg("-R")
            .arg(format!("{}/.", self.result().display()))
            .arg(to)
            .status()
            .expect("cp");
        assert!(copied.success());
        Ok(())
    }
}

fn checks(config: &Value) -> BTreeMap<String, CheckBinding> {
    let binding = serde_json::from_value(config.clone()).expect("binding");
    BTreeMap::from([("accept".to_string(), binding)])
}

pub fn accept(e: &mut ExternalResult) -> Outcome {
    let mut w = World::new(&config(false, "a"));
    external::run_check(&w.root, "accept", "p", "", &w.result())?;
    if !e.files_intact {
        let proof = find(&w.result(), "proof").expect("proof");
        std::fs::write(proof, "other").expect("alter");
    }
    if !e.checked_out_wanted {
        // GitHub says it ran for this commit; what it checked out was not it.
        git(&w.root, &["commit", "-q", "--allow-empty", "-m", "two"]);
        w.commit = output(&w.root, &["rev-parse", "HEAD"]);
    }
    if !e.workflow_unchanged {
        w.workflow_blob = "0".repeat(40);
    }
    w.run(
        if e.same_repository {
            "us/ours"
        } else {
            "they/ours"
        },
        if e.event_allowed {
            "push"
        } else {
            "pull_request"
        },
        "completed",
        Some(if e.succeeded { "success" } else { "failure" }),
    );
    let mut wanted = config(false, if e.same_configuration { "a" } else { "b" });
    if !e.declared {
        wanted.as_object_mut().expect("map").remove("external");
    }
    let checks = checks(&wanted);
    let found = w.with(&checks, |ctx| external::collect(&w, ctx, "accept"))?;
    let taken = found
        .into_iter()
        .find(|c| c.refused.is_none())
        .and_then(|c| c.record)
        .ok_or(Rejected)?;
    e.accepted = taken.status == "passed";
    e.source_named = taken
        .external
        .is_some_and(|o| o.repository == "us/ours" && o.workflow == WORKFLOW && o.run_id == RUN);
    Ok(())
}

pub fn delegate(d: &mut Delegation) -> Outcome {
    let config = config(d.allowed, "a");
    let mut w = World::new(&config);
    w.published = d.published;
    if d.pending {
        w.run("us/ours", "workflow_dispatch", "in_progress", None);
    }
    let checks = checks(&config);
    let before = *w.dispatched.borrow();
    w.with(&checks, |ctx| external::delegate(&w, ctx, "accept"))?;
    d.triggered += *w.dispatched.borrow() - before;
    let found = w.with(&checks, |ctx| external::collect(&w, ctx, "accept"))?;
    d.pending = found.iter().any(|c| c.pending);
    Ok(())
}

fn step(name: &str, state: State) -> Step {
    Step {
        commit: name.into(),
        title: name.into(),
        at: String::new(),
        pull_request: None,
        checks: BTreeMap::from([("ci".to_string(), state)]),
    }
}

pub fn blame(b: &mut Break) -> Outcome {
    // At least the bad one itself lies between.
    let between = u32::try_from(b.merges_between - 1)?.min(5);
    let mut steps = vec![step("newest", State::Unknown)];
    if b.has_first_bad {
        steps.push(step("bad", State::Failed));
    }
    steps.extend((0..between).map(|i| step(&format!("m{i}"), State::Unknown)));
    if b.has_last_good {
        steps.push(step("good", State::Passed));
    }
    let health = mainline::health(&steps);
    let blamed = health.iter().find_map(|h| h.blamed.as_deref());
    b.blamed = blamed.ok_or(Rejected)? == "bad";
    Ok(())
}

pub fn suggest(m: &mut MergeCandidate) -> Outcome {
    let open = u32::try_from(m.dependencies)? - some_of(m.dependencies_merged, m.dependencies)?;
    let state = if m.checks_passed {
        State::Passed
    } else {
        State::Failed
    };
    let pr = Open {
        number: 1,
        mergeable: Some(m.mergeable),
        behind_by: Some(u64::from(!m.up_to_date)),
        checks: BTreeMap::from([("ci".to_string(), state)]),
        waits_for: (0..open.min(5)).map(|i| format!("#{}", i + 2)).collect(),
        ..Default::default()
    };
    if !mainline::obstacles(&pr).is_empty() {
        return Err(Rejected);
    }
    m.suggested = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claim;

    #[test]
    fn two_merges_between_good_and_bad_blame_nobody() {
        for merges_between in [2, 3, 6] {
            let mut b = Break {
                has_last_good: true,
                has_first_bad: true,
                merges_between,
                blamed: false,
            };
            claim!(blame(&mut b).is_err() && !b.blamed, "{b:?}");
        }
    }

    #[test]
    fn an_open_dependency_goes_first() {
        for (dependencies, dependencies_merged) in [(1, 0), (3, 2)] {
            let mut m = MergeCandidate {
                dependencies,
                dependencies_merged,
                checks_passed: true,
                up_to_date: true,
                mergeable: true,
                suggested: false,
                merged: false,
            };
            claim!(suggest(&mut m).is_err() && !m.suggested, "{m:?}");
        }
    }
}
