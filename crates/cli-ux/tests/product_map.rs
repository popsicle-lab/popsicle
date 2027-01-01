//! The product map through the real binary (PDR-024, `cli-ux/map`). The
//! requirements are what intent-lang prints for its own examples (a ticket
//! desk, and lifecycles), so this also runs where `intent` is older.

use std::os::unix::fs::PermissionsExt;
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

const FILE: &str = "products/tickets/intents/tickets.intent";

impl Project {
    fn new(tag: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("map-{tag}"));
        let root = base.join("repo");
        let p = Self { base, root };
        for dir in [
            "products/tickets/intents",
            "products/tickets/tasks/daily-ops",
            "products/flow/intents",
            "products/empty",
            ".popsicle/pipelines",
        ] {
            std::fs::create_dir_all(p.root.join(dir)).unwrap();
        }
        p.write(
            "products/tickets/tasks/daily-ops/T-TI-0001-close.md",
            "---\ntask_id: T-TI-0001\nslug: close\ntitle: \"close\"\njourney_stage: daily-ops\nrelated_intents:\n  - \"tickets/tickets#Close\"\n---\n\n# close\n",
        );
        p.write(
            ".popsicle/pipelines/one.pipeline.yaml",
            "name: one\ndescription: d\nstages:\n  - {name: verify, description: d, gate: [check: accept]}\n  - {name: rest, description: d, depends_on: [verify]}\n",
        );
        p.intent("1");
        p.ok(&["init"]);
        let config = p.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config).unwrap()
            + "checks:\n  accept: {run: \"cp report.json {evidence_dir}/r.json\"}\n";
        std::fs::write(&config, yaml).unwrap();
        p.write("report.json", "{}");
        p.sh("git init -q -b main");
        p.commit();
        p
    }

    /// An `intent` that prints the recorded artifacts, as this version.
    fn intent(&self, schema_version: &str) {
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/map");
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = --version ] && echo 'intent 0.5.0 (40a4c63)' && exit\nproduct=$(basename \"$(dirname \"$4\")\")\nsed 's/\"schema_version\": 1/\"schema_version\": {schema_version}/' {fixtures}/$product.json\n"
        );
        let path = self.base.join("intent");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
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

    fn output(&self, args: &[&str]) -> (String, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .current_dir(&self.root)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env("INTENT_BIN", self.base.join("intent"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        (text, out.status.success())
    }

    fn run(&self, args: &[&str]) -> (Value, bool) {
        let (text, ok) = self.output(&[args, &["--format", "json"]].concat());
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), ok)
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (v, ok) = self.run(args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn map(&self, product: &str) -> Value {
        self.ok(&["product", "map", product])["map"].clone()
    }

    /// An acceptance that finds these clauses on a new commit.
    fn verify(&self, clauses: &[(&str, &str)]) {
        // Records have whole seconds, and the last one counts.
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let clauses: Vec<Value> = clauses
            .iter()
            .map(|(id, status)| json!({"id": id, "status": status, "gap": null}))
            .collect();
        let report = json!({
            "kind": "intent.acceptance_report", "schema_version": 2,
            "tool": {"name": "intent", "version": "0.6.0"},
            "file": FILE,
            "sources": [{"kind": "binding", "file": "report.json"}],
            "clauses": clauses,
            "gate": {"mode": "lenient", "expect": "pass", "verdict": "pass"},
        });
        self.write("report.json", &report.to_string());
        self.commit();
        let create = [
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "t",
            "--product",
            "tickets",
            "--pipeline",
            "one",
        ];
        let key = self.ok(&create)["key"].as_str().unwrap().to_string();
        let run = self.ok(&["issue", "start", &key])["run_id"].clone();
        let run = run.as_str().unwrap();
        self.run(&["pipeline", "stage", "complete", "verify", "--run", run]);
    }
}

fn clause<'a>(map: &'a Value, id: &str) -> &'a Value {
    let rule = id.split('/').next().unwrap();
    let clauses = &map["rules"][format!("{FILE}#{rule}")]["clauses"];
    let found = clauses.as_array().unwrap().iter().find(|c| c["id"] == id);
    found.unwrap_or_else(|| panic!("{id}: {clauses}"))
}

const ALL: &[&str] = &[
    "Close/active",
    "Close/closed",
    "Close/frame",
    "Close/example[0]",
];

#[test]
fn evidence_is_told_apart_from_its_absence_and_from_older_evidence() {
    let p = Project::new("evidence");
    let m = p.map("tickets");
    assert_eq!(m["name"], "售后工单");
    assert_eq!(m["capabilities"][0]["name"], "自助售后");
    assert_eq!(m["capabilities"][0]["description"], "客户从提交到关单");
    // Declared, and nothing is promised for it.
    assert_eq!(m["capabilities"][1]["promises"], json!([]));
    assert_eq!(m["capabilities"][1]["verdict"], Value::Null);
    let promise = &m["capabilities"][0]["promises"][0];
    assert_eq!(promise["name"], "客户能自己关单");
    assert_eq!(promise["verdict"], "no_evidence");
    assert_eq!(clause(&m, "Close/active")["shown"], "no_evidence");
    assert_eq!(clause(&m, "Close/active")["current"], false);
    let rule = &m["rules"][format!("{FILE}#Close")];
    assert_eq!(rule["doc"], "客户确认问题已解决");
    assert_eq!(rule["tasks"][0]["id"], "T-TI-0001");
    assert_eq!(rule["examples"][0]["title"], "关闭一张加急工单");

    let passed: Vec<(&str, &str)> = ALL.iter().map(|id| (*id, "passed")).collect();
    p.verify(&passed);
    let m = p.map("tickets");
    assert_eq!(m["capabilities"][0]["promises"][0]["verdict"], "holds");
    assert_eq!(clause(&m, "Close/closed")["current"], true);
    assert_eq!(m["evidence"][0]["acceptance"]["current"], true);

    // The work goes on: it held, on another commit.
    p.commit();
    let m = p.map("tickets");
    let c = clause(&m, "Close/closed");
    assert_eq!(c["state"], "passed", "what was found stays");
    assert_eq!(
        (&c["shown"], &c["current"]),
        (&json!("held_before"), &json!(false))
    );
    assert_eq!(
        m["capabilities"][0]["promises"][0]["verdict"],
        "held_before"
    );
    assert_eq!(m["counts"]["holds"], 0);
    let acceptance = &m["evidence"][0]["acceptance"];
    assert_eq!(acceptance["reasons"][0]["code"], "other_commit");
    let (text, _) = p.output(&["product", "map", "tickets"]);
    assert!(text.contains("held before"), "{text}");
    assert!(text.contains("not about what is there now"), "{text}");
    let last = p.ok(&["context"])["report"]["acceptance"].clone();
    assert_eq!(last["status"], "passed");
    assert_eq!(last["misfits"][0]["code"], "other_commit", "{last}");
    p.verify(&passed);
    assert_eq!(
        p.ok(&["context"])["report"]["acceptance"]["misfits"],
        json!([])
    );
    p.write("untracked", "x");
    let m = p.map("tickets");
    assert_eq!(clause(&m, "Close/closed")["shown"], "held_before");
    let reasons = &m["evidence"][0]["acceptance"]["reasons"];
    assert_eq!(reasons[0]["code"], "changed_now");
    std::fs::remove_file(p.root.join("untracked")).unwrap();

    // A failure is found from the clause up to the capability.
    let mut failed = passed.clone();
    failed[1].1 = "failed";
    p.verify(&failed);
    let m = p.map("tickets");
    assert_eq!(clause(&m, "Close/closed")["shown"], "violated");
    assert_eq!(m["capabilities"][0]["promises"][0]["verdict"], "violated");
    assert_eq!(m["capabilities"][0]["verdict"], "violated");
    assert_eq!(m["verdict"], "violated");

    // Let through by a lenient gate: not proven, and not without evidence.
    let mut let_through = passed.clone();
    let_through[0].1 = "unexercised";
    let_through[1].1 = "manual-pending";
    p.verify(&let_through);
    let m = p.map("tickets");
    assert_eq!(clause(&m, ALL[0])["shown"], "unproven");
    assert_eq!(clause(&m, ALL[1])["shown"], "no_evidence");
    assert_eq!(clause(&m, ALL[1])["state"], "no_evidence");
    assert_eq!(m["verdict"], "unproven");
    let last = p.ok(&["context"])["report"]["acceptance"].clone();
    assert_eq!(
        (&last["status"], &last["unproven"]),
        (&json!("passed"), &json!(2))
    );
}

/// Another worktree may verify an older commit later.
#[test]
fn an_older_commit_verified_later_does_not_hide_the_current_one() {
    let p = Project::new("older");
    p.sh("git branch old");
    p.verify(&[("Close/closed", "passed")]);
    let at = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "old"])
            .current_dir(&p.root)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    // The same record again, as of the older commit and an hour later.
    let runs = std::fs::read_dir(p.base.join("home/workspaces"))
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path()
        .join("runs");
    let file = std::fs::read_dir(&runs)
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    let mut later: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let check = &mut later["checks"][0];
    check["commit"] = at.trim().into();
    check["finished_at"] = (check["finished_at"].as_u64().unwrap() + 3600).into();
    let mut both: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let check = later["checks"][0].clone();
    both["checks"].as_array_mut().unwrap().push(check);
    std::fs::write(&file, both.to_string()).unwrap();
    assert_eq!(clause(&p.map("tickets"), "Close/closed")["current"], true);
}

#[test]
fn results_of_another_branch_say_nothing_here() {
    let p = Project::new("branch");
    p.sh("git checkout -q -b side");
    p.verify(&[("Close/closed", "failed")]);
    assert_eq!(p.map("tickets")["verdict"], "violated");
    p.sh("git checkout -q main");
    let m = p.map("tickets");
    assert_eq!(clause(&m, "Close/closed")["shown"], "no_evidence");
}

#[test]
fn lifecycles_and_rules_without_a_promise_are_shown_as_printed() {
    let p = Project::new("flow");
    let m = p.map("flow");
    // Nothing is made up where nothing is said.
    assert_eq!((&m["name"], &m["missing"]), (&Value::Null, &json!([])));
    assert_eq!(m["capabilities"], json!([]));
    let rules = m["rules"].as_object().unwrap().len();
    assert_eq!(m["unclassified"].as_array().unwrap().len(), rules);
    let lifecycles = m["lifecycles"].as_array().unwrap();
    let ticket = lifecycles
        .iter()
        .find(|l| l["id"] == "Ticket.status")
        .unwrap();
    let close = ticket["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["operation"] == "Close")
        .unwrap();
    assert!(close["rule"].as_str().unwrap().ends_with("#Close"));
    assert!(close["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == "Close/closed" && c["shown"] == "no_evidence"));
}

#[test]
fn what_cannot_be_read_says_why() {
    let p = Project::new("why");
    let all = p.ok(&["product", "map"])["products"].clone();
    let of = |name: &str| {
        let all = all.as_array().unwrap();
        all.iter().find(|x| x["product"] == name).cloned().unwrap()
    };
    assert_eq!(of("tickets")["promises"], 2);
    assert_eq!(of("tickets")["name"], "售后工单");
    assert!(of("empty")["why"]
        .as_str()
        .unwrap()
        .contains("no requirements"));

    p.intent("9");
    let (v, ok) = p.run(&["product", "map", "tickets"]);
    assert!(!ok);
    assert!(v["message"].as_str().unwrap().contains("version 9"), "{v}");
    // One page less is no reason to lose the rest.
    p.ok(&["product", "map"]);
    p.ok(&["issue", "list"]);
}
