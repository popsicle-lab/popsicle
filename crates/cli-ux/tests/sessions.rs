//! Sessions, stage claims and worktrees through the real binary (ADR-035;
//! CollabI2, CollabI3, CollabI4).

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_popsicle")
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("popsicle-sessions-{tag}-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Ws {
    root: PathBuf,
    home: PathBuf,
}

impl Ws {
    fn new(tag: &str, ttl_minutes: u32) -> Self {
        let root = temp_dir(tag).join("repo");
        let home = temp_dir(&format!("{tag}-home"));
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        std::fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
        std::fs::write(
            root.join(".popsicle/pipelines/two-step.pipeline.yaml"),
            "name: two-step\ndescription: two open stages\nstages:\n  - name: build\n    description: first\n  - name: ship\n    description: second\n    depends_on: [build]\n",
        )
        .unwrap();
        let ws = Self { root, home };
        ws.ok(&["init"], None);
        let cfg = ws.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&cfg)
            .unwrap()
            .replace(
                "  claim_ttl_minutes: 30\n",
                &format!("  claim_ttl_minutes: {ttl_minutes}\n"),
            )
            .replace("  approval_mode: manual\n", "  approval_mode: auto\n");
        assert!(
            yaml.contains(&format!("claim_ttl_minutes: {ttl_minutes}"))
                && yaml.contains("approval_mode: auto"),
            "{yaml}"
        );
        std::fs::write(&cfg, yaml).unwrap();
        ws
    }

    fn run_in(&self, dir: &Path, args: &[&str], session: Option<&str>) -> (String, i32) {
        let mut cmd = Command::new(bin());
        cmd.args(args)
            .arg("--format")
            .arg("json")
            .current_dir(dir)
            .env("POPSICLE_HOME", &self.home)
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION");
        if let Some(s) = session {
            cmd.env("POPSICLE_SESSION", s);
        }
        let out = cmd.output().unwrap();
        (
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
            out.status.code().unwrap_or(-1),
        )
    }

    fn run(&self, args: &[&str], session: Option<&str>) -> (String, i32) {
        self.run_in(&self.root, args, session)
    }

    fn ok(&self, args: &[&str], session: Option<&str>) -> serde_json::Value {
        let (out, code) = self.run(args, session);
        assert_eq!(code, 0, "popsicle {args:?} failed: {out}");
        json(&out)
    }

    fn start_issue(&self, title: &str) -> String {
        let key = self.ok(
            &[
                "issue",
                "create",
                "--type",
                "technical",
                "--title",
                title,
                "--product",
                "demo",
                "--pipeline",
                "two-step",
            ],
            None,
        )["key"]
            .as_str()
            .unwrap()
            .to_string();
        self.ok(&["issue", "start", &key], None)["run_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn session(&self, label: &str) -> String {
        self.ok(&["session", "start", "--label", label], None)["session_id"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

impl Drop for Ws {
    fn drop(&mut self) {
        if let Some(parent) = self.root.parent() {
            let _ = std::fs::remove_dir_all(parent);
        }
        let _ = std::fs::remove_dir_all(&self.home);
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
fn claims_gate_stage_completion() {
    let ws = Ws::new("claims", 30);
    let run = ws.start_issue("claimed work");
    let a = ws.session("agent-a");
    let b = ws.session("agent-b");
    assert_eq!(ws.ok(&["session", "list"], None)["count"], "2");

    // Claims belong to a session.
    let (out, code) = ws.run(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        None,
    );
    assert_ne!(code, 0);
    assert!(out.contains("session start"), "{out}");

    let claim = ws.ok(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        Some(&a),
    );
    assert_eq!(claim["claimed_by"], a.as_str());

    // CollabI2: a second session cannot claim the same stage.
    let (out, code) = ws.run(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        Some(&b),
    );
    assert_ne!(code, 0);
    let err = json(&out);
    assert_eq!(err["status"], "error");
    assert!(
        err["message"].as_str().unwrap().contains("agent-a"),
        "{out}"
    );
    assert!(err["next"].as_str().is_some(), "{out}");

    let next = ws.ok(&["pipeline", "next", "--run", &run], None);
    assert_eq!(next["claimed_by"], a.as_str());
    assert_eq!(next["claimed_by_label"], "agent-a");
    assert!(next["lease_expires_at"].as_str().unwrap().ends_with('Z'));

    // CollabI4: neither another session nor a session-less call may complete it.
    for session in [Some(b.as_str()), None] {
        let (out, code) = ws.run(
            &["pipeline", "stage", "complete", "build", "--run", &run],
            session,
        );
        assert_ne!(code, 0, "{out}");
        assert!(out.contains("claimed"), "{out}");
    }
    ws.ok(
        &["pipeline", "stage", "complete", "build", "--run", &run],
        Some(&a),
    );

    // Completion releases the claim; the next stage is unclaimed and a
    // session-less call may complete it.
    let next = ws.ok(&["pipeline", "next", "--run", &run], None);
    assert!(next.get("claimed_by").is_none(), "{next}");
    ws.ok(
        &["pipeline", "stage", "complete", "ship", "--run", &run],
        None,
    );

    ws.ok(&["session", "end"], Some(&a));
    assert_eq!(ws.ok(&["session", "list"], None)["count"], "1");
}

/// CollabI3: an expired claim counts as no claim.
#[test]
fn expired_claim_is_no_claim() {
    let ws = Ws::new("expiry", 0);
    let run = ws.start_issue("expiring");
    let a = ws.session("agent-a");
    let b = ws.session("agent-b");
    ws.ok(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        Some(&a),
    );
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let claim = ws.ok(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        Some(&b),
    );
    assert_eq!(claim["claimed_by"], b.as_str());
}

#[test]
fn ending_a_session_releases_its_claims() {
    let ws = Ws::new("end", 30);
    let run = ws.start_issue("handover");
    let a = ws.session("agent-a");
    let b = ws.session("agent-b");
    ws.ok(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        Some(&a),
    );
    ws.ok(&["session", "end", "--session", &a], None);
    ws.ok(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        Some(&b),
    );
}

fn git(dir: &Path, args: &[&str]) {
    let st = Command::new("git")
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
        st.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&st.stderr)
    );
}

#[test]
fn issues_start_in_separate_worktrees_sharing_state() {
    let ws = Ws::new("worktree", 30);
    git(&ws.root, &["init", "-q", "-b", "main"]);
    git(&ws.root, &["add", "-A"]);
    git(&ws.root, &["commit", "-q", "-m", "init"]);
    let mut keys = Vec::new();
    let mut paths = Vec::new();
    for title in ["first", "second"] {
        let key = ws.ok(
            &[
                "issue",
                "create",
                "--type",
                "technical",
                "--title",
                title,
                "--product",
                "demo",
                "--pipeline",
                "two-step",
            ],
            None,
        )["key"]
            .as_str()
            .unwrap()
            .to_string();
        let started = ws.ok(&["issue", "start", &key, "--worktree"], None);
        let path = PathBuf::from(started["worktree_path"].as_str().unwrap());
        assert_eq!(started["branch"], format!("idd/{key}").as_str());
        assert!(path.ends_with(format!("repo.wt/{key}")), "{path:?}");
        assert!(path.join(".popsicle/project.yaml").is_file());
        keys.push(key);
        paths.push(path);
    }
    // Code is isolated per worktree; state is shared.
    std::fs::write(paths[0].join("only-in-first.txt"), "x").unwrap();
    assert!(!paths[1].join("only-in-first.txt").exists());
    for path in &paths {
        let (out, code) = ws.run_in(path, &["issue", "list"], None);
        assert_eq!(code, 0, "{out}");
        assert_eq!(json(&out)["count"], "2");
    }
    let doctor = ws.ok(&["doctor"], None);
    assert!(doctor.get("warnings").is_none(), "{doctor}");

    // `git worktree remove` → doctor forgets the registration, no lingering warning.
    git(
        &ws.root,
        &["worktree", "remove", "--force", paths[0].to_str().unwrap()],
    );
    let doctor = ws.ok(&["doctor"], None);
    assert!(doctor.get("warnings").is_none(), "{doctor}");
    assert_eq!(doctor["worktrees_forgotten"], paths[0].to_str().unwrap());
    assert!(ws
        .ok(&["doctor"], None)
        .get("worktrees_forgotten")
        .is_none());
}

/// ADR-037: notes come back on `pipeline next` / `claim`; `context` lists the run.
#[test]
fn run_notes_and_context_report_progress() {
    let ws = Ws::new("context", 30);
    let run = ws.start_issue("context work");
    let next = ws.ok(&["pipeline", "next", "--run", &run], None);
    assert!(
        next["context"].as_str().unwrap().contains("context work"),
        "first stage carries the progress brief: {next}"
    );
    ws.ok(
        &[
            "run", "note", "--run", &run, "parser", "done;", "tests", "next",
        ],
        None,
    );
    let next = ws.ok(&["pipeline", "next", "--run", &run], None);
    let notes = &next["notes"];
    assert_eq!(notes[0]["body"], "parser done; tests next");
    assert_eq!(notes[0]["stage"], "build");
    let a = ws.session("agent-a");
    let claim = ws.ok(
        &["pipeline", "claim", "--run", &run, "--stage", "build"],
        Some(&a),
    );
    assert_eq!(claim["notes"][0]["body"], "parser done; tests next");
    let ctx = ws.ok(&["context", "--product", "demo"], None);
    let report = &ctx["report"];
    assert_eq!(report["active"][0]["stage"], "build");
    assert_eq!(report["active"][0]["last_note"], "parser done; tests next");
    assert!(report["active"][0]["claimed_by"]
        .as_str()
        .unwrap()
        .contains("agent-a"));
    assert!(ctx["markdown"].as_str().unwrap().contains("## 进行中"));
}
