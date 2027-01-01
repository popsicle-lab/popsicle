//! Decisions, events, the wrap-up and traces through the real binary
//! (PDR-026, `cli-ux/coordination`). `gh` is a script that answers from files.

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
[ -e "$d/offline" ] && echo "no network" >&2 && exit 1
case "$*" in
  "repo view"*) echo '{"nameWithOwner":"us/ours","defaultBranchRef":{"name":"main"}}' ;;
  *"pulls?"*) cat "$d/pulls.json" ;;
  *commits/*/pulls) cat "$d/by_commit.json" ;;
  *commits*) cat "$d/commits.json" ;;
  *reviews*) cat "$d/reviews.json" ;;
  *pulls/*) cat "$d/pull.json" ;;
  *repos/us/ours) echo '{"permissions":{"push":false}}' ;;
  *) echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;
esac
"#;

impl Project {
    fn new(tag: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("coordination-{tag}"));
        for d in ["gh", "bin"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let base = base.canonicalize().unwrap();
        let root = base.join("repo");
        for dir in ["products/demo", ".popsicle/pipelines"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let gh = base.join("bin/gh");
        std::fs::write(&gh, GH).unwrap();
        std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        let p = Self { base, root };
        std::fs::write(
            p.root.join(".popsicle/pipelines/one.pipeline.yaml"),
            "name: one\ndescription: d\nstages:\n  - {name: work, description: d, gate: [check: unit]}\n",
        )
        .unwrap();
        p.ok(&["init"]);
        p.configure(
            "checks:\n  unit: {run: \"[ ! -e found ] || cp found/*.json {evidence_dir}/\"}\n",
        );
        sh(&p.root, "git init -q -b main");
        sh(&p.root, COMMIT);
        // Something to have pushed to.
        sh(&p.base, "git clone -q --bare repo origin.git");
        sh(
            &p.root,
            "git remote add origin \"$PWD/../origin.git\"; git fetch -q origin",
        );
        p
    }

    fn configure(&self, more: &str) {
        let config = self.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config).unwrap() + more;
        std::fs::write(&config, yaml).unwrap();
    }

    fn answer(&self, name: &str, v: Value) {
        std::fs::write(self.base.join(format!("gh/{name}.json")), v.to_string()).unwrap();
    }

    fn run_as(&self, dir: &Path, session: Option<&str>, args: &[&str]) -> (Value, bool) {
        let path = std::env::var("PATH").unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_popsicle"));
        command
            .args(args)
            .args(["--format", "json"])
            .current_dir(dir)
            .env(
                "PATH",
                format!("{}:{path}", self.base.join("bin").display()),
            )
            .env("POPSICLE_HOME", self.base.join("home"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION");
        if let Some(session) = session {
            command.env("POPSICLE_SESSION", session);
        }
        let out = command.output().unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), out.status.success())
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (v, ok) = self.run_as(&self.root, None, args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn fails(&self, args: &[&str]) -> String {
        let (v, ok) = self.run_as(&self.root, None, args);
        assert!(!ok, "popsicle {args:?} should fail: {v}");
        v["message"].as_str().unwrap().to_string()
    }

    fn issue(&self, title: &str) -> String {
        let args = [
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            title,
            "--product",
            "demo",
            "--pipeline",
            "one",
        ];
        self.ok(&args)["key"].as_str().unwrap().into()
    }

    fn next(&self) -> Value {
        self.ok(&["next"])["next_work"].clone()
    }

    fn events(&self, since: u64) -> (Vec<(String, String)>, u64) {
        let v = self.ok(&["events", "--since", &since.to_string()]);
        let events = v["events"].as_array().unwrap();
        let events = events.iter().map(|e| {
            let text = |k: &str| e[k].as_str().unwrap_or("").to_string();
            (text("kind"), text("issue"))
        });
        (
            events.collect(),
            v["last"].as_str().unwrap().parse().unwrap(),
        )
    }

    fn wrapup(&self, target: &str) -> Value {
        self.run_as(&self.root, None, &["wrapup", target]).0["wrapup"].clone()
    }
}

fn answers(wrapup: &Value) -> Vec<(String, String)> {
    let items = wrapup["items"].as_array().unwrap();
    let text = |v: &Value| v.as_str().unwrap().to_string();
    items
        .iter()
        .map(|i| (text(&i["what"]), text(&i["answer"])))
        .collect()
}

#[test]
fn an_open_question_holds_up_its_issue_and_nothing_else() {
    let p = Project::new("decision");
    let (a, b, c) = (p.issue("a"), p.issue("b"), p.issue("c"));
    let run = p.ok(&["issue", "start", &a])["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    let ask = [
        "decision",
        "ask",
        "Which format?",
        "--issue",
        &format!("{a},{b}"),
        "--option",
        "json",
        "--option",
        "yaml",
    ];
    let (v, _) = p.run_as(&p.root, Some("s1"), &ask);
    let id = v["decision"]["id"].as_str().unwrap().to_string();

    let complete = ["pipeline", "stage", "complete", "work", "--run", &run];
    assert!(p.fails(&complete).contains("Which format?"));
    assert!(p.fails(&["issue", "start", &b]).contains(&id));
    let next = p.next();
    assert_eq!(next["offer"]["issue"], c.as_str());
    let waiting = next["waiting"].as_array().unwrap();
    assert!(
        waiting.len() == 2
            && waiting
                .iter()
                .all(|w| w["why"].as_str().unwrap().contains(&id))
    );
    let inbox = p.ok(&["decision", "list"]);
    assert_eq!(inbox["decisions"][0]["standing"], "asked");

    // Put off is not decided; it comes back when `c` is closed.
    assert!(p
        .fails(&["decision", "shelve", &id, "--reason", "later"])
        .contains("when"));
    p.ok(&[
        "decision",
        "shelve",
        &id,
        "--reason",
        "after c",
        "--until-issue",
        &c,
    ]);
    assert!(p.fails(&["issue", "start", &b]).contains("shelved until"));
    let (_, seen) = p.events(0);
    p.ok(&["issue", "close", &c, "--no-run", "not needed"]);
    let (events, _) = p.events(seen);
    assert_eq!(events, [("decision_due".to_string(), a.clone())]);
    p.ok(&["decision", "resume", &id]);

    let answer = |session, option: &str| {
        let args = [
            "decision", "answer", &id, "--option", option, "--by", "mia", "--reason", "r",
        ];
        p.run_as(&p.root, session, &args)
    };
    assert!(!answer(None, "3").1, "there is no third option");
    let (v, ok) = answer(Some("s1"), "2");
    assert!(ok, "{v}");
    assert_eq!(v["decision"]["chosen"], "yaml");
    assert_eq!(v["decision"]["self_answered"], true);
    assert!(!answer(None, "1").1, "what is decided stays");
    p.ok(&complete);
    p.ok(&["issue", "start", &b]);
    // Asking again is the way to change it.
    let again = [
        "decision",
        "ask",
        "Format, again?",
        "--supersedes",
        &id,
        "--not-blocking",
    ];
    let v = p.ok(&[&again[..], &["--issue", &b]].concat());
    let other = v["decision"]["id"].as_str().unwrap();
    let args = [
        "decision", "answer", other, "--other", "toml", "--by", "mia",
    ];
    let v = p.ok(&args);
    assert_eq!(
        (&v["decision"]["chosen"], &v["decision"]["choice"]),
        (&json!("toml"), &json!(1))
    );
    assert_eq!(v["decision"]["self_answered"], false);
}

#[test]
fn a_tool_reads_on_from_where_it_was() {
    let p = Project::new("events");
    let a = p.issue("a");
    let run = p.ok(&["issue", "start", &a])["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    let (first, last) = p.events(0);
    assert_eq!(first, [("ready".to_string(), a.clone())]);
    assert_eq!(p.events(last), (vec![], last), "nothing happened");
    assert_eq!(
        p.events(0).0.len(),
        1,
        "and what happened can be read again"
    );

    p.ok(&["pipeline", "stage", "complete", "work", "--run", &run]);
    let b = p.issue("b");
    let (new, end) = p.events(last);
    // Closing `a` is what is left of it.
    let expected = [("ready", &a), ("ready", &b), ("check_finished", &a)];
    let expected = expected.map(|(k, i)| (k.to_string(), i.clone()));
    assert_eq!(new, expected);
    assert!(p
        .fails(&["events", "--since", "99"])
        .contains("no event 99"));

    // Waiting ends with the event, not with the time.
    let clock = std::time::Instant::now();
    let end = end.to_string();
    let args = ["events", "--since", &end, "--wait", "30"];
    let (v, c) = std::thread::scope(|s| {
        let waiting = s.spawn(|| p.ok(&args));
        std::thread::sleep(std::time::Duration::from_millis(500));
        let c = p.issue("c");
        (waiting.join().unwrap(), c)
    });
    assert_eq!(v["events"][0]["kind"], "ready", "{v}");
    assert_eq!(v["events"][0]["issue"], c.as_str());
    assert!(clock.elapsed().as_secs() < 20);
}

#[test]
fn a_delivery_is_finished_when_github_says_so() {
    let p = Project::new("wrapup");
    p.configure("");
    let config = p.root.join(".popsicle/project.yaml");
    let yaml = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        yaml.replace("workflow:\n", "workflow:\n  independent_review: true\n"),
    )
    .unwrap();
    sh(&p.root, COMMIT);
    sh(&p.root, "git push -q origin main");
    let a = p.issue("a");
    let v = p.ok(&["issue", "start", &a, "--worktree"]);
    let dir = PathBuf::from(v["worktree_path"].as_str().unwrap());
    let run = v["run_id"].as_str().unwrap();
    p.answer("pulls", json!([]));

    let w = p.wrapup(&a);
    assert_eq!(w["finished"], false);
    let bad = |w: &Value| -> Vec<String> {
        let all = answers(w).into_iter().filter(|(_, a)| a != "good");
        all.map(|(what, _)| what).collect()
    };
    assert_eq!(bad(&w), ["stages", "merged", "permission", "reviewed"]);
    p.run_as(
        &dir,
        None,
        &["pipeline", "stage", "complete", "work", "--run", run],
    );
    std::fs::write(dir.join("left"), "x").unwrap();
    assert!(bad(&p.wrapup(&a)).contains(&"committed".to_string()));
    sh(&dir, COMMIT);
    assert!(bad(&p.wrapup(&a)).contains(&"pushed".to_string()));
    sh(&dir, "git push -q origin HEAD");
    let head = sh(&dir, "git rev-parse HEAD");

    let pull =
        |merged: bool| {
            p.answer("pulls", json!([{ "number": 5 }]));
            p.answer("pull", json!({
            "number": 5, "html_url": "https://github.invalid/5", "merged": merged, "commits": 1,
            "head": {"sha": head}, "user": {"login": "mia"},
        }));
        };
    let review =
        |login: &str, kind: &str, commit: &str| {
            p.answer("reviews", json!([{
            "state": "APPROVED", "commit_id": commit, "user": {"login": login, "type": kind},
        }]));
        };
    p.answer("commits", json!([{ "author": {"login": "agent"} }]));
    pull(false);
    review("mia", "User", &head);
    assert_eq!(bad(&p.wrapup(&a)), ["merged", "permission", "reviewed"]);
    pull(true);
    for (login, kind, commit) in [
        ("mia", "User", head.as_str()),
        ("agent", "User", &head),
        ("robot", "Bot", &head),
        ("noor", "User", "older"),
    ] {
        review(login, kind, commit);
        assert_eq!(bad(&p.wrapup(&a)), ["reviewed"], "{login}");
    }
    review("noor", "User", &head);
    let w = p.wrapup(&a);
    assert_eq!(w["finished"], true, "{w}");

    // An open question, and a GitHub that does not answer.
    let ask = [
        "decision",
        "ask",
        "Keep it?",
        "--issue",
        &a,
        "--not-blocking",
    ];
    p.ok(&ask);
    assert_eq!(bad(&p.wrapup(&a)), ["decided"]);
    std::fs::write(p.base.join("gh/offline"), "").unwrap();
    let w = p.wrapup(&a);
    assert!(
        answers(&w).contains(&("merged".into(), "unknown".into())),
        "{w}"
    );
    assert_eq!(w["finished"], false);
}

/// The delivery that follows a specification in the same directory.
#[test]
fn a_run_in_the_directory_of_another_is_looked_up_by_its_commit() {
    let p = Project::new("second");
    let (a, b) = (p.issue("a"), p.issue("b"));
    let v = p.ok(&["issue", "start", &a, "--worktree"]);
    let dir = PathBuf::from(v["worktree_path"].as_str().unwrap());
    let branch = sh(&dir, "git symbolic-ref --short HEAD");
    let first = v["run_id"].as_str().unwrap();
    let complete = |run: &str| {
        let args = ["pipeline", "stage", "complete", "work", "--run", run];
        p.run_as(&dir, None, &args).1
    };
    assert!(complete(first));
    let (v, ok) = p.run_as(&dir, None, &["issue", "start", &b]);
    assert!(ok, "{v}");
    sh(&dir, COMMIT);
    assert!(complete(v["run_id"].as_str().unwrap()));
    sh(&dir, "git push -q origin HEAD");

    // Nobody knows the commit: the main checkout must not answer for it.
    let why = p.fails(&["wrapup", &b]);
    assert!(why.contains("cannot tell which branch"), "{why}");
    p.answer(
        "by_commit",
        json!([
            { "number": 9, "head": {"ref": "later"} },
            { "number": 5, "head": {"ref": branch} },
        ]),
    );
    p.answer("commits", json!([{ "author": {"login": "agent"} }]));
    p.answer("reviews", json!([]));
    p.answer(
        "pull",
        json!({
            "number": 5, "html_url": "https://github.invalid/5", "merged": true, "commits": 1,
            "head": {"sha": sh(&dir, "git rev-parse HEAD")}, "user": {"login": "mia"},
        }),
    );
    let w = p.wrapup(&b);
    assert_eq!(
        (&w["finished"], &w["branch"]),
        (&json!(true), &json!(branch)),
        "{w}"
    );
    assert_eq!(w["directory"], dir.to_str().unwrap());
    std::fs::write(dir.join("left"), "").unwrap();
    assert_eq!(p.wrapup(&b)["finished"], false);
}

#[test]
fn traces_are_evidence_of_their_own() {
    let p = Project::new("traces");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/intent");
    let found = p.root.join("found");
    let put = |names: &[&str], change: &dyn Fn(&mut Value)| {
        let _ = std::fs::remove_dir_all(&found);
        std::fs::create_dir_all(&found).unwrap();
        for name in names {
            let text = std::fs::read_to_string(fixtures.join(name)).unwrap();
            let mut v: Value = serde_json::from_str(&text).unwrap();
            v["file"] = "products/demo/intents/estop.intent".into();
            change(&mut v);
            let file = name.rsplit('/').next().unwrap();
            std::fs::write(found.join(file), v.to_string()).unwrap();
        }
        sh(&p.root, COMMIT);
    };
    let run = |title: &str| {
        let key = p.issue(title);
        p.ok(&["issue", "start", &key])["run_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let complete = |run: &str| {
        let args = ["pipeline", "stage", "complete", "work", "--run", run];
        let (v, ok) = p.run_as(&p.root, None, &args);
        let status = p.ok(&["pipeline", "status", "--run", run]);
        let check = status["checks"].as_array().unwrap().last().unwrap().clone();
        (ok, v["message"].as_str().unwrap_or("").to_string(), check)
    };
    let a = run("a");
    // The model goes wrong, and nothing was left out on purpose.
    put(&["explore-violated.json"], &|v| v["without"] = json!([]));
    let (ok, why, check) = complete(&a);
    assert!(!ok && why.contains("2 counterexample(s)"), "{why}");
    assert_eq!(check["traces"]["explorations"][0]["verdict"], "violated");
    // The implementation goes wrong the same way.
    put(
        &["explore-violated.json", "replay-reproduced.json"],
        &|_| {},
    );
    assert!(complete(&a).1.contains("goes wrong the same way"));
    put(&["explore-none.json"], &|v| v["schema_version"] = json!(9));
    assert!(complete(&a).1.contains("version 9"));

    // A replay that could not be set up is neither: it does not pass.
    put(&["origin/replay-setup-failed.json"], &|_| {});
    let (ok, why, _) = complete(&a);
    assert!(!ok && why.contains("the replay ended as error"), "{why}");

    put(
        &[
            "explore-none.json",
            "explore-violated.json",
            "replay-clean.json",
        ],
        &|_| {},
    );
    let (ok, why, check) = complete(&a);
    assert!(ok, "{why}");
    assert!(check.get("acceptance").is_none() && check.get("clauses").is_none());
    let t = p.ok(&["product", "traces", "demo"])["traces"].clone();
    let searches = t["searches"].as_array().unwrap();
    assert_eq!(searches.len(), 2);
    let broken = searches
        .iter()
        .find(|s| s["verdict"] == "violated")
        .unwrap();
    assert_eq!(
        broken["counterexamples"][0]["steps"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(broken["source"]["current"], true);
    let replayed = &broken["replayed"][0];
    assert_eq!(replayed["same_model"], true);
    assert_eq!(replayed["replays"][0]["verdict"], "not-reproduced");

    // A replay of another version of the model is not about this one.
    put(&["explore-violated.json", "replay-clean.json"], &|v| {
        if v["kind"] == "intent.replay" {
            v["fingerprint"] = "sha256:0".into();
        }
    });
    let b = run("b");
    assert!(complete(&b).0);
    let t = p.ok(&["product", "traces", "demo"])["traces"].clone();
    let searches = t["searches"].as_array().unwrap();
    let broken = searches
        .iter()
        .find(|s| s["verdict"] == "violated")
        .unwrap();
    assert_eq!(broken["replayed"][0]["same_model"], false);
}
