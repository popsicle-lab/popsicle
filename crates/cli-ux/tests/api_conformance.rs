//! HTTP API v1 against a real `popsicle serve` (ADR-040): the api-spec
//! conformance suite, CLI ⇄ API agreement (CollabI13), `--server`, the
//! change feed, and route / openapi.yaml parity.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_popsicle")
}

struct Daemon {
    base: PathBuf,
    root: PathBuf,
    home: PathBuf,
    url: String,
    token: String,
    child: Child,
}

impl Daemon {
    fn start(tag: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("api-{tag}"));
        let root = base.join("repo");
        let home = base.join("home");
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        std::fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
        std::fs::write(
            root.join(".popsicle/pipelines/conformance.pipeline.yaml"),
            api_spec::FIXTURE_PIPELINE,
        )
        .unwrap();
        let init = cli(&root, &home, &["init"]);
        assert!(init.1 == 0, "init: {}", init.0);
        let child = Command::new(bin())
            .args(["serve", "--format", "json"])
            .current_dir(&root)
            .env("POPSICLE_HOME", &home)
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let info_path = home.join("daemon.json");
        let deadline = Instant::now() + Duration::from_secs(20);
        let info: Value = loop {
            if let Some(v) = std::fs::read_to_string(&info_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
            {
                break v;
            }
            assert!(Instant::now() < deadline, "daemon did not start");
            std::thread::sleep(Duration::from_millis(50));
        };
        Self {
            base,
            root,
            home,
            url: info["url"].as_str().unwrap().into(),
            token: info["token"].as_str().unwrap().into(),
            child,
        }
    }

    fn cli(&self, args: &[&str]) -> (String, i32) {
        cli(&self.root, &self.home, args)
    }

    fn api(&self, method: &str, path: &str) -> Value {
        reqwest::blocking::Client::new()
            .request(method.parse().unwrap(), format!("{}{}", self.url, path))
            .bearer_auth(&self.token)
            .send()
            .unwrap()
            .json()
            .unwrap()
    }

    fn target(&self) -> api_spec::conformance::Target {
        api_spec::conformance::Target {
            base: self.url.clone(),
            token: self.token.clone(),
            project: None,
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn cli(root: &Path, home: &Path, args: &[&str]) -> (String, i32) {
    let out = Command::new(bin())
        .args(args)
        .args(["--format", "json"])
        .current_dir(root)
        .env("POPSICLE_HOME", home)
        .env_remove("POPSICLE_PROJECT")
        .env_remove("POPSICLE_SESSION")
        .env_remove("POPSICLE_TOKEN")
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

fn json(text: &str) -> Value {
    serde_json::from_str(text.lines().find(|l| l.starts_with('{')).unwrap_or("null")).unwrap()
}

#[test]
fn local_daemon_passes_the_conformance_suite() {
    let d = Daemon::start("suite");
    // CollabI12: the daemon is reachable only on the loopback address.
    assert!(d.url.starts_with("http://127.0.0.1:"), "{}", d.url);
    let failed: Vec<_> = api_spec::conformance::run(&d.target())
        .into_iter()
        .filter(|c| c.outcome.is_err())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
    // The suite is not vacuous: against a wrong token every stateful case fails.
    let wrong = api_spec::conformance::Target {
        token: "wrong".into(),
        ..d.target()
    };
    let results = api_spec::conformance::run(&wrong);
    assert_eq!(results.len(), 7);
    assert!(
        results.iter().filter(|c| c.outcome.is_err()).count() >= 6,
        "{results:#?}"
    );
}

/// CollabI13: what the API changes, the CLI sees identically, and back.
#[test]
fn api_and_cli_agree() {
    let d = Daemon::start("agree");
    let created = d.cli(&[
        "issue",
        "create",
        "--type",
        "technical",
        "--title",
        "via cli",
        "--product",
        "demo",
        "--pipeline",
        "conformance",
    ]);
    let key = json(&created.0)["key"].as_str().unwrap().to_string();
    let run = json(&d.cli(&["issue", "start", &key]).0)["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    for (cli_args, path) in [
        (vec!["issue", "list"], "/v1/issues".to_string()),
        (
            vec!["issue", "show", key.as_str()],
            format!("/v1/issues/{key}"),
        ),
        (
            vec!["pipeline", "status", "--run", run.as_str()],
            format!("/v1/runs/{run}"),
        ),
        (vec!["session", "list"], "/v1/sessions".to_string()),
    ] {
        assert_eq!(json(&d.cli(&cli_args).0), d.api("GET", &path), "{path}");
    }
    // `--server` prints what the direct CLI prints.
    let direct = d.cli(&["pipeline", "status", "--run", &run]).0;
    let remote = Command::new(bin())
        .args([
            "--server", &d.url, "pipeline", "status", "--run", &run, "--format", "json",
        ])
        .env("POPSICLE_HOME", &d.home)
        .env("POPSICLE_TOKEN", &d.token)
        .current_dir(&d.base)
        .output()
        .unwrap();
    assert!(
        remote.status.success(),
        "{}",
        String::from_utf8_lossy(&remote.stderr)
    );
    assert_eq!(
        json(&String::from_utf8_lossy(&remote.stdout)),
        json(&direct)
    );
    // A write over `--server` lands in the same state.
    let note = Command::new(bin())
        .args([
            "--server", &d.url, "run", "note", "--run", &run, "from", "remote", "--format", "json",
        ])
        .env("POPSICLE_HOME", &d.home)
        .env("POPSICLE_TOKEN", &d.token)
        .output()
        .unwrap();
    assert!(
        note.status.success(),
        "{}",
        String::from_utf8_lossy(&note.stderr)
    );
    let next = json(&d.cli(&["pipeline", "next", "--run", &run]).0);
    assert_eq!(next["notes"][0]["body"], "from remote");
}

#[test]
fn change_feed_reports_cli_writes() {
    let d = Daemon::start("ws");
    let ws_url = format!(
        "{}/v1/ws?token={}",
        d.url.replacen("http", "ws", 1),
        d.token
    );
    let (mut socket, _) = tungstenite::connect(ws_url).expect("websocket");
    let hello = socket.read().unwrap();
    assert!(hello.to_string().contains("hello"), "{hello}");
    d.cli(&[
        "issue",
        "create",
        "--type",
        "bug",
        "--title",
        "ws",
        "--product",
        "demo",
    ]);
    let changed = socket.read().unwrap();
    assert!(changed.to_string().contains("changed"), "{changed}");
    // What is kept in files beside the db is a change, too.
    d.cli(&["decision", "ask", "Which one?"]);
    let changed = socket.read().unwrap();
    assert!(changed.to_string().contains("changed"), "{changed}");
    // Without the token the upgrade is refused.
    let bare = format!("{}/v1/ws", d.url.replacen("http", "ws", 1));
    assert!(tungstenite::connect(bare).is_err());
}

#[test]
fn routes_match_openapi() {
    let declared = api_spec::declared_routes();
    let served: std::collections::BTreeSet<(String, String)> = cli_ux::serve::routes::ROUTES
        .iter()
        .map(|(m, p)| (m.to_string(), p.to_string()))
        .collect();
    assert_eq!(declared, served);
}

/// `--server` and the daemon agree on every routable command.
#[test]
fn request_for_inverts_resolve() {
    use cli_ux::serve::routes::{request_for, resolve, Endpoint};
    for line in [
        "issue list",
        "issue show PROJ-3",
        "issue start PROJ-3 --pipeline conformance --worktree --path /tmp/w",
        "issue close PROJ-3 --no-run dup",
        "issue link PROJ-3 --tasks T-1,T-2 --replace",
        "pipeline status --run 01ABC",
        "pipeline next --run 01ABC",
        "pipeline claim --run 01ABC --stage build",
        "pipeline release --run 01ABC --stage build",
        "pipeline stage complete build --run 01ABC --confirm",
        "run note --run 01ABC hello world",
        "doc list --run 01ABC",
        "doc show doc-7",
        "doc check doc-7",
        "session list",
        "session start --label a",
        "session end --session 01S",
        "product pin demo --sha abc",
        "context --product demo",
        "project list",
        "project remove old --purge",
    ] {
        let cmd = cli_ux::parse_args(line.split(' ').map(str::to_string)).unwrap();
        let (method, path, query, body) = request_for(&cmd).unwrap();
        let path = path.split('?').next().unwrap().to_string();
        let back = resolve(method, &path, &query, &body).unwrap();
        assert_eq!(back, Endpoint::Command(cmd), "{line}");
    }
}

/// ADR-038 Decision 3: the daemon serves the web UI at non-`/v1` paths
/// (client-side routes fall back to the index); static files need no token,
/// but still only for the local Host.
#[test]
fn web_ui_is_served_locally() {
    let d = Daemon::start("web");
    let http = reqwest::blocking::Client::new();
    for path in ["/", "/issues/PROJ-1"] {
        let resp = http.get(format!("{}{path}", d.url)).send().unwrap();
        assert_eq!(resp.status().as_u16(), 200, "{path}");
        assert!(resp.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html"));
        assert!(resp.text().unwrap().contains("<title>"), "{path}");
    }
    let foreign = http
        .get(format!("{}/", d.url))
        .header("Host", "evil.example")
        .send()
        .unwrap();
    assert_eq!(foreign.status().as_u16(), 403);
    let api = http
        .get(format!("{}/v1/views/issues", d.url))
        .send()
        .unwrap();
    assert_eq!(api.status().as_u16(), 401, "API still needs the token");
}

const REVIEW_PIPELINE: &str = "name: review\ndescription: approval then a gate\nstages:\n  - name: sign-off\n    description: needs a human\n    requires_approval: true\n  - name: ship\n    description: gated\n    depends_on: [sign-off]\n    gate:\n      - check: nonexistent\n";

fn api_as(
    d: &Daemon,
    method: &str,
    path: &str,
    session: Option<&str>,
    body: Value,
) -> (u16, Value) {
    let mut req = reqwest::blocking::Client::new()
        .request(method.parse().unwrap(), format!("{}{}", d.url, path))
        .bearer_auth(&d.token)
        .json(&body);
    if let Some(s) = session {
        req = req.header("Popsicle-Session", s);
    }
    let resp = req.send().unwrap();
    (resp.status().as_u16(), resp.json().unwrap_or(Value::Null))
}

fn inbox_kinds(d: &Daemon) -> Vec<(String, String)> {
    d.api("GET", "/v1/views/inbox")["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["kind"].as_str().unwrap().into(),
                i["stage"].as_str().unwrap().into(),
            )
        })
        .collect()
}

/// InboxListsActionableItems + WebApprovalGoesThroughStageComplete (ADR-041).
#[test]
fn inbox_lists_approvals_and_gate_failures_and_web_approval_respects_claims() {
    let d = Daemon::start("inbox");
    std::fs::write(
        d.root.join(".popsicle/pipelines/review.pipeline.yaml"),
        REVIEW_PIPELINE,
    )
    .unwrap();
    let key = json(
        &d.cli(&[
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "review me",
            "--product",
            "demo",
            "--pipeline",
            "review",
        ])
        .0,
    )["key"]
        .as_str()
        .unwrap()
        .to_string();
    let run = json(&d.cli(&["issue", "start", &key]).0)["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        inbox_kinds(&d),
        vec![("approval".into(), "sign-off".into())]
    );

    // Another session holds the stage: no approval item, and web approval is refused.
    let (_, s) = api_as(
        &d,
        "POST",
        "/v1/sessions",
        None,
        serde_json::json!({"label": "agent"}),
    );
    let sid = s["session_id"].as_str().unwrap().to_string();
    let claim = format!("/v1/runs/{run}/stages/sign-off/claim");
    assert_eq!(api_as(&d, "POST", &claim, Some(&sid), Value::Null).0, 200);
    assert!(inbox_kinds(&d).is_empty());
    let complete = format!("/v1/runs/{run}/stages/sign-off/complete");
    let (code, body) = api_as(
        &d,
        "POST",
        &complete,
        None,
        serde_json::json!({"confirm": true}),
    );
    assert_eq!(code, 409, "{body}");
    assert!(
        body["message"].as_str().unwrap().contains("claimed"),
        "{body}"
    );

    // Released → approvable; the web approval is `stage complete --confirm`.
    assert_eq!(api_as(&d, "DELETE", &claim, Some(&sid), Value::Null).0, 200);
    let (code, body) = api_as(
        &d,
        "POST",
        &complete,
        None,
        serde_json::json!({"confirm": true}),
    );
    assert_eq!(code, 200, "{body}");
    let status = json(&d.cli(&["pipeline", "status", "--run", &run]).0);
    assert!(status.to_string().contains("completed"), "{status}");

    // The gated stage fails its (unbound) check → gate_failed.
    let (code, _) = api_as(
        &d,
        "POST",
        &format!("/v1/runs/{run}/stages/ship/complete"),
        None,
        Value::Null,
    );
    assert_eq!(code, 422);
    assert_eq!(inbox_kinds(&d), vec![("gate_failed".into(), "ship".into())]);
}

/// WorkspaceSwitcherListsLocalWorkspaces (ADR-041 D4).
#[test]
fn workspaces_lists_every_state_dir_and_prunes_missing_roots() {
    let d = Daemon::start("wss");
    let id = std::fs::read_to_string(d.root.join(".popsicle/project.yaml"))
        .unwrap()
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("workspace_id:")
                .map(|v| v.trim().trim_matches('\'').trim_matches('"').to_string())
        })
        .unwrap();
    // A second state dir whose only checkout is gone.
    let ghost = d.home.join("workspaces/01GHOSTWORKSPACE0000000000");
    std::fs::create_dir_all(&ghost).unwrap();
    std::fs::write(
        ghost.join("roots.json"),
        r#"[{"path":"/nonexistent/ghost","name":"ghost","kind":"checkout"}]"#,
    )
    .unwrap();

    let list = d.api("GET", "/v1/views/workspaces")["workspaces"].clone();
    let list = list.as_array().unwrap();
    assert_eq!(
        list.len(),
        std::fs::read_dir(d.home.join("workspaces"))
            .unwrap()
            .count()
    );
    let mine = list
        .iter()
        .find(|w| w["workspace_id"] == id.as_str())
        .expect("own workspace");
    assert_eq!(mine["roots"][0]["exists"], true);
    let g = list
        .iter()
        .find(|w| w["workspace_id"] == "01GHOSTWORKSPACE0000000000")
        .unwrap();
    assert_eq!(g["roots"][0]["exists"], false);

    let (code, body) = api_as(
        &d,
        "POST",
        "/v1/workspaces/01GHOSTWORKSPACE0000000000/prune",
        None,
        Value::Null,
    );
    assert_eq!(code, 200, "{body}");
    assert_eq!(body["removed"][0], "/nonexistent/ghost");
    assert!(ghost.is_dir(), "prune must not delete state");
    let (code, _) = api_as(
        &d,
        "POST",
        "/v1/workspaces/..%2Fetc/prune",
        None,
        Value::Null,
    );
    assert!(code >= 400);
}

/// CollabI13 for the machine registry: the same command through `--server`
/// and directly gives the same machine, project and answer.
#[test]
fn machine_commands_agree_over_the_api() {
    let d = Daemon::start("machine");
    let server = |args: &[&str]| -> Value {
        let mut all = args.to_vec();
        all.extend(["--server", d.url.as_str()]);
        let (out, code) = d.cli(&all);
        assert_eq!(code, 0, "{args:?}: {out}");
        json(&out)["machine"].clone()
    };
    let direct = || json(&d.cli(&["machine", "show"]).0)["machine"].clone();
    let registered = server(&["machine", "register", "--name", "desk 1"]);
    assert_eq!(registered["id"], direct()["id"]);
    assert_eq!(direct()["can_accept"], false);
    server(&["machine", "link", "--machine", "desk 1"]);
    assert_eq!(direct()["can_accept"], true);
    server(&["machine", "pause", "--reason", "demo"]);
    let paused = direct();
    assert_eq!(paused["refusals"][0]["code"], "paused");
    assert_eq!(server(&["machine", "show"])["refusals"], paused["refusals"]);
    server(&["machine", "resume"]);
    server(&["machine", "rename", "lab"]);
    assert_eq!(direct()["name"], "lab");
    let list = d.api("GET", "/v1/machines");
    assert_eq!(list["machines"].as_array().unwrap().len(), 1);
    server(&[
        "machine",
        "configure",
        "--slots",
        "3",
        "--role",
        "build,dev",
    ]);
    server(&[
        "machine",
        "executor",
        "add",
        "gh",
        "--kind",
        "github-actions",
    ]);
    server(&["machine", "pool", "add", "ci"]);
    let m = direct();
    assert_eq!(m["capacity"]["slots"], 3);
    assert_eq!(m["capacity"]["roles"], serde_json::json!(["build", "dev"]));
    assert_eq!(m["executors"].as_array().unwrap().len(), 2);
    assert_eq!(m["pools"], serde_json::json!(["ci"]));
    server(&["machine", "pool", "remove", "ci"]);
    server(&["machine", "executor", "remove", "gh"]);
    assert_eq!(direct()["executors"].as_array().unwrap().len(), 1);
    server(&["machine", "unlink"]);
    assert_eq!(direct()["refusals"][0]["code"], "not_linked");
}
