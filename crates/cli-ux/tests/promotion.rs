//! Write-scope pre-check and promotion order through the real binary
//! (ADR-036; CollabI5).

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_popsicle")
}

struct Ws {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl Ws {
    fn new(tag: &str, extra_config: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("popsicle-promotion-{tag}-{nanos}"));
        let root = base.join("repo");
        let home = base.join("home");
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        std::fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
        std::fs::write(
            root.join(".popsicle/pipelines/promote-one.pipeline.yaml"),
            "name: promote-one\ndescription: one promoting stage\nstages:\n  - name: land\n    description: lands conclusions\n    promotes: true\n",
        )
        .unwrap();
        let ws = Self { base, root, home };
        ws.ok(&ws.root, &["init"]);
        let cfg = ws.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&cfg).unwrap()
            + "checks:\n  spec: {run: \"echo spec >> spec-runs.log\"}\n"
            + extra_config;
        std::fs::write(&cfg, yaml).unwrap();
        ws.git(&ws.root, &["init", "-q", "-b", "main"]);
        std::fs::write(ws.root.join(".gitignore"), "spec-runs.log\n").unwrap();
        ws.git(&ws.root, &["add", "-A"]);
        ws.git(&ws.root, &["commit", "-q", "-m", "init"]);
        ws
    }

    fn run(&self, dir: &Path, args: &[&str]) -> (String, i32) {
        let out = Command::new(bin())
            .args(args)
            .arg("--format")
            .arg("json")
            .current_dir(dir)
            .env("POPSICLE_HOME", &self.home)
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        (
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
            out.status.code().unwrap_or(-1),
        )
    }

    fn ok(&self, dir: &Path, args: &[&str]) -> serde_json::Value {
        let (out, code) = self.run(dir, args);
        assert_eq!(code, 0, "popsicle {args:?} failed: {out}");
        json(&out)
    }

    fn git(&self, dir: &Path, args: &[&str]) {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn head(&self, dir: &Path) -> String {
        let out = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn issue(&self, title: &str, scope: Option<&str>) -> String {
        let mut args = vec![
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            title,
            "--product",
            "demo",
            "--pipeline",
            "promote-one",
        ];
        if let Some(s) = scope {
            args.extend(["--scope", s]);
        }
        self.ok(&self.root, &args)["key"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Drop for Ws {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn json(text: &str) -> serde_json::Value {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with('{'))
        .unwrap_or_else(|| panic!("no json in: {text}"));
    serde_json::from_str(line).unwrap()
}

#[test]
fn overlapping_write_scopes_warn_by_default() {
    let ws = Ws::new("scope-warn", "");
    let a = ws.issue("catalog", Some("services/**"));
    let b = ws.issue("catalog api", Some("services/catalog/**,docs/api.md"));
    let c = ws.issue("web", Some("web/**"));
    ws.ok(&ws.root, &["issue", "start", &a]);
    let started = ws.ok(&ws.root, &["issue", "start", &b]);
    let warn = started["scope_warnings"].as_str().unwrap_or_default();
    assert!(
        warn.contains(&a) && warn.contains("services/catalog/**"),
        "{started}"
    );
    let started = ws.ok(&ws.root, &["issue", "start", &c]);
    assert!(started.get("scope_warnings").is_none(), "{started}");
}

#[test]
fn overlapping_write_scopes_can_be_rejected() {
    let ws = Ws::new("scope-reject", "");
    let cfg = ws.root.join(".popsicle/project.yaml");
    let yaml = std::fs::read_to_string(&cfg)
        .unwrap()
        .replace("  scope_conflict: warn\n", "  scope_conflict: reject\n");
    assert!(yaml.contains("scope_conflict: reject"), "{yaml}");
    std::fs::write(&cfg, yaml).unwrap();
    let a = ws.issue("one", Some("crates/storage/**"));
    let b = ws.issue("two", Some("crates/**"));
    ws.ok(&ws.root, &["issue", "start", &a]);
    let (out, code) = ws.run(&ws.root, &["issue", "start", &b]);
    assert_ne!(code, 0);
    assert!(out.contains("scope-conflict"), "{out}");
}

/// CollabI5: a run whose checkout lacks the product's pinned commit cannot
/// complete a promoting stage until it rebases, and then the engine reruns the
/// spec check.
#[test]
fn stale_run_must_rebase_and_revalidate_before_promoting() {
    let ws = Ws::new("rebase", "");
    let early = ws.issue("early", None);
    let started = ws.ok(&ws.root, &["issue", "start", &early, "--worktree"]);
    let wt = PathBuf::from(started["worktree_path"].as_str().unwrap());
    let early_run = started["run_id"].as_str().unwrap().to_string();

    // Another issue lands on main and promotes: the product is pinned there.
    let late = ws.issue("late", None);
    let late_run = ws.ok(&ws.root, &["issue", "start", &late])["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(ws.root.join("products/demo/PRODUCT.md"), "# demo\n").unwrap();
    ws.git(&ws.root, &["add", "-A"]);
    ws.git(&ws.root, &["commit", "-q", "-m", "late lands"]);
    ws.ok(
        &ws.root,
        &["pipeline", "stage", "complete", "land", "--run", &late_run],
    );
    let pinned = ws.head(&ws.root);

    // The early run is behind the pin.
    let next = ws.ok(&wt, &["pipeline", "next", "--run", &early_run]);
    assert_eq!(next["rebase_required"], "true", "{next}");
    assert_eq!(next["pinned_sha"], pinned.as_str());
    assert!(next["next"].as_str().unwrap().contains("rebase"), "{next}");
    let (out, code) = ws.run(
        &wt,
        &["pipeline", "stage", "complete", "land", "--run", &early_run],
    );
    assert_ne!(code, 0);
    assert!(out.contains("rebase-required"), "{out}");

    // After rebasing, completion reruns the spec check and moves the pin.
    ws.git(&wt, &["rebase", "-q", "main"]);
    let spec_log = wt.join("spec-runs.log");
    assert!(!spec_log.exists());
    ws.ok(
        &wt,
        &["pipeline", "stage", "complete", "land", "--run", &early_run],
    );
    assert!(spec_log.is_file(), "spec check was not rerun");
    let status = ws.ok(&ws.root, &["pipeline", "status", "--run", &early_run]);
    assert_eq!(status["base_sha"], ws.head(&wt).as_str());
    assert_eq!(status["run_status"], "completed");
}

#[test]
fn product_pin_sets_the_pin_by_hand() {
    let ws = Ws::new("pin", "");
    let head = ws.head(&ws.root);
    let pin = ws.ok(&ws.root, &["product", "pin", "demo"]);
    assert_eq!(pin["pinned_sha"], head.as_str());
}
