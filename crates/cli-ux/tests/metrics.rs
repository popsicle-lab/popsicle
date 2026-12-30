//! `popsicle metrics` and `problem` through the real binary (PDR-027,
//! `cli-ux/metrics`): runs that go wrong in known ways, then the figures.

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

impl Project {
    fn new(tag: &str, check: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("metrics-{tag}"));
        let root = base.join("repo");
        for dir in ["products/demo", ".popsicle/pipelines"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let p = Self { base, root };
        std::fs::write(
            p.root.join(".popsicle/pipelines/one.pipeline.yaml"),
            "name: one\ndescription: d\nstages:\n  - {name: work, description: d, gate: [check: unit]}\n",
        )
        .unwrap();
        p.ok(&["init"]);
        let config = p.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config).unwrap();
        std::fs::write(&config, format!("{yaml}checks:\n  unit: {check}\n")).unwrap();
        sh(&p.root, "git init -q -b main");
        sh(&p.root, COMMIT);
        p
    }

    fn output(&self, args: &[&str]) -> (Value, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(&self.root)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env("BASE", &self.base)
            .env("MY_API_TOKEN", "correct-horse")
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), out.status.success())
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (v, ok) = self.output(args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn start(&self, title: &str) -> (String, String) {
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
        let key = self.ok(&args)["key"].as_str().unwrap().to_string();
        let run = self.ok(&["issue", "start", &key])["run_id"].clone();
        (key, run.as_str().unwrap().into())
    }

    fn complete(&self, run: &str, more: &[&str]) -> bool {
        let args = ["pipeline", "stage", "complete", "work", "--run", run];
        self.output(&[&args[..], more].concat()).1
    }
}

#[test]
fn figures_come_with_what_they_are_figures_of() {
    // It fails where `bad` is committed, and once whenever `$BASE/flaky` is there.
    let p = Project::new(
        "figures",
        "{run: \"[ ! -e bad ] && ! rm $BASE/flaky 2>/dev/null\", reuse: same-commit}",
    );
    let empty = p.ok(&["metrics"])["metrics"].clone();
    assert_eq!(
        empty["first_pass"],
        json!({"count": 0, "of": 0, "share": null})
    );
    assert_eq!(empty["machine_time"]["median_secs"], Value::Null);
    assert!(empty["merged_but_open"]["why_not"].is_string());

    // 1: passes at once. 2: takes that result over.
    let (a, first) = p.start("a");
    assert!(p.complete(&first, &[]));
    let (_, second) = p.start("b");
    assert!(p.complete(&second, &[]));
    // 3: runs it again although it had passed on this commit.
    let (_, third) = p.start("c");
    assert!(p.complete(&third, &["--no-reuse"]));
    // 4: fails, and passes after a change.
    sh(&p.root, "touch bad");
    sh(&p.root, COMMIT);
    let (_, fourth) = p.start("d");
    assert!(!p.complete(&fourth, &[]));
    sh(&p.root, "git rm -q bad");
    sh(&p.root, COMMIT);
    assert!(p.complete(&fourth, &[]));
    // 5: fails, and passes without one.
    sh(&p.root, COMMIT);
    std::fs::write(p.base.join("flaky"), "").unwrap();
    let (e, fifth) = p.start("e");
    assert!(!p.complete(&fifth, &[]));
    assert!(p.complete(&fifth, &[]));

    let m = p.ok(&["metrics"])["metrics"].clone();
    assert_eq!((&m["runs"], &m["issues"]), (&json!(5), &json!(5)));
    assert_eq!(
        (&m["checks"]["executions"], &m["checks"]["reused"]),
        (&json!(6), &json!(1))
    );
    assert_eq!(
        (&m["first_pass"]["count"], &m["first_pass"]["of"]),
        (&json!(2), &json!(4))
    );
    assert_eq!(
        m["retries"],
        json!({"rework": 1, "unstable": 1, "unclear": 0})
    );
    assert_eq!(
        (&m["repeats"]["count"], &m["repeats"]["approximate"]),
        (&json!(1), &json!(0))
    );
    assert_eq!(m["checks"]["queued_known"], 0);
    assert_eq!(m["queue_attempts"], Value::Null);
    assert_eq!(
        p.ok(&["metrics", "--product", "other"])["metrics"]["runs"],
        0
    );

    // Merged, by what was fetched, and still open.
    sh(&p.base, "git clone -q --bare repo origin.git");
    sh(
        &p.root,
        "git remote add origin \"$PWD/../origin.git\"; git fetch -q origin",
    );
    let open = |p: &Project| p.ok(&["metrics"])["metrics"]["merged_but_open"]["issues"].clone();
    // `e` committed nothing of its own; `d` did.
    let found = open(&p);
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!(found[0]["title"], "d");
    p.ok(&["issue", "close", found[0]["issue"].as_str().unwrap()]);
    assert_eq!(open(&p), json!([]));

    // A bug about a task that was delivered.
    let tasks = p.root.join("products/demo/tasks/daily-ops");
    std::fs::create_dir_all(&tasks).unwrap();
    std::fs::write(
        tasks.join("T-DE-0001-x.md"),
        "---\ntask_id: T-DE-0001\ntitle: x\njourney_stage: daily-ops\n---\n\n# x\n",
    )
    .unwrap();
    p.ok(&["issue", "link", &a, "--tasks", "T-DE-0001"]);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let bug = [
        "issue",
        "create",
        "--type",
        "bug",
        "--title",
        "broken",
        "--product",
        "demo",
        "--pipeline",
        "one",
        "--tasks",
        "T-DE-0001",
    ];
    let bug = p.ok(&bug)["key"].as_str().unwrap().to_string();
    p.ok(&["issue", "start", &bug]);
    let missed = p.ok(&["metrics"])["metrics"]["perhaps_missed"]["list"].clone();
    assert_eq!(
        (&missed[0]["bug"], &missed[0]["delivered_by"]),
        (&json!(bug), &json!(a))
    );

    // Five runs of one version: nothing to compare them with.
    let kinds = p.ok(&["metrics", "packs"])["pack_metrics"]["kinds"].clone();
    let technical = kinds.as_array().unwrap().iter();
    let technical = technical
        .clone()
        .find(|k| k["issue_type"] == "technical")
        .unwrap();
    assert_eq!(technical["versions"][0]["runs"], 5);
    assert_eq!(technical["changes"], json!([]));
    drop(e);
}

#[test]
fn a_problem_is_handed_over_without_secrets_and_stays_here() {
    let p = Project::new(
        "problem",
        "{run: \"echo reading $PWD/x; echo token=$MY_API_TOKEN; echo pushed as correct-horse to https://me:pw@git.example/a; echo mail noor@corp.example; exit 3\"}",
    );
    let (_, run) = p.start("a");
    assert!(!p.complete(&run, &[]));
    let out = p.base.join("out");
    let args = [
        "problem",
        &run,
        "--check",
        "unit",
        "--out",
        out.to_str().unwrap(),
    ];
    let v = p.ok(&args)["problem"].clone();
    assert_eq!(v["sent"], false);
    let log = std::fs::read_to_string(out.join("log.txt")).unwrap();
    assert_eq!(
        log,
        "reading <repo>/x\ntoken=<secret>\npushed as <secret> to https://<credentials>@git.example/a\nmail <email>\n"
    );
    let facts = std::fs::read_to_string(out.join("facts.json")).unwrap();
    let base = p.base.file_name().unwrap().to_str().unwrap();
    for private in ["correct-horse", "noor", "me:pw", base] {
        assert!(!facts.contains(private), "{private}: {facts}");
    }
    let facts: Value = serde_json::from_str(&facts).unwrap();
    assert_eq!(
        (&facts["status"], &facts["exit_code"]),
        (&json!("failed"), &json!(3))
    );
    assert!(facts["configured"]["run"]
        .as_str()
        .unwrap()
        .contains("$MY_API_TOKEN"));

    let (v, ok) = p.output(&args);
    assert!(
        !ok && v["message"].as_str().unwrap().contains("not empty"),
        "{v}"
    );
    let other = p.base.join("other");
    let args = [
        "problem",
        &run,
        "--check",
        "nope",
        "--out",
        other.to_str().unwrap(),
    ];
    assert!(!p.output(&args).1 && !other.exists());
}
