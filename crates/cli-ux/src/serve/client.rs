//! `--server <url>` client mode (ADR-040 Decision 9): send the parsed command
//! to an HTTP API and get back the same JSON the CLI prints.

use serde_json::Value;

use super::{daemon, routes};
use crate::{CliError, Command};

fn token_for(server: &str) -> Option<String> {
    std::env::var("POPSICLE_TOKEN")
        .ok()
        .filter(|t| !t.is_empty())
        .or_else(|| {
            daemon::read()
                .filter(|d| d.url.trim_end_matches('/') == server.trim_end_matches('/'))
                .map(|d| d.token)
        })
}

/// `Ok(response json)` or `Err(error json)`, both in CLI `--format json` shape.
pub fn send(server: &str, project: Option<&str>, command: &Command) -> Result<Value, Value> {
    let fail = |e: CliError| crate::exec::error_json(&e);
    let (method, path, query, body) = routes::request_for(command).map_err(fail)?;
    let token = token_for(server).ok_or_else(|| {
        fail(CliError::actionable(
            "invalid-args",
            "--server",
            "export POPSICLE_TOKEN=<token from the daemon's daemon.json>",
            format!("no token for {server}"),
        ))
    })?;
    let mut url = format!("{}{}", server.trim_end_matches('/'), path);
    if !query.is_empty() {
        let q: Vec<String> = query
            .iter()
            .map(|(k, v)| format!("{}={}", routes::urlencode(k), routes::urlencode(v)))
            .collect();
        url = format!("{url}?{}", q.join("&"));
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(None)
        .build()
        .map_err(|e| fail(io(e)))?;
    let mut req = client
        .request(method.parse().expect("route method"), &url)
        .bearer_auth(token);
    if let Some(p) = project {
        req = req.header("Popsicle-Project", p);
    }
    if let Some(s) = crate::workspace::current_session_id() {
        req = req.header("Popsicle-Session", s);
    }
    if !body.is_null() {
        req = req.json(&body);
    }
    let resp = req.send().map_err(|e| fail(io(e)))?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().map_err(|e| fail(io(e)))?;
    if ok && v.get("status").and_then(|s| s.as_str()) != Some("error") {
        Ok(v)
    } else {
        Err(v)
    }
}

fn io(e: impl std::fmt::Display) -> CliError {
    CliError::actionable(
        "io",
        "--server",
        "check the server URL and that `popsicle serve` is running",
        e.to_string(),
    )
}
