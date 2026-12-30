//! Two runs on one commit through the real binary: the second completes its
//! stage without executing the check (PDR-015,
//! `cli-ux/acceptance#ReuseCheckResultOnSameCommit`).

use std::path::PathBuf;
use std::process::Command;

struct Ws {
    base: PathBuf,
    root: PathBuf,
}

impl Ws {
    fn new() -> Self {
        let base = cli_ux::test_support::unique_temp_path("reuse-e2e");
        let root = base.join("repo");
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        std::fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
        std::fs::write(
            root.join(".popsicle/pipelines/gated.pipeline.yaml"),
            "name: gated\ndescription: one gated stage\nstages:\n  - name: verify\n    description: runs the check\n    gate:\n      - check: unit\n",
        )
        .unwrap();
        let ws = Self { base, root };
        ws.ok(&["init"]);
        let config = ws.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config).unwrap()
            + "checks:\n  unit: {run: \"echo x >> ../executions\", reuse: same-commit}\n";
        std::fs::write(&config, yaml).unwrap();
        ws.git(&["init", "-q", "-b", "main"]);
        ws.git(&["add", "-A"]);
        ws.git(&["commit", "-q", "-m", "init"]);
        ws
    }

    fn ok(&self, args: &[&str]) -> serde_json::Value {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(&self.root)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success(),
            "popsicle {args:?}: {stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_str(stdout.lines().last().unwrap_or_default())
            .unwrap_or_else(|e| panic!("{e}: {stdout}"))
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&self.root)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    fn start(&self, title: &str) -> String {
        let issue = self.ok(&[
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            title,
            "--product",
            "demo",
            "--pipeline",
            "gated",
        ]);
        let run = self.ok(&["issue", "start", issue["key"].as_str().unwrap()]);
        run["run_id"].as_str().unwrap().to_string()
    }

    fn complete(&self, run: &str, extra: &[&str]) -> serde_json::Value {
        let mut args = vec!["pipeline", "stage", "complete", "verify", "--run", run];
        args.extend(extra);
        self.ok(&args)
    }

    fn executions(&self) -> usize {
        std::fs::read_to_string(self.base.join("executions"))
            .unwrap_or_default()
            .lines()
            .count()
    }
}

#[test]
fn a_second_run_on_the_same_commit_completes_without_running_the_check() {
    let ws = Ws::new();
    let first = ws.start("first");
    let done = ws.complete(&first, &[]);
    assert!(done.get("reused_checks").is_none(), "{done}");
    assert_eq!(ws.executions(), 1);

    let second = ws.start("second");
    let done = ws.complete(&second, &[]);
    assert_eq!(ws.executions(), 1, "the check did not run again");
    let reused = done["reused_checks"].as_str().unwrap();
    assert!(
        reused.starts_with("unit: ") && reused.contains(&first),
        "{reused}"
    );

    let status = ws.ok(&["pipeline", "status", "--run", &second]);
    let checks = match &status["checks"] {
        serde_json::Value::String(s) => serde_json::from_str(s).unwrap(),
        other => other.clone(),
    };
    assert_eq!(checks[0]["status"], "passed");
    assert_eq!(checks[0]["reused_from"][0]["run_id"], first.as_str());

    let report = |run: &str| {
        let arg = format!("run={run}");
        let out = ws.ok(&["tool", "run", "telemetry", "action=report", &arg]);
        match &out["report"] {
            serde_json::Value::String(s) => serde_json::from_str(s).unwrap(),
            other => other.clone(),
        }
    };
    assert_eq!(report(&first)["checks"]["executed"], 1);
    assert_eq!(report(&second)["checks"]["reused"], 1);
    assert_eq!(report(&second)["checks"]["executed"], 0);

    let third = ws.start("third");
    ws.complete(&third, &["--no-reuse"]);
    assert_eq!(ws.executions(), 2, "--no-reuse runs the check");
    let _ = std::fs::remove_dir_all(&ws.base);
}
