//! Three issues, one delivery, through the real binary (PDR-023,
//! `cli-ux/topic`). `B` waits for `A`; `C` is independent.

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

const PIPELINE: &str = "name: deliver\ndescription: d\nstages:\n  - name: implement\n    description: d\n    gate: [check: unit]\n  - name: verify\n    description: d\n    depends_on: [implement]\n    gate: [check: accept]\n  - name: docs\n    description: d\n    skill: living-doc-author\n    depends_on: [verify]\n";

fn sh(dir: &Path, script: &str) {
    let ok = Command::new("sh")
        .args(["-ec", script])
        .current_dir(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "{script}");
}

const COMMIT: &str =
    "git add -A; git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -m c";

impl Project {
    fn new(tag: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("topic-{tag}"));
        std::fs::create_dir_all(&base).unwrap();
        let base = base.canonicalize().unwrap();
        let root = base.join("repo");
        for dir in ["products/demo/tasks/daily-ops", ".popsicle/pipelines"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let p = Self { base, root };
        std::fs::write(
            p.root.join(".popsicle/pipelines/deliver.pipeline.yaml"),
            PIPELINE,
        )
        .unwrap();
        for name in ["A", "B", "C"] {
            let task = format!("---\ntask_id: T-DE-000{name}\nslug: {name}\ntitle: \"{name}\"\njourney_stage: daily-ops\nrelated_intents:\n  - \"demo/orders#{name}\"\n---\n\n# {name}\n");
            let file = format!("products/demo/tasks/daily-ops/T-DE-000{name}-x.md");
            std::fs::write(p.root.join(file), task).unwrap();
        }
        p.ok(&p.root, &["init"]);
        let config = p.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config).unwrap()
            + &format!(
                "checks:\n  unit: {{run: \"echo x >> {b}/units\"}}\n  accept: {{run: \"echo x >> {b}/accepts; cp report.json {{evidence_dir}}/r.json\"}}\n",
                b = p.base.display()
            );
        std::fs::write(&config, yaml).unwrap();
        p.report(&p.root, "passed", "passed", "passed");
        sh(&p.root, &format!("git init -q -b main; {COMMIT}"));
        p
    }

    /// What the acceptance finds in `dir` for the three issues' clauses.
    fn report(&self, dir: &Path, a: &str, b: &str, c: &str) {
        let clause = |id: &str, status: &str| json!({"id": id, "status": status, "gap": null});
        let report = json!({
            "kind": "intent.acceptance_report", "schema_version": 2,
            "tool": {"name": "intent", "version": "0.6.0"},
            "file": "products/demo/intents/orders.intent",
            "sources": [{"kind": "binding", "file": "report.json"}],
            "clauses": [clause("A/x", a), clause("B/x", b), clause("C/x", c), clause("Old/x", "passed")],
            "gate": {"mode": "lenient", "expect": "pass", "verdict": "pass"},
        });
        std::fs::write(dir.join("report.json"), report.to_string()).unwrap();
    }

    fn run(&self, dir: &Path, args: &[&str]) -> (Value, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(dir)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), out.status.success())
    }

    fn ok(&self, dir: &Path, args: &[&str]) -> Value {
        let (v, ok) = self.run(dir, args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn fails(&self, dir: &Path, args: &[&str], category: &str) -> String {
        let (v, ok) = self.run(dir, args);
        assert!(!ok, "popsicle {args:?} should fail: {v}");
        assert_eq!(v["category"], category, "{v}");
        v["message"].as_str().unwrap().to_string()
    }

    fn issue(&self, name: &str) -> String {
        let task = format!("T-DE-000{name}");
        let args = [
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            name,
            "--product",
            "demo",
            "--pipeline",
            "deliver",
            "--tasks",
            &task,
        ];
        self.ok(&self.root, &args)["key"].as_str().unwrap().into()
    }

    fn start(&self, key: &str) -> (String, PathBuf) {
        let v = self.ok(&self.root, &["issue", "start", key]);
        let text = |k: &str| v[k].as_str().unwrap().to_string();
        (text("run_id"), text("worktree_path").into())
    }

    fn next(&self) -> Value {
        self.ok(&self.root, &["next"])["next_work"].clone()
    }

    fn count(&self, file: &str) -> usize {
        std::fs::read_to_string(self.base.join(file))
            .unwrap_or_default()
            .lines()
            .count()
    }

    /// Do what an issue can do before joint acceptance.
    fn ready(&self, dir: &Path, run: &str) {
        self.ok(
            dir,
            &["pipeline", "stage", "complete", "implement", "--run", run],
        );
        let why = self.fails(
            dir,
            &["pipeline", "stage", "complete", "verify", "--run", run],
            "pending",
        );
        assert!(why.contains("ready"), "{why}");
    }
}

fn command(next: &Value) -> &str {
    next["offer"]["command"]
        .as_str()
        .unwrap_or_else(|| panic!("{next}"))
}

#[test]
fn three_issues_are_delivered_with_one_acceptance() {
    let p = Project::new("three");
    let (a, b, c) = (p.issue("A"), p.issue("B"), p.issue("C"));
    p.ok(&p.root, &["issue", "depend", &b, "--on", &a]);
    let why = p.fails(&p.root, &["issue", "depend", &a, "--on", &b], "topic");
    assert!(why.contains("circle"), "{why}");
    let issues = format!("{a},{b},{c}");
    let t = p.ok(&p.root, &["topic", "create", "Orders", "--issues", &issues]);
    let topic = t["topic"]["id"].as_str().unwrap().to_string();

    // B is not offered and cannot be forced.
    let next = p.next();
    assert_eq!(command(&next), format!("popsicle issue start {a}"));
    assert_eq!(next["others"][0]["issue"], c.as_str());
    assert_eq!(next["waiting"][0]["issue"], b.as_str());
    p.fails(&p.root, &["issue", "start", &b], "topic");

    // A and C share the directory, one at a time.
    let (ra, dir) = p.start(&a);
    let why = p.fails(&p.root, &["issue", "start", &c], "directory");
    assert!(why.contains(&a), "{why}");
    let next = p.next();
    assert_eq!(command(&next), format!("popsicle pipeline next --run {ra}"));
    assert!(next["waiting"].to_string().contains("is writing in"));
    p.ready(&dir, &ra);

    // Now B may start: A has done all it can before joint acceptance.
    let (rb, dir_b) = p.start(&b);
    assert_eq!(dir, dir_b);
    p.report(&dir, "passed", "failed", "passed");
    sh(&dir, COMMIT);
    p.ready(&dir, &rb);
    let why = p.fails(&p.root, &["topic", "verify", &topic], "topic");
    assert!(why.contains(&c), "{why}");
    let (rc, _) = p.start(&c);
    p.ready(&dir, &rc);
    assert_eq!((p.count("units"), p.count("accepts")), (3, 0));

    // B's clause fails: nobody completes, and B is sent back.
    assert_eq!(command(&p.next()), format!("popsicle topic verify {topic}"));
    let (v, ok) = p.run(&p.root, &["topic", "verify", &topic]);
    assert!(!ok);
    let v = &v["verification"];
    assert_eq!(v["completed"], json!([]));
    assert_eq!(v["returned"][0]["issue"], b.as_str());
    assert!(v["returned"][0]["reasons"][0]
        .as_str()
        .unwrap()
        .ends_with("#B/x"));
    assert_eq!(p.count("accepts"), 1);
    for run in [&ra, &rb, &rc] {
        assert_eq!(
            p.ok(&p.root, &["pipeline", "status", "--run", run])["current_stage"],
            "verify"
        );
    }
    let next = p.next();
    assert_eq!(command(&next), format!("popsicle pipeline next --run {rb}"));
    assert!(next["offer"]["why"].as_str().unwrap().contains("sent back"));

    // Fixed: the new commit needs a new acceptance, once for all three.
    p.report(&dir, "passed", "passed", "passed");
    sh(&dir, COMMIT);
    let verify = ["pipeline", "stage", "complete", "verify", "--run", &rb];
    p.fails(&dir, &verify, "pending");
    let v = p.ok(&p.root, &["topic", "verify", &topic])["verification"].clone();
    assert_eq!(
        (v["passed"].clone(), v["executed"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(v["completed"].as_array().unwrap().len(), 3);
    assert_eq!(p.count("accepts"), 2);
    let status = p.ok(&p.root, &["pipeline", "status", "--run", &rc]);
    let last = status["checks"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["reused_from"][0]["run_id"], topic.as_str());
    assert_eq!(status["current_stage"], "docs");

    // One document for the whole topic.
    let docs = ["pipeline", "stage", "complete", "docs", "--run"];
    assert!(
        !p.run(&dir, &[&docs[..], &[&ra]].concat()).1,
        "no document yet"
    );
    let create = [
        "doc",
        "create",
        "living-doc-author",
        "--title",
        "d",
        "--run",
        &ra,
    ];
    let doc = p.ok(&dir, &create);
    let path = doc["file_path"].as_str().unwrap();
    let text = std::fs::read_to_string(path)
        .unwrap()
        .replace("- [ ]", "- [x]");
    let filled: Vec<String> = text
        .split("[TBD")
        .enumerate()
        .map(|(i, part)| match part.split_once(']') {
            Some((_, rest)) if i > 0 => format!("done{rest}"),
            _ => part.to_string(),
        })
        .collect();
    std::fs::write(path, filled.concat()).unwrap();
    for (run, key) in [(&ra, &a), (&rb, &b), (&rc, &c)] {
        p.ok(&dir, &[&docs[..], &[run]].concat());
        p.ok(&p.root, &["issue", "close", key]);
    }
    // The issues are done and the topic is not: no remote here, so closing it is left.
    assert_eq!(command(&p.next()), format!("popsicle topic close {topic}"));
    let shown = p.ok(&p.root, &["topic", "show", &topic])["topic"].clone();
    assert_eq!(shown["pull_request"]["state"], "not_used");
    assert_eq!(shown["last_verification"]["status"], "passed");
    assert_eq!(shown["last_verification"]["applies"], true);
    p.ok(&p.root, &["topic", "close", &topic]);
    assert_eq!(p.next()["answer"], "none");
}

#[test]
fn whoever_takes_the_directory_over_is_the_one_that_delivers() {
    let p = Project::new("takeover");
    let (a, b) = (p.issue("A"), p.issue("B"));
    p.ok(
        &p.root,
        &["topic", "create", "T", "--issues", &format!("{a},{b}")],
    );
    let (ra, dir) = p.start(&a);
    p.ready(&dir, &ra);
    let (rb, same) = p.start(&b);
    assert_eq!(same, dir, "a topic has one worktree");
    // Someone takes the directory back for A while B is at it.
    p.ok(&dir, &["worktree", "take", "--run", &ra]);
    let implement = ["pipeline", "stage", "complete", "implement", "--run", &rb];
    p.fails(&dir, &implement, "directory");
    p.ok(&dir, &["worktree", "take", "--run", &rb]);
    p.ok(&dir, &implement);
    let list = p.ok(&p.root, &["worktree", "list"])["worktrees"].clone();
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
}

/// PDR-030: while a topic is open another issue can join, whatever the others
/// are at; the topic then waits for it.
#[test]
fn an_open_topic_takes_more_issues() {
    let p = Project::new("append");
    let (a, b) = (p.issue("A"), p.issue("B"));
    let made = p.ok(&p.root, &["topic", "create", "T", "--issues", &a]);
    let topic = made["topic"]["id"].as_str().unwrap().to_string();
    let (ra, dir) = p.start(&a);
    p.ready(&dir, &ra);
    p.ok(&p.root, &["topic", "add", &topic, "--issue", &b]);
    p.fails(&p.root, &["topic", "verify", &topic], "topic");

    let (rb, same) = p.start(&b);
    assert_eq!(same, dir);
    p.ready(&dir, &rb);
    let done = p.ok(&p.root, &["topic", "verify", &topic])["verification"].clone();
    assert_eq!(done["completed"], json!([a, b]), "{done}");

    // Verified already, and open still.
    let create = |extra: &[&str]| {
        let args = "issue create --type technical --title C --product demo --pipeline deliver --tasks T-DE-000C";
        [&args.split(' ').collect::<Vec<_>>()[..], extra]
            .concat()
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    };
    let run = |args: Vec<String>| {
        p.run(
            &p.root,
            &args.iter().map(String::as_str).collect::<Vec<_>>(),
        )
    };
    let (v, ok) = run(create(&["--topic", &topic, "--after", &b]));
    assert!(ok, "{v}");
    let c = v["key"].as_str().unwrap();
    let shown = p.ok(&p.root, &["issue", "show", c]);
    assert_eq!(shown["topic"]["id"], topic.as_str(), "{shown}");
    assert_eq!(shown["depends_on"], json!([b]));
    let list = p.ok(&p.root, &["issue", "list"])["issues"].clone();
    let listed = list.as_array().unwrap().iter().find(|i| i["key"] == c);
    assert_eq!(listed.unwrap()["topic"], topic.as_str());

    // The terminal form has the issue, not only its topic.
    let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
        .args(["issue", "show", c])
        .current_dir(&p.root)
        .env("POPSICLE_HOME", p.base.join("home"))
        .env_remove("POPSICLE_PROJECT")
        .env_remove("POPSICLE_SESSION")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    for line in [
        format!("key: {c}"),
        "title: C".into(),
        "status: open".into(),
        format!("topic: {topic} T"),
    ] {
        assert!(text.lines().any(|l| l == line), "{line}: {text}");
    }

    // Refused as a whole: no issue that lost its relation is left behind.
    let count = || p.ok(&p.root, &["issue", "list"])["count"].clone();
    let before = count();
    assert!(!run(create(&["--topic", "t-none"])).1);
    assert!(!run(create(&["--topic", &topic, "--after", "PROJ-99"])).1);
    assert_eq!(count(), before);

    // Members do not get a worktree of their own.
    let why = p.fails(&p.root, &["issue", "start", c, "--worktree"], "topic");
    assert!(
        why.contains("one worktree") && why.contains("topic remove"),
        "{why}"
    );

    // Someone cleaned the directory up: the branch has the work.
    sh(&dir, &format!("echo done > kept.txt; {COMMIT}"));
    std::fs::remove_dir_all(&dir).unwrap();
    p.ok(&p.root, &["issue", "depend", c, "--on", &b, "--remove"]);
    let (_, again) = p.start(c);
    assert_eq!(again, dir);
    assert!(dir.join("kept.txt").exists());
}

#[test]
fn an_issue_is_in_one_open_topic_and_joins_before_it_starts() {
    let p = Project::new("one-topic");
    let (a, b) = (p.issue("A"), p.issue("B"));
    let create = |title: &str, issues: &str| {
        let v = p.ok(&p.root, &["topic", "create", title, "--issues", issues]);
        v["topic"]["id"].as_str().unwrap().to_string()
    };
    let (first, second) = (create("one", &a), create("two", &b));
    let why = p.fails(&p.root, &["topic", "add", &second, "--issue", &a], "topic");
    assert!(why.contains(&first), "{why}");
    let why = p.fails(
        &p.root,
        &["topic", "create", "three", "--issues", &a],
        "topic",
    );
    assert!(why.contains(&first), "{why}");
    let topics = p.ok(&p.root, &["topic", "list"])["topics"].clone();
    assert_eq!(
        topics.as_array().unwrap().len(),
        2,
        "nothing half made: {topics}"
    );

    let c = p.issue("C");
    p.ok(&p.root, &["issue", "start", &c]);
    let why = p.fails(&p.root, &["topic", "add", &first, "--issue", &c], "topic");
    assert!(why.contains("before it starts"), "{why}");

    p.ok(&p.root, &["issue", "close", &a, "--no-run", "not needed"]);
    p.ok(&p.root, &["topic", "close", &first]);
    let why = p.fails(&p.root, &["topic", "add", &first, "--issue", &c], "topic");
    assert!(
        why.contains("closed") && why.contains("topic create"),
        "{why}"
    );
}

/// A new issue that writes where others do is told how to relate to them.
#[test]
fn overlaps_come_with_advice_and_nothing_is_done_by_itself() {
    let p = Project::new("overlap");
    let create = |title: &str, scope: &str| {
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
            "deliver",
            "--scope",
            scope,
        ];
        p.ok(&p.root, &args)
    };
    let a = create("A", "src/orders/**");
    assert!(a.get("overlaps").is_none(), "{a}");
    assert!(create("far", "docs/**").get("overlaps").is_none());
    let b = create("B", "src/**");
    let (ka, kb) = (a["key"].as_str().unwrap(), b["key"].as_str().unwrap());
    assert_eq!(b["overlaps"][0]["issue"], ka, "{b}");
    assert_eq!(b["overlaps"].as_array().unwrap().len(), 1);
    let advice = b["relate"].as_str().unwrap();
    for part in [
        format!("--issues {ka},{kb}"),
        format!("issue depend {kb} --on {ka}"),
    ] {
        assert!(advice.contains(&part), "{advice}");
    }
    let topics = p.ok(&p.root, &["topic", "list"])["topics"].clone();
    assert_eq!(topics, json!([]));
}

/// Topics and dependencies an earlier version kept in files are taken over.
#[test]
fn files_of_an_earlier_version_are_taken_over_once() {
    let p = Project::new("import");
    let (a, b) = (p.issue("A"), p.issue("B"));
    let state = p.ok(&p.root, &["doctor"])["state_path"].clone();
    let artifacts = Path::new(state.as_str().unwrap()).join("artifacts");
    let write = |rel: &str, v: Value| {
        let path = artifacts.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, v.to_string()).unwrap();
    };
    write(
        "_topics/t-old.json",
        json!({
            "id": "t-old", "title": "old", "created_at": "2026-12-31T00:00:00Z", "closed": false,
            "members": [{"issue": a, "alone": true}, {"issue": b}], "branch": "topic/t-old", "base_sha": "",
        }),
    );
    write("_topics/t-bad.json", json!("?"));
    write(&format!("_deps/{b}.json"), json!([a]));
    let topics = p.ok(&p.root, &["topic", "list"])["topics"].clone();
    assert_eq!(topics.as_array().unwrap().len(), 1, "{topics}");
    assert_eq!(topics[0]["members"][0]["alone"], true);
    assert_eq!(topics[0]["members"][1]["depends_on"], json!([a]));
    // From then on the db alone counts.
    p.ok(&p.root, &["topic", "remove", "t-old", "--issue", &b]);
    write("_topics/t-late.json", json!({"id": "t-late"}));
    let topics = p.ok(&p.root, &["topic", "list"])["topics"].clone();
    assert_eq!(topics.as_array().unwrap().len(), 1);
    assert_eq!(topics[0]["members"].as_array().unwrap().len(), 1);
}

#[test]
fn risky_changes_are_verified_alone_first() {
    let p = Project::new("alone");
    let config = p.root.join(".popsicle/project.yaml");
    let yaml = std::fs::read_to_string(&config).unwrap();
    let yaml = yaml.replace("workflow:\n", "workflow:\n  verify_alone: [\"proto/**\"]\n");
    assert!(yaml.contains("verify_alone"));
    std::fs::write(&config, yaml).unwrap();
    sh(&p.root, COMMIT);
    let (a, b, c) = (p.issue("A"), p.issue("B"), p.issue("C"));
    let topic = p.ok(
        &p.root,
        &["topic", "create", "T", "--issues", &format!("{a},{b}")],
    );
    let topic = topic["topic"]["id"].as_str().unwrap().to_string();
    p.ok(&p.root, &["topic", "add", &topic, "--issue", &c, "--alone"]);
    let (ra, dir) = p.start(&a);
    std::fs::create_dir_all(dir.join("proto")).unwrap();
    std::fs::write(dir.join("proto/x"), "1").unwrap();
    sh(
        &dir,
        &COMMIT.replace("-m c", &format!("-m 'c\n\nrun: {ra}'")),
    );
    p.ok(
        &dir,
        &["pipeline", "stage", "complete", "implement", "--run", &ra],
    );
    p.ok(
        &dir,
        &["pipeline", "stage", "complete", "verify", "--run", &ra],
    );
    assert_eq!(p.count("accepts"), 1, "A touched a protocol");
    // It still counts for the topic, and leaves the directory when it is done.
    p.ok(&p.root, &["worktree", "list"]);
    let why = p.fails(&p.root, &["topic", "verify", &topic], "topic");
    assert!(!why.contains(&format!("{a}:")) && why.contains(&b), "{why}");
}

/// Nothing changes for an issue without a topic.
#[test]
fn a_single_issue_is_delivered_as_before() {
    let p = Project::new("single");
    let a = p.issue("A");
    let v = p.ok(&p.root, &["issue", "start", &a]);
    assert!(v.get("worktree_path").is_none(), "{v}");
    let run = v["run_id"].as_str().unwrap();
    for stage in ["implement", "verify"] {
        p.ok(
            &p.root,
            &["pipeline", "stage", "complete", stage, "--run", run],
        );
    }
    assert_eq!(p.count("accepts"), 1);
    // A second one in the same checkout is pointed out, not refused.
    let v = p.ok(&p.root, &["issue", "start", &p.issue("B")]);
    assert!(v["scope_warnings"].as_str().unwrap().contains(&a), "{v}");
}
