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
    assert_eq!(p.next()["answer"], "none");
    let shown = p.ok(&p.root, &["topic", "show", &topic])["topic"].clone();
    // Nobody can be asked about a pull request here; it is not guessed.
    assert_eq!(shown["pull_request"]["state"], "unknown");
    assert_eq!(shown["last_verification"]["status"], "passed");
    p.ok(&p.root, &["topic", "close", &topic]);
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
    // B works beside it, on a branch of its own that starts from the topic's.
    let v = p.ok(&p.root, &["issue", "start", &b, "--worktree"]);
    let (rb, own) = (
        v["run_id"].as_str().unwrap(),
        v["worktree_path"].as_str().unwrap(),
    );
    assert_ne!(Path::new(own), dir);
    let implement = ["pipeline", "stage", "complete", "implement", "--run"];
    p.fails(&dir, &[&implement[..], &[rb]].concat(), "directory");

    // Someone else goes on with A's directory for B.
    let list = p.ok(&p.root, &["worktree", "list"])["worktrees"].clone();
    assert_eq!(list.as_array().unwrap().len(), 2, "{list}");
    let taken = p.run(&dir, &["worktree", "take", "--run", rb]);
    assert!(taken.1, "{}", taken.0);
    p.ok(own.as_ref(), &[&implement[..], &[rb]].concat());
    // A was not touched by that: the run took its own directory.
    p.ok(&dir, &[&implement[..], &[&ra]].concat());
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
