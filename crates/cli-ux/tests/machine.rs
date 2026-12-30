//! One machine shared by several projects, through the real binary (PDR-016,
//! `cli-ux/machine`).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Home {
    base: PathBuf,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Home {
    fn new(tag: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("machine-{tag}"));
        std::fs::create_dir_all(&base).unwrap();
        Self { base }
    }

    fn project(&self, name: &str) -> PathBuf {
        let root = self.base.join(name);
        std::fs::create_dir_all(&root).unwrap();
        self.ok(&root, &["init"]);
        root
    }

    fn output(&self, dir: &Path, args: &[&str]) -> (String, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .current_dir(dir)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = [out.stdout, out.stderr].concat();
        (
            String::from_utf8_lossy(&text).into_owned(),
            out.status.success(),
        )
    }

    fn json(&self, dir: &Path, args: &[&str]) -> (Value, bool) {
        let (text, ok) = self.output(dir, &[args, &["--format", "json"]].concat());
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), ok)
    }

    fn ok(&self, dir: &Path, args: &[&str]) -> Value {
        let (v, ok) = self.json(dir, args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn machine(&self, dir: &Path) -> Value {
        self.ok(dir, &["machine", "show"])["machine"].clone()
    }
}

fn codes(machine: &Value) -> Vec<&str> {
    let refusals = machine["refusals"].as_array().unwrap();
    assert_eq!(machine["can_accept"], refusals.is_empty());
    refusals
        .iter()
        .map(|r| r["code"].as_str().unwrap())
        .collect()
}

#[test]
fn two_projects_share_one_machine_and_a_third_may_not_use_it() {
    let h = Home::new("share");
    let (a, b, c) = (h.project("a"), h.project("b"), h.project("c"));
    assert_eq!(
        h.ok(&a, &["machine", "list"])["machines"],
        serde_json::json!([])
    );
    let (err, ok) = h.json(&a, &["machine", "show"]);
    assert!(!ok);
    assert_eq!(err["next"], "popsicle machine register");

    let id = h.ok(&a, &["machine", "register", "--name", "desk"])["machine"]["id"].clone();
    h.ok(&a, &["machine", "link"]);
    h.ok(&b, &["machine", "register"]);
    h.ok(&b, &["machine", "link"]);
    for dir in [&a, &b] {
        let m = h.machine(dir);
        assert_eq!(
            (&m["id"], &m["name"], &m["local"]),
            (&id, &"desk".into(), &true.into())
        );
        assert_eq!(codes(&m), Vec::<&str>::new());
        assert_eq!(m["online"], true);
        assert_eq!(m["observation"]["stale"], false);
    }
    assert_eq!(codes(&h.machine(&c)), ["not_linked"]);

    // Registering over and over adds no capacity.
    for _ in 0..3 {
        h.ok(&c, &["machine", "register"]);
    }
    let list = h.ok(&c, &["machine", "list"])["machines"].clone();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["projects"].as_array().unwrap().len(), 2);

    h.ok(&b, &["machine", "rename", "lab"]);
    let m = h.machine(&a);
    assert_eq!((&m["id"], &m["name"]), (&id, &"lab".into()));
    assert_eq!(codes(&m), Vec::<&str>::new());

    // The hashed system identifier stays inside the registry.
    let host = storage::machines::Host::current(&h.base).unwrap();
    assert!(!list.to_string().contains(&host.key));

    h.ok(&b, &["machine", "unlink"]);
    assert_eq!(codes(&h.machine(&b)), ["not_linked"]);
    assert_eq!(codes(&h.machine(&a)), Vec::<&str>::new());
}

#[test]
fn pausing_is_seen_by_every_project_until_resumed() {
    let h = Home::new("pause");
    let (a, b) = (h.project("a"), h.project("b"));
    h.ok(&a, &["machine", "register"]);
    for dir in [&a, &b] {
        h.ok(dir, &["machine", "link"]);
    }
    h.ok(&a, &["machine", "pause", "--reason", "demo at noon"]);
    // Registering again does not lift the pause.
    h.ok(&b, &["machine", "register"]);
    for dir in [&a, &b] {
        let m = h.machine(dir);
        assert_eq!(codes(&m), ["paused"]);
        let message = m["refusals"][0]["message"].as_str().unwrap();
        assert!(message.contains("demo at noon"), "{message}");
        let (text, _) = h.output(dir, &["machine", "show"]);
        assert!(text.contains(": no (paused since"), "{text}");
    }
    h.ok(&b, &["machine", "resume"]);
    for dir in [&a, &b] {
        assert_eq!(codes(&h.machine(dir)), Vec::<&str>::new());
    }

    h.ok(&a, &["machine", "retire"]);
    let (err, ok) = h.json(&a, &["machine", "pause"]);
    assert!(!ok);
    assert_eq!(err["category"], "machine-retired");
    assert_eq!(codes(&h.machine(&b)), ["retired"]);
}

#[test]
fn a_project_is_its_workspace_id_not_its_directory() {
    let h = Home::new("identity");
    let a = h.project("a");
    h.ok(&a, &["machine", "register"]);
    h.ok(&a, &["machine", "link"]);
    let copy = h.base.join("a-copy");
    std::fs::create_dir_all(copy.join(".popsicle")).unwrap();
    std::fs::copy(
        a.join(".popsicle/project.yaml"),
        copy.join(".popsicle/project.yaml"),
    )
    .unwrap();
    h.ok(&copy, &["machine", "link"]);
    let m = h.machine(&copy);
    assert_eq!(codes(&m), Vec::<&str>::new());
    assert_eq!(m["projects"].as_array().unwrap().len(), 1);
    // A copy that becomes its own project has to be linked itself.
    h.ok(&copy, &["init", "--new-id"]);
    assert_eq!(codes(&h.machine(&copy)), ["not_linked"]);
}

#[test]
fn purging_a_project_withdraws_its_use() {
    let h = Home::new("purge");
    let (a, b) = (h.project("a"), h.project("b"));
    h.ok(&a, &["machine", "register"]);
    for dir in [&a, &b] {
        h.ok(dir, &["machine", "link"]);
        h.ok(dir, &["project", "add", dir.to_str().unwrap()]);
    }
    h.ok(&a, &["project", "remove", "b", "--purge"]);
    let projects = h.machine(&a)["projects"].clone();
    assert_eq!(projects.as_array().unwrap().len(), 1);
    assert_eq!(projects[0]["name"], "a");
}

/// `cli-ux/machine#ReserveMachine/compatible` as a project sees it.
#[test]
fn fit_tells_what_a_check_lacks_on_each_machine() {
    let h = Home::new("fit");
    let a = h.project("a");
    let config = a.join(".popsicle/project.yaml");
    let yaml = std::fs::read_to_string(&config).unwrap()
        + "checks:\n  heavy: {run: make heavy, resources: {slots: 3, tools: [docker], pool: ci}}\n  light: {run: make light}\n";
    std::fs::write(&config, yaml).unwrap();
    h.ok(&a, &["machine", "register", "--name", "desk"]);
    let fit = |check: &str| {
        let v = h.ok(&a, &["machine", "fit", check])["fit"][0].clone();
        let codes: Vec<String> = v["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["code"].as_str().unwrap().to_string())
            .collect();
        (
            v["fits"].as_bool().unwrap(),
            v["waiting_helps"].as_bool().unwrap(),
            codes,
        )
    };
    let (fits, waiting_helps, codes) = fit("heavy");
    assert!(!fits && !waiting_helps);
    assert_eq!(
        codes,
        ["not_linked", "missing_tools", "not_in_pool", "too_large"]
    );

    h.ok(&a, &["machine", "link"]);
    h.ok(
        &a,
        &[
            "machine",
            "configure",
            "--slots",
            "4",
            "--tool",
            "docker,rust",
        ],
    );
    h.ok(&a, &["machine", "pool", "add", "ci"]);
    assert_eq!(fit("heavy"), (true, false, vec![]));
    let m = h.machine(&a);
    assert_eq!(m["capacity"]["slots"], 4);
    assert_eq!(m["executors"][0]["kind"], "local");

    h.ok(&a, &["machine", "pause"]);
    assert_eq!(fit("light"), (false, true, vec!["paused".to_string()]));
    let (text, _) = h.output(&a, &["machine", "fit", "light"]);
    assert!(
        text.contains("desk: not now (the machine is paused)"),
        "{text}"
    );
    assert!(!h.json(&a, &["machine", "fit", "nope"]).1);
}
