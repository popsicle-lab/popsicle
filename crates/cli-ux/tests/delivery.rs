//! Where a delivery is once its issues are done, through the real binary
//! (PDR-032, `cli-ux/coordination#PlaceDelivery`, `cli-ux/topic#AnswerNothingLeft`).
//! `gh` is a script that answers from files and counts how often it is asked.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

struct Project {
    base: PathBuf,
    root: PathBuf,
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn sh(dir: &Path, script: &str) -> String {
    let out = Command::new("sh")
        .args(["-ec", script])
        .current_dir(dir)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
    assert!(out.status.success(), "{script}: {text}");
    text.trim().to_string()
}

const COMMIT: &str =
    "git add -A; git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -m c";

const GH: &str = r#"#!/bin/sh
d=$(dirname "$0")/../gh
echo "$*" >> "$d/asked"
[ -e "$d/offline" ] && echo "no network" >&2 && exit 1
case "$*" in
  "repo view"*) echo '{"nameWithOwner":"us/ours","defaultBranchRef":{"name":"main"}}' ;;
  *"pulls?"*) cat "$d/pulls.json" ;;
  *check-runs*) cat "$d/checks.json" ;;
  */status) echo '{"statuses":[]}' ;;
  *commits*) echo '[{"author":{"login":"agent"}}]' ;;
  *reviews*) echo '[]' ;;
  *pulls/*) cat "$d/pull.json" ;;
  *repos/us/ours) cat "$d/repository.json" ;;
  *) echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;
esac
"#;

const PIPELINE: &str = "name: deliver\ndescription: d\nstages:\n  - {name: verify, description: d, gate: [check: accept]}\n";

/// A topic of two issues, both closed, verified once; its worktree.
struct Topic {
    id: String,
    dir: PathBuf,
    issues: [String; 2],
}

impl Project {
    /// `workflow`: lines below `workflow:`; `remote`: something to push to.
    fn new(tag: &str, workflow: &str, remote: bool) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("delivery-{tag}"));
        for d in ["gh", "bin"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let base = base.canonicalize().unwrap();
        let root = base.join("repo");
        for dir in ["products/demo", "products/other", ".popsicle/pipelines"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let gh = base.join("bin/gh");
        std::fs::write(&gh, GH).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let p = Self { base, root };
        p.answer("repository", json!({"permissions": {"push": true}}));
        p.answer("pulls", json!([]));
        std::fs::write(
            p.root.join(".popsicle/pipelines/deliver.pipeline.yaml"),
            PIPELINE,
        )
        .unwrap();
        p.ok(&["init"]);
        let config = p.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config)
            .unwrap()
            .replace("workflow:\n", &format!("workflow:\n{workflow}"));
        let checks = format!(
            "checks:\n  accept: {{run: \"echo x >> {}/accepts; [ ! -e broken ]\", environment: \"cat {}/tools\"}}\n",
            p.base.display(),
            p.base.display()
        );
        std::fs::write(&config, yaml + &checks).unwrap();
        p.tools("1");
        sh(&p.root, &format!("git init -q -b main; {COMMIT}"));
        if remote {
            sh(&p.base, "git clone -q --bare repo origin.git");
            sh(
                &p.root,
                "git remote add origin \"$PWD/../origin.git\"; git fetch -q origin",
            );
        }
        p
    }

    fn tools(&self, version: &str) {
        std::fs::write(self.base.join("tools"), version).unwrap();
    }

    fn answer(&self, name: &str, v: Value) {
        std::fs::write(self.base.join(format!("gh/{name}.json")), v.to_string()).unwrap();
    }

    fn lines(&self, file: &str) -> usize {
        let text = std::fs::read_to_string(self.base.join(file)).unwrap_or_default();
        text.lines().count()
    }

    fn run(&self, dir: &Path, args: &[&str]) -> (Value, bool) {
        let path = std::env::var("PATH").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(dir)
            .env(
                "PATH",
                format!("{}:{path}", self.base.join("bin").display()),
            )
            .env("POPSICLE_HOME", self.base.join("home"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), out.status.success())
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (v, ok) = self.run(&self.root, args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn issue(&self, product: &str) -> String {
        let args = format!(
            "issue create --type technical --title t --product {product} --pipeline deliver"
        );
        let v = self.ok(&args.split(' ').collect::<Vec<_>>());
        v["key"].as_str().unwrap().into()
    }

    /// Take an issue up to joint acceptance; where.
    fn work(&self, key: &str) -> PathBuf {
        let v = self.ok(&["issue", "start", key]);
        let dir = PathBuf::from(v["worktree_path"].as_str().unwrap());
        sh(&dir, COMMIT);
        let run = v["run_id"].as_str().unwrap();
        let args = ["pipeline", "stage", "complete", "verify", "--run", run];
        assert!(!self.run(&dir, &args).1, "it waits for the others");
        dir
    }

    fn done(&self) -> Topic {
        let issues = [self.issue("demo"), self.issue("demo")];
        let made = self.ok(&["topic", "create", "T", "--issues", &issues.join(",")]);
        let id = made["topic"]["id"].as_str().unwrap().to_string();
        self.work(&issues[0]);
        let dir = self.work(&issues[1]);
        self.ok(&["topic", "verify", &id]);
        for key in &issues {
            self.ok(&["issue", "close", key]);
        }
        Topic { id, dir, issues }
    }

    fn next(&self) -> Value {
        self.ok(&["next"])["next_work"].clone()
    }

    fn wrapup(&self, target: &str) -> Value {
        self.run(&self.root, &["wrapup", target]).0["wrapup"].clone()
    }

    /// The phase everybody agrees on, as the topic itself has it.
    fn phase(&self, t: &Topic) -> String {
        let list = self.ok(&["topic", "list"])["topics"].clone();
        let listed = list[0]["delivery"]["phase"].clone();
        let code = list[0]["delivery"]["reason"]["code"].clone();
        let next = self.ok(&["next", "--topic", &t.id])["next_work"].clone();
        let of_next = match next["answer"].as_str().unwrap() {
            "do" => next["offer"]["reason"]["code"].clone(),
            "wait" => next["waiting"][0]["reason"]["code"].clone(),
            other => json!(other),
        };
        assert_eq!(of_next, code, "{next} and {list}");
        listed.as_str().unwrap().into()
    }

    /// What `wrapup` says after asking GitHub; the topic has to agree.
    fn asked(&self, t: &Topic) -> (String, Value) {
        let step = self.wrapup(&t.id)["step"].clone();
        let phase = step["phase"].as_str().unwrap().to_string();
        assert_eq!(self.phase(t), phase);
        (phase, step)
    }

    fn pull(&self, t: &Topic, more: Value) {
        self.answer("pulls", json!([{ "number": 5 }]));
        let mut pull = json!({
            "number": 5, "html_url": "https://github.invalid/5", "state": "open",
            "merged": false, "commits": 1, "user": {"login": "mia"},
            "head": {"sha": sh(&t.dir, "git rev-parse HEAD")},
        });
        for (k, v) in more.as_object().unwrap() {
            pull[k] = v.clone();
        }
        self.answer("pull", pull);
    }

    fn checks(&self, status: &str, conclusion: Value) {
        self.answer(
            "checks",
            json!({"check_runs": [{"name": "ci", "status": status, "conclusion": conclusion}]}),
        );
    }
}

fn command(next: &Value) -> &str {
    next["offer"]["command"]
        .as_str()
        .unwrap_or_else(|| panic!("{next}"))
}

/// What happened on 2026-12-31: every member closed, the joint acceptance on
/// an older commit, nothing pushed, no pull request.
#[test]
fn a_topic_whose_issues_are_closed_says_what_is_left() {
    let p = Project::new("left", "", true);
    let t = p.done();
    assert_eq!(p.phase(&t), "pushing");
    sh(&t.dir, COMMIT);

    let next = p.next();
    assert_eq!(command(&next), format!("popsicle topic verify {}", t.id));
    assert_eq!(next["offer"]["reason"]["code"], "outdated");
    assert_eq!(next["offer"]["reason"]["args"]["commits"], 1);
    assert_eq!(p.phase(&t), "reverifying");
    let shown = p.ok(&["topic", "show", &t.id])["topic"].clone();
    assert_eq!(shown["last_verification"]["status"], "passed");
    assert_eq!(shown["last_verification"]["applies"], false);
    assert_eq!(shown["ready_to_verify"], true);
    assert_eq!(shown["pull_request"]["state"], "none");
    let w = p.wrapup(&t.id);
    assert_eq!(w["finished"], false);
    let verified = w["items"].as_array().unwrap();
    let verified = verified.iter().find(|i| i["what"] == "verified").unwrap();
    assert_eq!(verified["answer"], "bad", "{w}");

    // A change that is not committed comes first: nothing can be verified.
    std::fs::write(t.dir.join("left"), "x").unwrap();
    assert_eq!(p.phase(&t), "committing");
    std::fs::remove_file(t.dir.join("left")).unwrap();

    p.ok(&["topic", "verify", &t.id]);
    let (phase, step) = p.asked(&t);
    assert_eq!(phase, "pushing");
    assert_eq!(step["outward"], true);
    assert_eq!(
        step["command"],
        format!("git push -u origin topic/{}", t.id)
    );
    let listed = p.ok(&["topic", "list"])["topics"][0].clone();
    assert_eq!(listed["last_verification"]["applies"], true);
    assert_eq!(listed["ready_to_verify"], false, "it has a result already");
}

/// What leaves this machine is named, and never given as the command to run.
#[test]
fn a_push_waits_for_the_users_word() {
    let p = Project::new("outward", "", true);
    let t = p.done();
    let v = p.ok(&["next"]);
    assert_eq!(v["next_work"]["offer"]["outward"], true);
    assert_eq!(v["next"], format!("popsicle wrapup {}", t.id));
    let events = p.ok(&["events"])["events"].clone();
    let ready = events.as_array().unwrap().iter();
    let ready: Vec<_> = ready.filter(|e| e["kind"] == "ready").collect();
    assert_eq!(ready.len(), 1);
    assert!(ready[0].get("command").is_none(), "{events}");
    assert!(sh(&p.root, "git ls-remote origin").lines().count() < 3);
}

#[test]
fn a_delivery_goes_from_the_push_to_the_end_one_step_at_a_time() {
    let p = Project::new("steps", "", true);
    let t = p.done();
    sh(&t.dir, "git push -q -u origin HEAD");

    // `next` answers at once: it asks nobody, and says that nobody was asked.
    let before = p.lines("gh/asked");
    assert_eq!(p.phase(&t), "unknown");
    assert_eq!(command(&p.next()), format!("popsicle wrapup {}", t.id));
    assert_eq!(p.lines("gh/asked"), before);

    assert_eq!(p.asked(&t).0, "opening");
    assert_eq!(p.next()["offer"]["outward"], true);

    p.pull(&t, json!({}));
    p.checks("in_progress", Value::Null);
    let (phase, step) = p.asked(&t);
    assert_eq!((phase.as_str(), &step["waits"]), ("checking", &json!(true)));
    assert_eq!(p.next()["answer"], "wait");
    assert_eq!(p.next()["waiting"][0]["topic"], t.id.as_str());
    p.checks("completed", json!("failure"));
    let (phase, step) = p.asked(&t);
    assert_eq!(
        (phase.as_str(), &step["waits"]),
        ("checking", &json!(false))
    );
    assert_eq!(step["reason"]["code"], "checks_failed");

    p.checks("completed", json!("success"));
    p.pull(&t, json!({"mergeable_state": "blocked"}));
    assert_eq!(p.asked(&t).0, "reviewing");
    p.pull(&t, json!({"mergeable_state": "dirty"}));
    assert_eq!(p.asked(&t).1["reason"]["code"], "conflicts");
    p.pull(&t, json!({"mergeable_state": "clean"}));
    assert_eq!(p.asked(&t).1["reason"]["code"], "may_merge");
    p.answer("repository", json!({"permissions": {"push": false}}));
    let (phase, step) = p.asked(&t);
    assert_eq!(phase, "merging");
    assert_eq!(step["reason"]["code"], "may_not_merge");

    p.pull(&t, json!({"state": "closed"}));
    assert_eq!(p.asked(&t).1["reason"]["code"], "pull_closed");

    // It does not answer: not good, and not what it said last.
    std::fs::write(p.base.join("gh/offline"), "").unwrap();
    let (phase, step) = p.asked(&t);
    assert_eq!(phase, "unknown");
    assert_eq!(step["reason"]["code"], "remote_unknown");
    assert_eq!(p.next()["answer"], "wait");
    std::fs::remove_file(p.base.join("gh/offline")).unwrap();

    p.pull(&t, json!({"state": "closed", "merged": true}));
    assert_eq!(p.asked(&t).0, "closing");
    assert_eq!(p.wrapup(&t.id)["finished"], true);
    assert_eq!(command(&p.next()), format!("popsicle topic close {}", t.id));

    // A commit after the merge is not in it.
    sh(&t.dir, COMMIT);
    assert_eq!(p.phase(&t), "reverifying");
    p.ok(&["topic", "verify", &t.id]);
    sh(&t.dir, "git push -q origin HEAD");
    assert_eq!(p.next()["offer"]["reason"]["code"], "asked_before");
    let w = p.wrapup(&t.id);
    assert_eq!(w["step"]["reason"]["code"], "after_merge", "{w}");
    assert_eq!(w["finished"], false);
    p.pull(&t, json!({"state": "closed", "merged": true}));
    assert_eq!(p.asked(&t).0, "closing");

    p.ok(&["topic", "close", &t.id]);
    assert_eq!(p.next()["answer"], "none");
    assert_eq!(p.wrapup(&t.id)["step"]["phase"], "delivered");
}

/// Other tools, or another command: the old result says nothing any more.
#[test]
fn a_result_of_another_environment_or_command_does_not_count() {
    let p = Project::new("other", "  delivery: local\n", true);
    let t = p.done();
    assert_eq!(p.phase(&t), "closing");
    p.tools("2");
    assert_eq!(p.phase(&t), "reverifying");
    let why = p.next()["offer"]["reason"]["args"]["why"].clone();
    assert_eq!(why[0]["code"], "other_environment", "{why}");
    // `topic verify` goes by the same: it runs once more, and then it counts.
    let ran = p.lines("accepts");
    let v = p.ok(&["topic", "verify", &t.id])["verification"].clone();
    assert_eq!(v["executed"], true);
    assert_eq!(p.lines("accepts"), ran + 1);
    assert_eq!(p.phase(&t), "closing");
}

#[test]
fn members_that_join_or_fail_change_what_is_left() {
    let p = Project::new("members", "  delivery: local\n", true);
    let t = p.done();
    let late = p.issue("other");
    p.ok(&["topic", "add", &t.id, "--issue", &late]);
    assert_eq!(command(&p.next()), format!("popsicle issue start {late}"));
    let listed = p.ok(&["topic", "list"])["topics"][0].clone();
    assert_eq!(listed["delivery"]["phase"], "unfinished");

    let dir = p.work(&late);
    assert_eq!(dir, t.dir);
    assert_eq!(p.phase(&t), "reverifying");
    std::fs::write(dir.join("broken"), "x").unwrap();
    sh(&dir, COMMIT);
    assert!(!p.run(&p.root, &["topic", "verify", &t.id]).1);
    let next = p.next();
    assert_eq!(next["offer"]["reason"]["code"], "joint_failed", "{next}");
    std::fs::remove_file(dir.join("broken")).unwrap();
    sh(&dir, COMMIT);
    p.ok(&["topic", "verify", &t.id]);
    assert_eq!(command(&p.next()), format!("popsicle issue close {late}"));
    p.ok(&["issue", "close", &late]);
    assert_eq!(p.phase(&t), "closing");

    // Taken out again: the other product no longer has to be verified.
    assert_eq!(t.issues.len(), 2);
    p.ok(&["topic", "remove", &t.id, "--issue", &late]);
    assert_eq!(p.phase(&t), "closing");
}

/// Nobody is sent to GitHub by a project that does not use it.
#[test]
fn a_project_says_how_it_delivers() {
    for (tag, workflow, remote, phases) in [
        ("push", "  delivery: push\n", true, ["pushing", "closing"]),
        ("local", "", false, ["closing", "closing"]),
    ] {
        let p = Project::new(tag, workflow, remote);
        let t = p.done();
        assert_eq!(p.asked(&t).0, phases[0], "{tag}");
        if remote {
            sh(&t.dir, "git push -q -u origin HEAD");
        }
        assert_eq!(p.asked(&t).0, phases[1], "{tag}");
        let w = p.wrapup(&t.id);
        assert_eq!(w["finished"], true, "{w}");
        assert_eq!(p.lines("gh/asked"), 0);
        let shown = p.ok(&["topic", "show", &t.id])["topic"].clone();
        assert_eq!(shown["pull_request"]["state"], "not_used");
        p.ok(&["topic", "close", &t.id]);
        assert_eq!(p.next()["answer"], "none");
    }
}

/// An issue on its own goes the way it always went.
#[test]
fn a_single_issue_is_offered_as_before() {
    let p = Project::new("single", "", true);
    let key = p.issue("demo");
    assert_eq!(command(&p.next()), format!("popsicle issue start {key}"));
    let v = p.ok(&["issue", "start", &key, "--worktree"]);
    let dir = PathBuf::from(v["worktree_path"].as_str().unwrap());
    let run = v["run_id"].as_str().unwrap();
    sh(&dir, COMMIT);
    let args = ["pipeline", "stage", "complete", "verify", "--run", run];
    assert!(p.run(&dir, &args).1);
    assert_eq!(command(&p.next()), format!("popsicle issue close {key}"));
    p.ok(&["issue", "close", &key]);
    assert_eq!(p.next()["answer"], "none");
    let w = p.wrapup(&key);
    assert_eq!(w["step"]["phase"], "pushing");
    assert_eq!(w["notes"], json!([]));
    sh(&dir, COMMIT);
    let w = p.wrapup(&key);
    let note = w["notes"][0].as_str().unwrap();
    assert!(note.contains("1 commit(s) before the last one"), "{w}");
}
