//! Background checks through the real binary: real schedulers, real attempts,
//! real kills (PDR-020, `cli-ux/queue`).
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

struct Home {
    base: PathBuf,
}

impl Drop for Home {
    fn drop(&mut self) {
        // Nothing may go on working in a directory that is being removed.
        for pid in self.processes("queue") {
            let _ = Command::new("kill").args(["-9", &pid]).status();
        }
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn sh(dir: &Path, script: &str) {
    let ok = Command::new("sh")
        .args(["-ec", script])
        .current_dir(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "{script}");
}

const COMMIT: &str = "git add -A; git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -m c";

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

impl Home {
    fn new(tag: &str, slots: u32) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("queue-{tag}"));
        std::fs::create_dir_all(&base).unwrap();
        let base = base.canonicalize().unwrap();
        let h = Self { base };
        h.ok(&h.base, &["machine", "register", "--name", "desk"]);
        let slots = slots.to_string();
        h.ok(&h.base, &["machine", "configure", "--slots", &slots]);
        h
    }

    /// A project linked to the machine with one stage gated on `checks`.
    fn project(&self, name: &str, checks: &str, gates: &str) -> PathBuf {
        let root = self.base.join(name);
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        std::fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
        std::fs::write(
            root.join(".popsicle/pipelines/gated.pipeline.yaml"),
            format!("name: gated\ndescription: d\nstages:\n  - name: verify\n    description: d\n    gate: [{gates}]\n"),
        )
        .unwrap();
        self.ok(&root, &["init"]);
        let config = root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config).unwrap() + "checks:\n" + checks;
        std::fs::write(&config, yaml).unwrap();
        std::fs::write(root.join("input"), "one").unwrap();
        sh(&root, &format!("git init -q -b main; {COMMIT}"));
        self.ok(&root, &["machine", "link"]);
        root
    }

    fn run(&self, dir: &Path, args: &[&str]) -> (Value, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(dir)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env("OUT", &self.base)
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

    fn start(&self, root: &Path) -> String {
        let issue = self.ok(
            root,
            &[
                "issue",
                "create",
                "--type",
                "technical",
                "--title",
                "t",
                "--product",
                "demo",
                "--pipeline",
                "gated",
            ],
        );
        self.ok(root, &["issue", "start", issue["key"].as_str().unwrap()])["run_id"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn complete(&self, root: &Path, run: &str, extra: &[&str]) -> (Value, bool) {
        let base = ["pipeline", "stage", "complete", "verify", "--run", run];
        self.run(root, &[&base, extra].concat())
    }

    /// Submit through `stage complete`, which answers that there is no result.
    fn submit(&self, root: &Path, run: &str) {
        let (v, ok) = self.complete(root, run, &[]);
        assert!(!ok);
        assert_eq!(v["category"], "pending", "{v}");
    }

    fn jobs(&self) -> Vec<Value> {
        self.ok(&self.base, &["queue", "list"])["jobs"]
            .as_array()
            .unwrap()
            .clone()
    }

    fn job(&self, id: &str) -> Value {
        self.ok(&self.base, &["queue", "show", id])["job"].clone()
    }

    fn used_slots(&self) -> Value {
        self.ok(&self.base, &["machine", "show"])["machine"]["capacity"]["slots_used"].clone()
    }

    fn lines(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.base.join(file))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// Pids of this home's `popsicle queue …` processes. Which home a process
    /// works for is only in its environment.
    fn processes(&self, what: &str) -> Vec<String> {
        let home = format!("POPSICLE_HOME={}", self.base.join("home").display());
        let command = format!("popsicle {what}");
        if cfg!(target_os = "linux") {
            let read = |pid: &str, file: &str| {
                std::fs::read(format!("/proc/{pid}/{file}"))
                    .map(|b| String::from_utf8_lossy(&b).replace('\0', " "))
                    .unwrap_or_default()
            };
            return std::fs::read_dir("/proc")
                .unwrap()
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|pid| pid.bytes().all(|b| b.is_ascii_digit()))
                .filter(|pid| {
                    read(pid, "cmdline").contains(&command) && read(pid, "environ").contains(&home)
                })
                .collect();
        }
        let out = Command::new("ps")
            .args(["-A", "-E", "-ww", "-o", "pid=,command="])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|l| l.contains(&command) && l.contains(&home))
            .filter_map(|l| l.split_whitespace().next().map(str::to_string))
            .collect()
    }

    fn kill(&self, what: &str) {
        let pids = self.processes(what);
        assert!(!pids.is_empty(), "no `popsicle {what}` running");
        for pid in pids {
            let _ = Command::new("kill").args(["-9", &pid]).status();
        }
    }
}

fn only(jobs: Vec<Value>) -> Value {
    assert_eq!(jobs.len(), 1, "{jobs:#?}");
    jobs.into_iter().next().unwrap()
}

/// Submitting is not waiting; the job reads the commit, not the working tree;
/// asking again is the same job; its result completes the stage once.
#[test]
fn a_check_runs_on_its_commit_and_completes_the_stage() {
    let h = Home::new("commit", 1);
    let root = h.project(
        "a",
        "  unit: {run: \"sleep 1; cat input >> $OUT/seen; echo >> $OUT/seen\", background: true}\n",
        "check: unit",
    );
    let run = h.start(&root);
    std::fs::write(root.join("input"), "dirty").unwrap();
    let (v, ok) = h.complete(&root, &run, &[]);
    assert!(
        !ok && v["message"].as_str().unwrap().contains("commit"),
        "{v}"
    );
    assert!(h.jobs().is_empty());
    sh(&root, "git checkout -q input");

    h.submit(&root, &run);
    std::fs::write(root.join("input"), "changed while it runs").unwrap();
    let id = only(h.jobs())["id"].as_str().unwrap().to_string();
    let done = h.ok(&root, &["queue", "wait", &id])["job"].clone();
    assert_eq!(done["outcome"], "passed", "{done}");
    assert_eq!(h.lines("seen"), ["one"]);
    assert_eq!(h.used_slots(), 0);

    sh(&root, "git checkout -q input");
    let (v, ok) = h.complete(&root, &run, &[]);
    assert!(ok, "{v}");
    assert_eq!(h.lines("seen").len(), 1, "not run again");
    let checks = h.ok(&root, &["pipeline", "status", "--run", &run])["checks"].clone();
    let last = checks.as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        (&last["status"], &last["job"]["id"]),
        (&"passed".into(), &id.into())
    );
}

/// `ProveWithJobResult/same_commit`.
#[test]
fn a_result_does_not_carry_over_to_the_next_commit() {
    let h = Home::new("next", 2);
    let root = h.project(
        "a",
        "  unit: {run: \"cat input >> $OUT/seen; echo >> $OUT/seen\", background: true}\n",
        "check: unit",
    );
    let run = h.start(&root);
    h.submit(&root, &run);
    until("first job", || only(h.jobs())["state"] == "done");
    std::fs::write(root.join("input"), "two").unwrap();
    sh(&root, COMMIT);
    let (v, ok) = h.complete(&root, &run, &["--wait"]);
    assert!(ok, "{v}");
    assert_eq!(h.lines("seen"), ["one", "two"]);
}

/// Two projects want the one heavy slot: one after the other. A light check
/// runs beside them.
#[test]
fn heavy_checks_take_turns_and_light_ones_go_beside_them() {
    let h = Home::new("turns", 4);
    let heavy = "echo start >> $OUT/heavy; sleep 2; echo end >> $OUT/heavy";
    let checks = format!(
        "  heavy: {{run: \"{heavy}\", background: true, resources: {{slots: 3}}}}\n  light: {{run: \"cp $OUT/heavy $OUT/during\", background: true}}\n"
    );
    let a = h.project("a", &checks, "check: heavy");
    let b = h.project("b", &checks, "check: heavy, check: light");
    let (ra, rb) = (h.start(&a), h.start(&b));
    h.submit(&a, &ra);
    until("a started", || h.lines("heavy") == ["start"]);
    let (v, _) = h.complete(&b, &rb, &[]);
    assert!(v["message"].as_str().unwrap().contains("slots"), "{v}");
    let (v, ok) = h.complete(&b, &rb, &["--wait"]);
    assert!(ok, "{v}");
    assert_eq!(h.lines("heavy"), ["start", "end", "start", "end"]);
    assert_eq!(h.lines("during"), ["start"], "light ran during the first");
    assert_eq!(h.used_slots(), 0);
}

/// The scheduler is not the attempt's parent in anything that matters.
#[test]
fn killing_the_scheduler_loses_nothing() {
    let h = Home::new("scheduler", 1);
    let check = "  unit: {run: \"echo start >> $OUT/log; sleep 3; echo end >> $OUT/log\", background: true}\n";
    let a = h.project("a", check, "check: unit");
    let b = h.project("b", check, "check: unit");
    let (ra, rb) = (h.start(&a), h.start(&b));
    h.submit(&a, &ra);
    until("a started", || h.lines("log") == ["start"]);
    h.submit(&b, &rb);
    h.kill("queue work");
    assert_eq!(h.used_slots(), 1, "nothing is given away blindly");
    let (v, ok) = h.complete(&b, &rb, &["--wait"]);
    assert!(ok, "{v}");
    assert_eq!(h.lines("log"), ["start", "end", "start", "end"]);
    assert!(h.complete(&a, &ra, &[]).1);
    for job in h.jobs() {
        assert_eq!(job["attempts"].as_array().unwrap().len(), 1, "{job}");
    }
}

/// `ReconcileAttempt`: a killed attempt is an interruption, not a failure of
/// the code; what it started is ended before the slot goes to the next try.
#[test]
fn a_killed_attempt_is_cleaned_up_and_tried_again() {
    let h = Home::new("killed", 1);
    let root = h.project(
        "a",
        "  unit: {run: \"echo start >> $OUT/log; [ -e $OUT/second ] || { touch $OUT/second; sleep 4; echo survived >> $OUT/log; }\", background: true}\n",
        "check: unit",
    );
    let run = h.start(&root);
    h.submit(&root, &run);
    until("started", || h.lines("log") == ["start"]);
    // Only the attempt's process, not the shell and sleep it started.
    h.kill("queue run-attempt");
    let (v, ok) = h.complete(&root, &run, &["--wait"]);
    assert!(ok, "{v}");
    let job = only(h.jobs());
    let outcomes: Vec<&str> = job["attempts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["outcome"].as_str().unwrap())
        .collect();
    assert_eq!(outcomes, ["interrupted", "passed"]);
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(h.lines("log"), ["start", "start"], "the first was ended");
    assert_eq!(h.used_slots(), 0);
}

#[test]
fn outcomes_are_told_apart_and_only_the_machines_fault_is_retried() {
    let h = Home::new("outcomes", 1);
    let root = h.project(
        "a",
        "  code: {run: \"exit 1\", background: true}\n  machine: {run: \"exit 75\", background: true, retries: 2}\n  before: {run: \"true\", preflight: \"echo no network >&2; false\", background: true, retries: 0}\n  slow: {run: \"sleep 30\", background: true, timeout_minutes: 0}\n",
        "check: code, check: machine, check: before, check: slow",
    );
    let run = h.start(&root);
    let (v, ok) = h.complete(&root, &run, &["--wait"]);
    assert!(!ok);
    assert_eq!(v["category"], "gate", "{v}");
    let jobs = h.jobs();
    for (check, outcome, attempts) in [
        ("code", "failed", 1),
        ("machine", "environment", 3),
        ("before", "environment", 1),
        ("slow", "timed_out", 1),
    ] {
        let job = jobs.iter().find(|j| j["check"] == check).unwrap();
        assert_eq!(job["outcome"], outcome, "{job:#}");
        assert_eq!(
            job["attempts"].as_array().unwrap().len(),
            attempts,
            "{check}"
        );
    }
    let before = jobs.iter().find(|j| j["check"] == "before").unwrap();
    assert!(before["attempts"][0]["detail"]
        .as_str()
        .unwrap()
        .contains("no network"));
    assert_eq!(h.used_slots(), 0);
}

#[test]
fn a_running_check_can_be_canceled_and_taken_up_again() {
    let h = Home::new("cancel", 1);
    let root = h.project(
        "a",
        "  unit: {run: \"echo start >> $OUT/log; [ -e $OUT/go ] || sleep 30\", background: true}\n",
        "check: unit",
    );
    let run = h.start(&root);
    h.submit(&root, &run);
    until("started", || h.lines("log") == ["start"]);
    let id = only(h.jobs())["id"].as_str().unwrap().to_string();
    let job = h.ok(&root, &["queue", "cancel", &id])["job"].clone();
    assert_eq!(
        (&job["state"], &job["outcome"]),
        (&"canceled".into(), &"canceled".into())
    );
    assert_eq!(h.used_slots(), 0);
    assert!(h.processes("queue run-attempt").is_empty());
    std::fs::write(h.base.join("go"), "").unwrap();
    assert!(h.complete(&root, &run, &["--wait"]).1);
    assert_eq!(h.job(&id)["attempts"].as_array().unwrap().len(), 2);
}

/// Paused: waits and says so; resuming wakes the queue without anyone asking.
#[test]
fn a_paused_machine_keeps_the_check_waiting() {
    let h = Home::new("paused", 1);
    let root = h.project(
        "a",
        "  unit: {run: \"echo ran >> $OUT/log\", background: true}\n",
        "check: unit",
    );
    let run = h.start(&root);
    h.ok(&root, &["machine", "pause"]);
    let (v, _) = h.complete(&root, &run, &[]);
    assert!(v["message"].as_str().unwrap().contains("paused"), "{v}");
    std::thread::sleep(Duration::from_secs(2));
    assert!(h.lines("log").is_empty());
    h.ok(&root, &["machine", "resume"]);
    until("ran", || h.lines("log") == ["ran"]);
}

/// With `reuse`, a second run on the same commit takes the first run's result
/// although the first has not completed its stage.
#[test]
fn a_finished_job_serves_another_run_on_the_same_commit() {
    let h = Home::new("shared", 2);
    let root = h.project(
        "a",
        "  unit: {run: \"sleep 1; echo ran >> $OUT/log\", background: true, reuse: same-commit}\n",
        "check: unit",
    );
    let (r1, r2) = (h.start(&root), h.start(&root));
    h.submit(&root, &r1);
    h.submit(&root, &r2);
    let (v, ok) = h.complete(&root, &r2, &["--wait"]);
    assert!(ok, "{v}");
    assert!(h.complete(&root, &r1, &[]).1);
    assert_eq!(h.lines("log"), ["ran"]);
    let status = h.ok(&root, &["pipeline", "status", "--run", &r2]);
    assert_eq!(status["checks"][0]["reused_from"][0]["run_id"], r1.as_str());
}
