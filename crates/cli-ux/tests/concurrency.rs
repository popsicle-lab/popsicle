//! Multi-process writes to one workspace (ADR-033; CollabI1, CollabI8).
//!
//! Each command is a separate `popsicle` process, so these tests exercise the
//! SQLite write lock rather than in-process state.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const N: usize = 8;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_popsicle")
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("popsicle-concurrency-{tag}-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

struct Ws {
    root: PathBuf,
    home: PathBuf,
}

impl Ws {
    fn new(tag: &str) -> Self {
        let root = temp_dir(tag);
        let home = temp_dir(&format!("{tag}-home"));
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        let pipelines = root.join(".popsicle/pipelines");
        std::fs::create_dir_all(&pipelines).unwrap();
        std::fs::write(
            pipelines.join("test-open.pipeline.yaml"),
            "name: test-open\ndescription: one open stage\nstages:\n  - name: implement\n    description: open\n",
        )
        .unwrap();
        let ws = Self { root, home };
        let (_, err, code) = ws.run(&["init"]);
        assert_eq!(code, 0, "init failed: {err}");
        ws
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(bin());
        cmd.args(args)
            .arg("--format")
            .arg("json")
            .current_dir(&self.root)
            .env("POPSICLE_HOME", &self.home)
            .env_remove("POPSICLE_PROJECT");
        cmd
    }

    fn run(&self, args: &[&str]) -> (String, String, i32) {
        let out = self.command(args).output().unwrap();
        (
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
            out.status.code().unwrap_or(-1),
        )
    }

    /// Start `n` copies of `args(i)` at once, then wait for all of them.
    fn run_parallel(&self, n: usize, args: impl Fn(usize) -> Vec<String>) -> Vec<(String, i32)> {
        let children: Vec<Child> = (0..n)
            .map(|i| {
                let a = args(i);
                let a: Vec<&str> = a.iter().map(String::as_str).collect();
                self.command(&a)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        children
            .into_iter()
            .map(|c| {
                let out = c.wait_with_output().unwrap();
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
                (text, out.status.code().unwrap_or(-1))
            })
            .collect()
    }

    fn create_issue(&self, title: &str) -> String {
        let (out, err, code) = self.run(&issue_create_args(title));
        assert_eq!(code, 0, "issue create failed: {err}");
        json_field(&out, "key")
    }
}

impl Drop for Ws {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn issue_create_args(title: &str) -> Vec<&str> {
    vec![
        "issue",
        "create",
        "--type",
        "technical",
        "--title",
        title,
        "--product",
        "demo",
        "--pipeline",
        "test-open",
    ]
}

fn json_field(text: &str, key: &str) -> String {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with('{'))
        .unwrap_or_else(|| panic!("no json in: {text}"));
    let v: serde_json::Value = serde_json::from_str(line).unwrap();
    v[key]
        .as_str()
        .unwrap_or_else(|| panic!("no {key} in: {line}"))
        .to_string()
}

fn count_listed(ws: &Ws, args: &[&str]) -> usize {
    let (out, err, code) = ws.run(args);
    assert_eq!(code, 0, "{args:?} failed: {err}");
    json_field(&out, "count").parse().unwrap()
}

#[test]
fn concurrent_issue_creates_get_distinct_numbers_and_none_is_lost() {
    let ws = Ws::new("issues");
    let results = ws.run_parallel(N, |i| {
        issue_create_args(&format!("parallel {i}"))
            .into_iter()
            .map(String::from)
            .collect()
    });
    let mut keys = BTreeSet::new();
    for (out, code) in &results {
        assert_eq!(*code, 0, "issue create failed: {out}");
        keys.insert(json_field(out, "key"));
    }
    assert_eq!(keys.len(), N, "duplicate issue numbers: {keys:?}");
    assert_eq!(count_listed(&ws, &["issue", "list"]), N);
}

#[test]
fn concurrent_doc_creates_get_distinct_ids_and_none_is_lost() {
    let ws = Ws::new("docs");
    let key = ws.create_issue("docs");
    let (out, err, code) = ws.run(&["issue", "start", &key]);
    assert_eq!(code, 0, "issue start failed: {err}");
    let run_id = json_field(&out, "run_id");
    let results = ws.run_parallel(N, |i| {
        [
            "doc",
            "create",
            "prd-writer",
            "--title",
            &format!("doc {i}"),
            "--run",
            &run_id,
        ]
        .into_iter()
        .map(String::from)
        .collect()
    });
    let mut ids = BTreeSet::new();
    for (out, code) in &results {
        assert_eq!(*code, 0, "doc create failed: {out}");
        ids.insert(json_field(out, "id"));
    }
    assert_eq!(ids.len(), N, "duplicate doc ids: {ids:?}");
    assert_eq!(count_listed(&ws, &["doc", "list", "--run", &run_id]), N);
    for id in &ids {
        assert!(
            artifact_exists(&ws.root, &run_id, id),
            "missing artifact {id}"
        );
    }
}

#[test]
fn concurrent_starts_of_one_issue_yield_exactly_one_run() {
    let ws = Ws::new("start");
    let key = ws.create_issue("start race");
    let results = ws.run_parallel(N, |_| vec!["issue".into(), "start".into(), key.clone()]);
    let started: Vec<_> = results.iter().filter(|(_, code)| *code == 0).collect();
    assert_eq!(started.len(), 1, "expected one winner: {results:?}");
    for (out, code) in results.iter().filter(|(_, code)| *code != 0) {
        assert!(
            out.contains("already has an active run"),
            "unexpected failure ({code}): {out}"
        );
    }
    let (out, _, _) = ws.run(&["issue", "show", &key]);
    assert_eq!(
        json_field(&out, "active_run_id"),
        json_field(&started[0].0, "run_id")
    );
}

fn artifact_exists(root: &Path, run_id: &str, doc_id: &str) -> bool {
    std::fs::read_dir(root.join(".popsicle/artifacts").join(run_id))
        .map(|entries| {
            entries.flatten().any(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(&format!("{doc_id}."))
            })
        })
        .unwrap_or(false)
}
