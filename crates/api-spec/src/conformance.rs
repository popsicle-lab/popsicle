//! Black-box conformance cases. Each case talks HTTP only.

use reqwest::blocking::{Client, RequestBuilder};
use serde_json::{json, Value};

/// Where to run: `base` like `http://127.0.0.1:4100`, the bearer `token`, and
/// the `Popsicle-Project` to act on (`None` = the server's default project).
#[derive(Debug, Clone)]
pub struct Target {
    pub base: String,
    pub token: String,
    pub project: Option<String>,
}

impl Target {
    /// `POPSICLE_API_URL`, `POPSICLE_API_TOKEN`, optional `POPSICLE_API_PROJECT`.
    pub fn from_env() -> Option<Self> {
        Some(Self {
            base: std::env::var("POPSICLE_API_URL").ok()?,
            token: std::env::var("POPSICLE_API_TOKEN").ok()?,
            project: std::env::var("POPSICLE_API_PROJECT").ok(),
        })
    }
}

#[derive(Debug)]
pub struct CaseResult {
    pub name: &'static str,
    pub outcome: Result<(), String>,
}

struct Api<'a> {
    t: &'a Target,
    http: Client,
}

struct Reply {
    code: u16,
    body: Value,
}

impl Api<'_> {
    fn build(&self, method: &str, path: &str, session: Option<&str>) -> RequestBuilder {
        let mut r = self
            .http
            .request(method.parse().unwrap(), format!("{}{}", self.t.base, path))
            .bearer_auth(&self.t.token);
        if let Some(p) = &self.t.project {
            r = r.header("Popsicle-Project", p);
        }
        if let Some(s) = session {
            r = r.header("Popsicle-Session", s);
        }
        r
    }

    fn send(&self, r: RequestBuilder) -> Result<Reply, String> {
        let resp = r.send().map_err(|e| e.to_string())?;
        let code = resp.status().as_u16();
        let body = resp.json().unwrap_or(Value::Null);
        Ok(Reply { code, body })
    }

    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        session: Option<&str>,
    ) -> Result<Reply, String> {
        let mut r = self.build(method, path, session);
        if let Some(b) = body {
            r = r.json(&b);
        }
        self.send(r)
    }

    fn ok(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        session: Option<&str>,
    ) -> Result<Value, String> {
        let r = self.call(method, path, body, session)?;
        if r.code != 200 || r.body["status"] == "error" {
            return Err(format!("{method} {path} → {} {}", r.code, r.body));
        }
        Ok(r.body)
    }
}

fn check(cond: bool, what: impl Into<String>) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(what.into())
    }
}

fn is_error_shape(v: &Value) -> bool {
    v["status"] == "error"
        && v["category"].is_string()
        && v["message"].is_string()
        && v["next"].is_string()
}

fn field(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

fn issue_count(api: &Api) -> Result<usize, String> {
    Ok(field(&api.ok("GET", "/v1/issues", None, None)?, "count")
        .parse()
        .unwrap_or(0))
}

fn new_issue(api: &Api, title: &str) -> Result<(String, String), String> {
    let created = api.ok(
        "POST",
        "/v1/issues",
        Some(json!({"type": "technical", "title": title, "product": "demo", "pipeline": "conformance"})),
        None,
    )?;
    let key = field(&created, "key");
    let started = api.ok(
        "POST",
        &format!("/v1/issues/{key}/start"),
        Some(json!({})),
        None,
    )?;
    Ok((key, field(&started, "run_id")))
}

fn capabilities(api: &Api) -> Result<(), String> {
    let v = api.ok("GET", "/v1/capabilities", None, None)?;
    check(v["api_version"] == "v1", format!("api_version: {v}"))?;
    check(
        v["edition"].is_string() && v["features"].is_array(),
        format!("capabilities shape: {v}"),
    )
}

/// CollabI6: no token / wrong token → 401, foreign Host or Origin → 403, no state change.
fn rejects_bad_auth(api: &Api) -> Result<(), String> {
    let before = issue_count(api)?;
    let create = json!({"type": "bug", "title": "must not exist", "product": "demo"});
    let url = format!("{}/v1/issues", api.t.base);
    let attempts: Vec<(u16, RequestBuilder)> = vec![
        (401, api.http.post(&url).json(&create)),
        (
            401,
            api.http.post(&url).bearer_auth("wrong-token").json(&create),
        ),
        (
            403,
            api.build("POST", "/v1/issues", None)
                .header("Origin", "http://evil.example")
                .json(&create),
        ),
        (
            403,
            api.build("POST", "/v1/issues", None)
                .header("Host", "evil.example")
                .json(&create),
        ),
    ];
    for (want, req) in attempts {
        let r = api.send(req)?;
        check(
            r.code == want,
            format!("want {want}, got {} {}", r.code, r.body),
        )?;
        check(is_error_shape(&r.body), format!("error shape: {}", r.body))?;
    }
    check(
        issue_count(api)? == before,
        "a rejected request changed state",
    )
}

fn issue_lifecycle(api: &Api) -> Result<(), String> {
    let (key, run) = new_issue(api, "conformance lifecycle")?;
    let shown = api.ok("GET", &format!("/v1/issues/{key}"), None, None)?;
    check(field(&shown, "key") == key, format!("issue show: {shown}"))?;
    let next = api.ok("GET", &format!("/v1/runs/{run}/next"), None, None)?;
    check(field(&next, "stage") == "work", format!("next: {next}"))?;
    let again = api.call(
        "POST",
        &format!("/v1/issues/{key}/start"),
        Some(json!({})),
        None,
    )?;
    check(
        again.code == 409 && is_error_shape(&again.body),
        format!("second start: {} {}", again.code, again.body),
    )?;
    api.ok(
        "POST",
        &format!("/v1/runs/{run}/notes"),
        Some(json!({"text": "halfway"})),
        None,
    )?;
    let notes = api.ok("GET", &format!("/v1/runs/{run}/notes"), None, None)?;
    check(
        notes["notes"][0]["body"] == "halfway",
        format!("notes: {notes}"),
    )?;
    api.ok(
        "POST",
        &format!("/v1/runs/{run}/stages/work/complete"),
        Some(json!({})),
        None,
    )?;
    let status = api.ok("GET", &format!("/v1/runs/{run}"), None, None)?;
    check(
        field(&status, "run_status") == "completed",
        format!("status: {status}"),
    )?;
    let closed = api.ok(
        "POST",
        &format!("/v1/issues/{key}/close"),
        Some(json!({})),
        None,
    )?;
    check(
        field(&closed, "issue_status") == "done",
        format!("close: {closed}"),
    )
}

/// CollabI2 / CollabI4 over HTTP: claims are per `Popsicle-Session`.
fn claims_are_respected(api: &Api) -> Result<(), String> {
    let (_, run) = new_issue(api, "conformance claims")?;
    let a = field(
        &api.ok(
            "POST",
            "/v1/sessions",
            Some(json!({"label": "conf-a"})),
            None,
        )?,
        "session_id",
    );
    let b = field(
        &api.ok(
            "POST",
            "/v1/sessions",
            Some(json!({"label": "conf-b"})),
            None,
        )?,
        "session_id",
    );
    let claim = format!("/v1/runs/{run}/stages/work/claim");
    let complete = format!("/v1/runs/{run}/stages/work/complete");
    let held = api.ok("POST", &claim, None, Some(&a))?;
    check(field(&held, "claimed_by") == a, format!("claim: {held}"))?;
    let other = api.call("POST", &claim, None, Some(&b))?;
    check(
        other.code == 409 && field(&other.body, "message").contains("conf-a"),
        format!("second claim: {} {}", other.code, other.body),
    )?;
    let blocked = api.call("POST", &complete, Some(json!({})), Some(&b))?;
    check(
        blocked.code == 409,
        format!(
            "complete by other session: {} {}",
            blocked.code, blocked.body
        ),
    )?;
    api.ok("POST", &format!("/v1/sessions/{a}/heartbeat"), None, None)?;
    api.ok("POST", &complete, Some(json!({})), Some(&a))?;
    let sessions = api.ok("GET", "/v1/sessions", None, None)?;
    check(
        field(&sessions, "count").parse::<usize>().unwrap_or(0) >= 2,
        format!("sessions: {sessions}"),
    )?;
    api.ok("DELETE", &format!("/v1/sessions/{a}"), None, None)?;
    api.ok("DELETE", &format!("/v1/sessions/{b}"), None, None)
        .map(|_| ())
}

fn documents(api: &Api) -> Result<(), String> {
    let (_, run) = new_issue(api, "conformance docs")?;
    let doc = api.ok(
        "POST",
        "/v1/docs",
        Some(json!({"skill": "shadow-implementer", "title": "conf doc", "run": run})),
        None,
    )?;
    let id = field(&doc, "id");
    let listed = api.ok("GET", &format!("/v1/runs/{run}/docs"), None, None)?;
    check(
        field(&listed["docs"][0], "id") == id,
        format!("doc list: {listed}"),
    )?;
    let content = api.ok("GET", &format!("/v1/docs/{id}/content"), None, None)?;
    check(!field(&content, "body").is_empty(), "doc content is empty")?;
    let checked = api.ok("POST", &format!("/v1/docs/{id}/check"), None, None)?;
    check(
        field(&checked, "passed") == "false",
        format!("an unfilled template must fail doc check: {checked}"),
    )
}

fn errors_have_cli_shape(api: &Api) -> Result<(), String> {
    for (method, path, body, want) in [
        ("GET", "/v1/no-such-route", None, 404),
        ("GET", "/v1/issues/PROJ-999999", None, 404),
        ("POST", "/v1/issues", Some(json!({"title": "no type"})), 400),
    ] {
        let r = api.call(method, path, body, None)?;
        check(
            r.code == want && is_error_shape(&r.body),
            format!("{method} {path}: want {want}, got {} {}", r.code, r.body),
        )?;
    }
    Ok(())
}

fn reads(api: &Api) -> Result<(), String> {
    let ctx = api.ok("GET", "/v1/context?product=demo", None, None)?;
    check(
        ctx["report"]["active"].is_array(),
        format!("context: {ctx}"),
    )?;
    let products = api.ok("GET", "/v1/products", None, None)?;
    check(
        products["products"]
            .as_array()
            .is_some_and(|p| p.iter().any(|x| x == "demo")),
        format!("products: {products}"),
    )?;
    api.ok("GET", "/v1/project/config", None, None)?;
    api.ok("GET", "/v1/views/inbox", None, None)?;
    api.ok("GET", "/v1/views/workspaces", None, None)?;
    api.ok("GET", "/v1/issue-form", None, None)?;
    api.ok("GET", "/v1/activity?limit=5", None, None)
        .map(|_| ())
}

type Case = fn(&Api) -> Result<(), String>;

/// Run every case against `target`.
pub fn run(target: &Target) -> Vec<CaseResult> {
    let api = Api {
        t: target,
        http: Client::builder()
            .timeout(None)
            .build()
            .expect("http client"),
    };
    let cases: [(&'static str, Case); 7] = [
        ("capabilities", capabilities),
        ("rejects_bad_auth", rejects_bad_auth),
        ("issue_lifecycle", issue_lifecycle),
        ("claims_are_respected", claims_are_respected),
        ("documents", documents),
        ("errors_have_cli_shape", errors_have_cli_shape),
        ("reads", reads),
    ];
    cases
        .into_iter()
        .map(|(name, case)| CaseResult {
            name,
            outcome: case(&api),
        })
        .collect()
}
