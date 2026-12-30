//! External evidence and the mainline through the real binary (PDR-025,
//! `cli-ux/external`). `gh` is a script: it answers from files the test
//! writes, unpacks what `popsicle check run` wrote elsewhere, and keeps a log.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

const WORKFLOW: &str = ".github/workflows/verify.yml";

struct Project {
    base: PathBuf,
    root: PathBuf,
    run: String,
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
    /// `source`: the rest of `external` after the workflow.
    fn new(tag: &str, source: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("external-{tag}"));
        std::fs::create_dir_all(base.join("gh")).unwrap();
        let base = base.canonicalize().unwrap();
        let root = base.join("repo");
        for dir in ["products/demo", ".popsicle/pipelines", ".github/workflows"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        let mut p = Self {
            base,
            root,
            run: String::new(),
        };
        let write = |rel: &str, text: &str| std::fs::write(p.root.join(rel), text).unwrap();
        write(WORKFLOW, "name: verify\n");
        write(
            ".popsicle/pipelines/one.pipeline.yaml",
            "name: one\ndescription: d\nstages:\n  - {name: verify, description: d, gate: [check: accept]}\n  - {name: rest, description: d, depends_on: [verify]}\n",
        );
        p.script();
        p.ok(&["init"]);
        let config = p.root.join(".popsicle/project.yaml");
        let yaml = std::fs::read_to_string(&config).unwrap()
            + &format!(
                "checks:\n  accept:\n    run: \"echo x >> $COUNT; cp report.json {{evidence_dir}}/r.json\"\n    external: {{workflow: {WORKFLOW}{source}}}\n"
            );
        std::fs::write(&config, yaml).unwrap();
        p.report("passed");
        sh(&p.root, "git init -q -b work");
        p.commit();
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
            "one",
        ];
        let key = p.ok(&create)["key"].as_str().unwrap().to_string();
        p.run = p.ok(&["issue", "start", &key])["run_id"]
            .as_str()
            .unwrap()
            .into();
        p.answer(
            "repo",
            &json!({"nameWithOwner": "us/ours", "defaultBranchRef": {"name": "main"}}),
        );
        p.answer("runs", &json!({ "workflow_runs": [] }));
        p.workflow_on_main(&sh(&p.root, &format!("git rev-parse HEAD:{WORKFLOW}")));
        p
    }

    fn script(&self) {
        let script = r#"#!/bin/sh
d=$(dirname "$0")/../gh
echo "$*" >> "$d/log"
case "$*" in
  "repo view"*) cat "$d/repo.json" ;;
  "run download"*) cp -R "$d/artifact/." "$7" ;;
  *graphql*) cat > "$d/query"; cat "$d/graphql.json" ;;
  *dispatches*) cat > "$d/dispatched.json" ;;
  *contents*) cat "$d/contents.json" ;;
  *artifacts*) cat "$d/artifacts.json" ;;
  *branches/*) cat "$d/branch.json" ;;
  *compare*) cat "$d/compare.json" ;;
  *workflows*runs*) cat "$d/runs.json" ;;
  *jobs*) cat "$d/jobs.json" ;;
  *) echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;
esac
"#;
        std::fs::create_dir_all(self.base.join("bin")).unwrap();
        let path = self.base.join("bin/gh");
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn answer(&self, name: &str, v: &Value) {
        std::fs::write(self.base.join(format!("gh/{name}.json")), v.to_string()).unwrap();
    }

    fn workflow_on_main(&self, blob: &str) {
        self.answer("contents", &json!({ "sha": blob }));
    }

    fn report(&self, status: &str) {
        let report = json!({
            "kind": "intent.acceptance_report", "schema_version": 2,
            "tool": {"name": "intent", "version": "0.6.0"},
            "file": "products/demo/intents/d.intent",
            "sources": [{"kind": "binding", "file": "report.json"}],
            "clauses": [{"id": "A/x", "status": status, "gap": null}],
            "gate": {"mode": "lenient", "expect": "pass", "verdict": "pass"},
        });
        std::fs::write(self.root.join("report.json"), report.to_string()).unwrap();
    }

    fn commit(&self) {
        sh(&self.root, COMMIT);
    }

    fn head(&self) -> String {
        sh(&self.root, "git rev-parse HEAD")
    }

    fn output(&self, dir: &Path, args: &[&str]) -> (Value, bool) {
        let path = std::env::var("PATH").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(dir)
            .env(
                "PATH",
                format!("{}:{path}", self.base.join("bin").display()),
            )
            .env("POPSICLE_HOME", self.base.join("home"))
            .env("COUNT", self.base.join("count"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), out.status.success())
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (v, ok) = self.output(&self.root, args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn fails(&self, args: &[&str]) -> String {
        let (v, ok) = self.output(&self.root, args);
        assert!(!ok, "popsicle {args:?} should fail: {v}");
        v["message"].as_str().unwrap().to_string()
    }

    /// What a runner does: a fresh clone, the check, the upload.
    fn on_github(&self, product: &str) {
        let clone = self.base.join("clone");
        let artifact = self.base.join("gh/artifact");
        let _ = std::fs::remove_dir_all(&clone);
        let _ = std::fs::remove_dir_all(&artifact);
        sh(&self.base, "git clone -q repo clone");
        let out = artifact.display().to_string();
        let args = [
            "check",
            "run",
            "accept",
            "--out",
            &out,
            "--product",
            product,
            "--base",
            "",
        ];
        let (v, ok) = self.output(&clone, &args);
        assert!(ok, "{v}");
        self.answer(
            "artifacts",
            &json!({ "artifacts": [{"name": format!("popsicle-accept-{product}"), "expired": false}] }),
        );
        self.listed(json!({}));
    }

    /// GitHub lists a finished run for HEAD, except for what `other` says.
    fn listed(&self, other: Value) {
        let mut run = json!({
            "id": 7, "run_attempt": 2, "event": "workflow_dispatch", "status": "completed",
            "conclusion": "success", "head_sha": self.head(), "path": WORKFLOW,
            "display_title": "popsicle accept demo",
            "head_repository": {"full_name": "us/ours"}, "html_url": "https://github.invalid/7",
            "created_at": "2026-12-31T00:00:00Z", "run_started_at": "2026-12-31T00:00:00Z",
            "updated_at": "2026-12-31T00:10:00Z",
        });
        for (k, v) in other.as_object().unwrap() {
            run[k] = v.clone();
        }
        self.answer("runs", &json!({ "workflow_runs": [run] }));
        self.answer(
            "jobs",
            &json!({ "jobs": [
                {"started_at": "2026-12-31T00:00:40Z", "completed_at": "2026-12-31T00:05:40Z"}
            ]}),
        );
    }

    fn complete(&self) -> Result<Value, String> {
        let args = [
            "pipeline", "stage", "complete", "verify", "--run", &self.run,
        ];
        let (v, ok) = self.output(&self.root, &args);
        if !ok {
            return Err(v["message"].as_str().unwrap().to_string());
        }
        let status = self.ok(&["pipeline", "status", "--run", &self.run]);
        Ok(status["checks"].as_array().unwrap().last().unwrap().clone())
    }

    fn executions(&self) -> usize {
        let text = std::fs::read_to_string(self.base.join("count")).unwrap_or_default();
        text.lines().count()
    }

    fn why_not(&self) -> String {
        let v = self.ok(&["check", "results", "accept", "--run", &self.run]);
        let run = &v["external"][0]["runs"][0];
        assert_eq!(run["counts"], false, "{v}");
        run["why_not"].as_str().unwrap().to_string()
    }
}

#[test]
fn a_workflow_result_counts_for_exactly_this_commit() {
    let p = Project::new("counts", ", dispatch: true, required: true");
    // Nothing yet: the stage waits, and the check does not run here.
    let why = p.complete().unwrap_err();
    assert!(why.contains("no run for this commit"), "{why}");
    p.on_github("demo");
    assert_eq!(p.executions(), 1);

    let check = p.complete().unwrap();
    assert_eq!(p.executions(), 1, "it ran on the runner only");
    assert_eq!(check["status"], "passed");
    let from = &check["external"];
    assert_eq!(
        (&from["repository"], &from["workflow"]),
        (&json!("us/ours"), &json!(WORKFLOW))
    );
    assert_eq!((&from["run_id"], &from["attempt"]), (&json!(7), &json!(2)));
    assert_eq!(
        (&from["queued_secs"], &from["run_secs"]),
        (&json!(40), &json!(300))
    );
    // Judged clause by clause like a local one, from the copy kept here.
    assert_eq!(check["acceptance"]["passed"], 1);
    assert_eq!(check["coverage"]["first_time"].as_array().unwrap().len(), 1);
    let kept = check["clauses"]["path"].as_str().unwrap();
    assert!(
        kept.starts_with(p.base.join("home").to_str().unwrap()),
        "{kept}"
    );
    assert!(Path::new(kept).is_file());
}

#[test]
fn what_does_not_match_is_shown_and_not_used() {
    let p = Project::new("refused", ", required: true");
    p.on_github("demo");
    let blob = sh(&p.root, &format!("git rev-parse HEAD:{WORKFLOW}"));
    for (other, reason) in [
        (json!({"event": "pull_request"}), "pull_request"),
        (
            json!({"head_repository": {"full_name": "they/ours"}}),
            "they/ours",
        ),
        (json!({"conclusion": "failure"}), "ended as failure"),
        (json!({"path": ".github/workflows/other.yml"}), "other.yml"),
        (
            json!({"status": "in_progress", "conclusion": null}),
            "not finished",
        ),
    ] {
        p.listed(other);
        assert!(p.why_not().contains(reason), "{}", p.why_not());
        assert!(p.complete().unwrap_err().contains(reason));
    }
    p.listed(json!({}));
    // A branch that changed the workflow does not testify for itself.
    p.workflow_on_main("0123");
    assert!(p.why_not().contains("cannot change what judges it"));
    p.workflow_on_main(&blob);

    // The merge commit GitHub makes for a pull request is not this commit.
    p.commit();
    p.listed(json!({}));
    assert!(p.why_not().contains("not this commit"), "{}", p.why_not());
    p.on_github("other");
    p.answer(
        "artifacts",
        &json!({ "artifacts": [{"name": "popsicle-accept-demo", "expired": false}] }),
    );
    assert!(p.why_not().contains("the product `other`"));
    p.answer(
        "artifacts",
        &json!({ "artifacts": [{"name": "popsicle-accept-demo", "expired": true}] }),
    );
    assert!(p.why_not().contains("expired"));

    // Altered, or with a file more.
    p.on_github("demo");
    let find = "find gh/artifact -name r.json";
    let report = p.base.join(sh(&p.base, find));
    let text = std::fs::read_to_string(&report).unwrap();
    std::fs::write(&report, text.clone() + " ").unwrap();
    assert!(p.why_not().contains("is not what was written"));
    std::fs::write(&report, text).unwrap();
    std::fs::write(p.base.join("gh/artifact/more"), "x").unwrap();
    assert!(p.why_not().contains("not the ones it lists"));
    std::fs::remove_file(p.base.join("gh/artifact/more")).unwrap();

    // The record leaves out where its clauses are, or points elsewhere.
    let manifest = p.base.join("gh/artifact/popsicle-check.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["record"]["clauses"]["path"] = "/etc/hosts".into();
    std::fs::write(&manifest, v.to_string()).unwrap();
    assert!(
        p.why_not().contains("did not bring along"),
        "{}",
        p.why_not()
    );
    std::fs::write(&manifest, text).unwrap();
    assert_eq!(p.complete().unwrap()["status"], "passed");
}

#[test]
fn delegating_starts_the_workflow_once_and_only_when_allowed() {
    let p = Project::new("delegate", ", dispatch: true");
    let delegate = ["check", "delegate", "accept", "--run", &p.run];
    p.answer("branch", &json!({ "commit": {"sha": "0123"} }));
    assert!(p.fails(&delegate).contains("push first"));
    p.answer("branch", &json!({ "commit": {"sha": p.head()} }));
    p.ok(&delegate);
    let sent = std::fs::read_to_string(p.base.join("gh/dispatched.json")).unwrap();
    let sent: Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent["ref"], "work");
    assert_eq!(sent["inputs"]["check"], "accept");
    assert_eq!(sent["inputs"]["product"], "demo");
    // Asked for, not listed yet; then listed and running.
    assert!(p.fails(&delegate).contains("a moment ago"));
    let running =
        json!({"status": "queued", "conclusion": null, "created_at": "2099-01-01T00:00:00Z"});
    p.listed(running);
    assert!(p.fails(&delegate).contains("being checked already"));
    let log = std::fs::read_to_string(p.base.join("gh/log")).unwrap();
    assert_eq!(log.matches("dispatches").count(), 1);

    // It is not required: while it runs, the check can run here.
    let check = p.complete().unwrap();
    assert_eq!((p.executions(), check.get("external")), (1, None));
    let log = std::fs::read_to_string(p.base.join("gh/log")).unwrap();
    assert_eq!(
        log.matches("dispatches").count(),
        1,
        "a stage starts nothing"
    );

    let p = Project::new("not-allowed", "");
    let why = p.fails(&["check", "delegate", "accept", "--run", &p.run]);
    assert!(why.contains("dispatch: true"), "{why}");
}

#[test]
fn a_result_is_not_written_into_the_checkout() {
    let p = Project::new("out", "");
    let why = p.fails(&["check", "run", "accept", "--out", "out"]);
    assert!(why.contains("make it dirty"), "{why}");
    let why = p.fails(&["check", "run", "nope", "--out", "/tmp/never"]);
    assert!(why.contains("does not run a check `nope`"), "{why}");
}

#[test]
fn the_mainline_names_what_broke_it_and_what_can_go_next() {
    let p = Project::new("mainline", "");
    let key = |title: &str| {
        let create = [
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
        p.ok(&create)["key"].as_str().unwrap().to_string()
    };
    let (a, b) = (key("a"), key("b"));
    p.ok(&["issue", "depend", &b, "--on", &a]);
    let checks = |conclusion: &str| {
        json!({"contexts": {"nodes": [{
            "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": conclusion,
            "checkSuite": {"workflowRun": {"workflow": {"name": "CI"}}},
        }]}})
    };
    let commit = |oid: &str, parent: Option<&str>, pr: u64, conclusion: &str| {
        let parents: Vec<Value> = parent.iter().map(|p| json!({ "oid": p })).collect();
        json!({
            "oid": oid, "messageHeadline": format!("Merge #{pr}"), "committedDate": "2026-12-31T00:00:00Z",
            "parents": {"nodes": parents}, "associatedPullRequests": {"nodes": [{"number": pr}]},
            "statusCheckRollup": checks(conclusion),
        })
    };
    let pr = |number: u64, issue: &str, conclusion: &str| {
        json!({
            "number": number, "title": issue, "url": "u", "isDraft": false, "mergeable": "MERGEABLE",
            "headRefName": format!("idd/{issue}"), "headRefOid": "h", "baseRefName": "main",
            "commits": {"nodes": [{"commit": {"statusCheckRollup": checks(conclusion)}}]},
        })
    };
    let answer = |history: Vec<Value>| {
        p.answer(
            "graphql",
            &json!({"data": {"repository": {
                "defaultBranchRef": {"target": {"history": {"nodes": history}}},
                // `b` was opened first, and has to wait all the same.
                "pullRequests": {"nodes": [pr(20, &b, "SUCCESS"), pr(21, &a, "SUCCESS")]},
            }}}),
        );
    };
    p.answer("compare", &json!({ "behind_by": 0 }));
    // `side` came in with a merge: main itself was never at it.
    answer(vec![
        commit("bad", Some("good"), 11, "FAILURE"),
        commit("side", Some("good"), 11, "FAILURE"),
        commit("good", None, 10, "SUCCESS"),
    ]);
    let v = p.ok(&["mainline"])["mainline"].clone();
    assert_eq!(v["steps"].as_array().unwrap().len(), 2);
    let ci = &v["health"][0];
    assert_eq!(
        (&ci["check"], &ci["blamed"]),
        (&json!("CI / test"), &json!("bad"))
    );
    assert_eq!(v["open"][0]["number"], 21);
    assert_eq!(v["open"][0]["can_merge"], true);
    assert_eq!(v["open"][1]["obstacles"], json!(["merge #21 first"]));

    // Two merges since it was last seen green: nobody is blamed.
    answer(vec![
        commit("bad", Some("mid"), 12, "FAILURE"),
        commit("mid", Some("good"), 11, "CANCELLED"),
        commit("good", None, 10, "SUCCESS"),
    ]);
    let ci = p.ok(&["mainline"])["mainline"]["health"][0].clone();
    assert_eq!(ci["blamed"], Value::Null);
    assert_eq!(ci["between"].as_array().unwrap().len(), 2);

    // Nothing is made up when GitHub cannot be asked.
    std::fs::remove_file(p.base.join("gh/repo.json")).unwrap();
    let (v, ok) = p.output(&p.root, &["mainline"]);
    assert!(!ok);
    assert_eq!(v["category"], "github", "{v}");
}
