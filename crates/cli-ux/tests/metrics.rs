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

/// What a reader of `metrics packs` relied on before packs were told apart by
/// content: the fields and their types as of 0.14.1, nothing it does not know.
#[derive(Debug, serde::Deserialize)]
struct Kind {
    versions: Vec<Version>,
    changes: Vec<Change>,
}

#[derive(Debug, serde::Deserialize)]
struct Version {
    #[serde(deserialize_with = "given")]
    pack: Option<String>,
    runs: u32,
    first_pass: Value,
    rework_per_run: f64,
    perhaps_missed: u32,
    machine_secs: Option<i64>,
    elapsed_secs: Option<i64>,
}

#[derive(Debug, serde::Deserialize)]
struct Change {
    from: String,
    to: String,
    why_not: Option<String>,
    difference: Option<Value>,
}

/// A missing field is not the same as `null`.
fn given<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    serde::Deserialize::deserialize(d)
}

/// Two contents under one version, the repository's own, and a run from
/// before there were locks (PDR-035), read by an old reader and a new one.
#[test]
fn packs_are_told_apart_by_content_and_an_old_reader_still_understands() {
    let p = Project::new("packs", "{run: \"true\"}");
    let install = |text: &str| -> String {
        let dir = p.base.join("src").join(text);
        for sub in ["skills", "pipelines"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let module = "name: tiny\nversion: \"0.10.0\"\n";
        std::fs::write(dir.join("module.yaml"), module).unwrap();
        std::fs::write(dir.join("README.md"), text).unwrap();
        let installed = p.ok(&["pack", "install", dir.to_str().unwrap()]);
        installed["pack"]["digest"].as_str().unwrap().to_string()
    };
    let deliver = |times: usize| -> String {
        let mut last = String::new();
        for _ in 0..times {
            let (key, run) = p.start("t");
            assert!(p.complete(&run, &[]));
            p.ok(&["issue", "close", &key]);
            last = run;
        }
        last
    };
    let digests = [install("one"), install("two")];
    for digest in &digests {
        p.ok(&["pack", "use", &format!("tiny@{digest}")]);
        deliver(5);
    }
    let old = deliver(1);
    let state = p.base.join("home/workspaces");
    let state = std::fs::read_dir(state).unwrap().next().unwrap();
    let lock = state.unwrap().path().join("artifacts").join(old);
    std::fs::remove_file(lock.join("pack.json")).unwrap();
    p.ok(&["pack", "use", "--built-in"]);
    let own = p.root.join("intent-coder");
    std::fs::create_dir_all(own.join("skills")).unwrap();
    std::fs::write(own.join("module.yaml"), "name: ours\nversion: \"1\"\n").unwrap();
    deliver(1);

    let kind = p.ok(&["metrics", "packs"])["pack_metrics"]["kinds"][0].clone();
    let read: Kind = serde_json::from_value(kind.clone()).expect("as it was before");
    let packs: Vec<_> = read.versions.iter().map(|v| v.pack.as_deref()).collect();
    let same = Some("tiny@0.10.0");
    assert_eq!(packs, [same, same, None, None]);
    let runs: Vec<u32> = read.versions.iter().map(|v| v.runs).collect();
    assert_eq!(runs, [5, 5, 1, 1], "two groups, not one of ten");
    for v in &read.versions {
        assert!(
            v.first_pass["of"].is_u64() && v.rework_per_run == 0.0,
            "{v:?}"
        );
        assert!(v.machine_secs.is_some() && v.elapsed_secs.is_some());
        assert_eq!(v.perhaps_missed, 0);
    }
    let [change] = &read.changes[..] else {
        panic!("only fixed contents are compared: {:?}", read.changes);
    };
    assert_eq!((&*change.from, &*change.to), ("tiny@0.10.0", "tiny@0.10.0"));
    assert!(change.difference.is_some() && change.why_not.is_none());

    // Who wants to know which content it was has it beside.
    let content = |i: usize| kind["versions"][i]["content"].clone();
    for (i, digest) in digests.iter().enumerate() {
        let wanted = json!({
            "source": "fixed", "name": "tiny", "version": "0.10.0", "digest": digest
        });
        assert_eq!(content(i), wanted);
    }
    assert_eq!(content(2), json!({"source": "unrecorded"}));
    assert_eq!(content(3), json!({"source": "live", "name": "ours"}));
    let change = &kind["changes"][0];
    assert_eq!(change["from_digest"], digests[0].as_str());
    assert_eq!(change["to_digest"], digests[1].as_str());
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
