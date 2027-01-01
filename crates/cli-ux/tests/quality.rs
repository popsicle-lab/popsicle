//! Red, green and coverage through the real binary (PDR-022, `cli-ux/quality`).
//! The check is a script that writes the report a file describes.

use std::path::PathBuf;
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

const TASK: &str = "---\ntask_id: T-DE-0001\nslug: pay\ntitle: \"pay\"\njourney_stage: daily-ops\nrelated_intents:\n  - \"demo/orders#Pay\"\n---\n\n# pay\n";
const PIPELINE: &str = "name: deliver\ndescription: d\nstages:\n  - name: red\n    description: d\n    gate: [check: accept-red]\n  - name: verify\n    description: d\n    depends_on: [red]\n    gate: [check: accept]\n";

impl Project {
    fn new(tag: &str, policy: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("quality-{tag}"));
        let root = base.join("repo");
        let p = Self { base, root };
        for dir in [
            "products/demo/intents",
            "products/demo/tasks/daily-ops",
            ".popsicle/pipelines",
            "bind",
        ] {
            std::fs::create_dir_all(p.root.join(dir)).unwrap();
        }
        p.write("products/demo/tasks/daily-ops/T-DE-0001-pay.md", TASK);
        p.write("products/demo/intents/orders.intent", "// orders\n");
        p.write("bind/orders.toml", "");
        p.write(".popsicle/pipelines/deliver.pipeline.yaml", PIPELINE);
        p.ok(&["init"]);
        let config = p.root.join(".popsicle/project.yaml");
        let run = |red: &str| {
            format!("{{run: \"[ ! -e report.json ] || sed s/EXPECT/{red}/ report.json > {{evidence_dir}}/r.json; exit $(cat code)\"{policy}}}")
        };
        let yaml = std::fs::read_to_string(&config).unwrap()
            + &format!(
                "checks:\n  accept-red: {}\n  accept: {}\n",
                run("fail"),
                run("pass")
            );
        std::fs::write(&config, yaml).unwrap();
        p.write("code", "0");
        p.sh("git init -q -b main");
        p.commit();
        p
    }

    fn write(&self, rel: &str, text: &str) {
        std::fs::write(self.root.join(rel), text).unwrap();
    }

    fn sh(&self, script: &str) {
        let ok = Command::new("sh")
            .args(["-ec", script])
            .current_dir(&self.root)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{script}");
    }

    fn commit(&self) {
        self.sh("git add -A; git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -m c");
    }

    /// The next check finds these clauses and exits with `code`.
    fn finds(&self, code: i32, clauses: &[(&str, &str, Option<&str>)]) {
        let clauses: Vec<Value> = clauses
            .iter()
            .map(|(id, status, gap)| {
                let seen = (*gap == Some("violated")).then(|| json!({"origin": "violation"}));
                json!({"id": id, "status": status, "gap": gap, "failure": seen})
            })
            .collect();
        let report = json!({
            "kind": "intent.acceptance_report", "schema_version": 2,
            "tool": {"name": "intent", "version": "0.6.0"},
            "file": "products/demo/intents/orders.intent",
            "sources": [{"kind": "binding", "file": "bind/orders.toml"}],
            "clauses": clauses,
            "gate": {"mode": "lenient", "expect": "EXPECT", "verdict": "pass"},
        });
        self.write("report.json", &report.to_string());
        self.write("code", &code.to_string());
        self.commit();
    }

    fn run(&self, args: &[&str]) -> (Value, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(&self.root)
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
        let (v, ok) = self.run(args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn start(&self) -> String {
        let create = [
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "t",
            "--product",
            "demo",
            "--pipeline",
            "deliver",
            "--tasks",
            "T-DE-0001",
        ];
        let key = self.ok(&create)["key"].clone();
        let run = self.ok(&["issue", "start", key.as_str().unwrap()])["run_id"].clone();
        run.as_str().unwrap().to_string()
    }

    fn complete(&self, run: &str, stage: &str) -> Result<Value, String> {
        let (v, ok) = self.run(&["pipeline", "stage", "complete", stage, "--run", run]);
        if ok {
            let status = self.ok(&["pipeline", "status", "--run", run]);
            Ok(status["checks"].as_array().unwrap().last().unwrap().clone())
        } else {
            Err(v["message"].as_str().unwrap().to_string())
        }
    }
}

const RED: &[(&str, &str, Option<&str>)] = &[
    ("Pay/paid", "failed", Some("violated")),
    ("Pay/frame", "passed", None),
    ("Ship/sent", "passed", None),
];
const GREEN: &[(&str, &str, Option<&str>)] = &[
    ("Pay/paid", "passed", None),
    ("Pay/frame", "passed", None),
    ("Ship/sent", "passed", None),
];

#[test]
fn red_is_a_violated_clause_and_green_is_the_same_one() {
    let p = Project::new("red", "");
    let run = p.start();
    // A broken environment exits like a red check, but shows nothing.
    p.write("code", "1");
    p.commit();
    let why = p.complete(&run, "red").unwrap_err();
    assert!(why.contains("no acceptance report"), "{why}");
    p.write("code", "0");
    p.commit();
    assert!(p.complete(&run, "red").is_err(), "exit 0 without a report");
    // Something else is broken; the wanted behaviour is not.
    p.finds(
        1,
        &[
            ("Pay/paid", "passed", None),
            ("Ship/sent", "failed", Some("violated")),
        ],
    );
    let why = p.complete(&run, "red").unwrap_err();
    assert!(why.contains("no wanted clause is seen"), "{why}");
    p.finds(0, &[("Ship/sent", "failed", Some("violated"))]);
    let why = p.complete(&run, "red").unwrap_err();
    assert!(why.contains("demo/orders#Pay"), "{why}");

    // Other rules pass, so intent's own verdict is no: still red.
    p.finds(1, RED);
    let check = p.complete(&run, "red").unwrap();
    assert_eq!(check["status"], "passed");
    let paid = "products/demo/intents/orders.intent#Pay/paid";
    assert_eq!(check["red"]["violated"], json!([paid]));

    // The check passes under a lenient gate, but not that clause.
    p.finds(
        0,
        &[("Pay/paid", "unexercised", Some("condition-unexercised"))],
    );
    let why = p.complete(&run, "verify").unwrap_err();
    assert!(why.contains("not green") && why.contains(paid), "{why}");
    p.sh("git rm -q report.json");
    p.commit();
    let why = p.complete(&run, "verify").unwrap_err();
    assert!(why.contains("no acceptance report shows"), "{why}");
    p.finds(0, GREEN);
    let check = p.complete(&run, "verify").unwrap();
    assert!(
        check["detail"].as_str().unwrap().contains("green"),
        "{check}"
    );
}

/// A report intent-lang wrote, as one on this project's requirement.
fn really(p: &Project, name: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/intent/origin")
        .join(name);
    let text = std::fs::read_to_string(path).unwrap();
    let text = text.replace("Reserve/", "Pay/");
    let mut report: Value = serde_json::from_str(&text).unwrap();
    report["file"] = "products/demo/intents/orders.intent".into();
    p.write("report.json", &report.to_string());
    p.write("code", "1");
    p.commit();
}

/// The same clauses, not fulfilled in each way there is (PDR-033): only what
/// was seen to go wrong is red, and only the real pass afterwards is green.
#[test]
fn a_test_that_broke_is_not_red_and_the_same_clause_turns_green() {
    let p = Project::new("origin", "");
    let run = p.start();
    for (name, says) in [
        ("python/setup.json", "broken"),
        ("python/construct.json", "broken"),
        ("python/not-red.json", "broken"),
        ("python/read.json", "broken"),
        ("python/call.json", "broken"),
        ("python/other.json", "broken"),
        ("python/blind.json", "broken"),
        ("python/teardown.json", "broken"),
        ("go/construct.json", "broken"),
        ("rust/construct.json", "broken"),
        ("python/correct.json", "passed"),
        ("no-result.json", "no acceptance report"),
    ] {
        really(&p, name);
        let why = p.complete(&run, "red").unwrap_err();
        assert!(
            why.contains("not red") && why.contains(says),
            "{name}: {why}"
        );
    }
    // Nothing in it at all.
    p.finds(1, &[]);
    assert!(p.complete(&run, "red").is_err());

    really(&p, "python/wrong.json");
    let check = p.complete(&run, "red").unwrap();
    let taken = "products/demo/intents/orders.intent#Pay/taken";
    let violated = check["red"]["violated"].as_array().unwrap();
    assert!(violated.contains(&json!(taken)), "{check}");

    // Breaking later, or a pass nobody knows to be one, is no green.
    really(&p, "python/construct.json");
    assert!(p.complete(&run, "verify").is_err());
    p.write("code", "0");
    p.commit();
    let why = p.complete(&run, "verify").unwrap_err();
    assert!(why.contains("not green") && why.contains(taken), "{why}");
    really(&p, "python/correct.json");
    p.write("code", "0");
    p.commit();
    p.complete(&run, "verify").unwrap();
}

/// The red step of pull request 22 (`d77c782`), with each of its intents as
/// the wanted one: what is violated or broken elsewhere stands for none of
/// them. 23 clauses were "failed" as it was, 11 with the set-up corrected.
#[test]
fn each_intent_of_pull_request_22_is_red_by_its_own_violations_only() {
    let judge = |report: &str, wanted: &str| {
        let p = Project::new("pr22", "");
        let run = p.start();
        really(&p, report);
        let text = std::fs::read_to_string(p.root.join("report.json")).unwrap();
        p.write("report.json", &text.replace(&format!("{wanted}/"), "Pay/"));
        p.commit();
        p.complete(&run, "red")
    };
    let intents = [
        "TallyChecks",
        "RateFirstPass",
        "ClassifyRetry",
        "ComparePacks",
        "PrepareProblem",
    ];
    for (report, violated) in [
        ("pr22-red-step.candidate.json", [0, 0, 0, 0, 2]),
        ("pr22-setup-corrected.candidate.json", [1, 1, 2, 2, 2]),
    ] {
        for (wanted, violated) in intents.into_iter().zip(violated) {
            let found = judge(report, wanted);
            if violated == 0 {
                let why = found.unwrap_err();
                assert!(why.contains("not red") && why.contains("broken"), "{why}");
                continue;
            }
            let red = found.unwrap()["red"]["violated"].clone();
            let red = red.as_array().unwrap();
            assert_eq!(red.len(), violated, "{report} {wanted}: {red:?}");
            let own = |id: &Value| id.as_str().unwrap().contains("#Pay/");
            assert!(red.iter().all(own), "{red:?}");
        }
    }
    // By intent-lang 0.6.0: it has to be run again, whatever was wrong.
    for report in [
        "pr22-red-step.intent-0.6.0.json",
        "pr22-setup-corrected.intent-0.6.0.json",
    ] {
        for wanted in intents {
            let why = judge(report, wanted).unwrap_err();
            let says = why.contains("does not say why") && why.contains("run it again");
            assert!(says, "{report} {wanted}: {why}");
        }
    }
}

/// Delivers once with everything green.
fn deliver(p: &Project) {
    let run = p.start();
    p.finds(1, RED);
    p.complete(&run, "red").unwrap();
    p.finds(0, GREEN);
    let first = p.complete(&run, "verify").unwrap();
    // Nothing to compare with is said, not counted as zero.
    assert_eq!(first["coverage"]["baselines"], json!([]));
    assert_eq!(first["coverage"]["first_time"].as_array().unwrap().len(), 1);
}

#[test]
fn a_clause_that_is_not_verified_any_more_is_shown_or_blocked() {
    for (policy, blocked) in [("", false), (", coverage: no-loss", true)] {
        let p = Project::new("loss", policy);
        deliver(&p);
        let run = p.start();
        p.finds(1, RED);
        p.complete(&run, "red").unwrap();
        // `Ship` lost its binding: fewer failures, and fewer proofs.
        p.finds(
            0,
            &[
                ("Pay/paid", "passed", None),
                ("Pay/frame", "passed", None),
                ("Ship/sent", "manual-pending", Some("no-binding")),
                ("Refund/back", "manual-pending", Some("manual-by-decision")),
            ],
        );
        let result = p.complete(&run, "verify");
        if blocked {
            let why = result.unwrap_err();
            assert!(why.contains("Ship/sent (no evidence)"), "{why}");
            // Restoring it is the way through.
            p.finds(0, GREEN);
            p.complete(&run, "verify").unwrap();
            continue;
        }
        let check = result.unwrap();
        let coverage = &check["coverage"];
        assert_eq!(coverage["lost"][0]["now"], "no_evidence", "{check}");
        assert_eq!(coverage["new_unproven"][0]["now"], "manual");
        assert_eq!(
            (&coverage["clauses"], &coverage["hold"]),
            (&json!(4), &json!(2))
        );
        assert!(check["detail"].as_str().unwrap().contains("Ship/sent"));
    }
}

#[test]
fn results_of_unmerged_work_are_no_baseline() {
    let p = Project::new("branch", "");
    p.sh("git checkout -q -b side");
    deliver(&p);
    p.sh("git checkout -q main");
    let run = p.start();
    p.finds(1, RED);
    p.complete(&run, "red").unwrap();
    p.finds(0, &[("Pay/paid", "passed", None)]);
    let check = p.complete(&run, "verify").unwrap();
    assert_eq!(check["coverage"]["baselines"], json!([]), "{check}");
}
