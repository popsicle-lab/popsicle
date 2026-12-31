//! `popsicle serve`: the local HTTP API v1 daemon (ADR-040, RFC-0002).
//!
//! Listens on `127.0.0.1` only (CollabI12). Every request must carry the
//! per-start bearer token and a local `Host` / `Origin`, checked before routing
//! (CollabI6). Requests become CLI commands run through `exec::execute`, so the
//! API returns exactly what the CLI prints (CollabI13).

pub mod client;
pub mod daemon;
mod reads;
pub mod routes;
mod views;
mod web;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

use crate::{CliError, WorkspaceDomain};

struct AppState {
    token: String,
    port: u16,
    project: Option<String>,
}

/// HTTP status of a CLI error (ADR-040 Decision 6).
pub fn status_for(err: &CliError) -> u16 {
    match err.category {
        "invalid-args" | "missing" | "parse" | "unknown-command" | "deferred" | "removed" => 400,
        "not-found" => 404,
        "lock" | "pipeline" | "pending" | "topic" | "directory" | "external" | "decision"
        | "events" => 409,
        "gate" => 422,
        _ => 500,
    }
}

fn reply(code: u16, v: Value) -> Response {
    (
        StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(v),
    )
        .into_response()
}

fn denied(code: u16, message: &str, next: &str) -> Response {
    reply(
        code,
        json!({"status": "error", "category": "auth", "object": "request", "message": message, "next": next}),
    )
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// CollabI6: local `Host`, local `Origin` when present, and the token;
/// `Some(response)` rejects the request.
fn authorize(st: &AppState, headers: &HeaderMap, query_token: Option<&str>) -> Option<Response> {
    let allowed_hosts = [
        format!("127.0.0.1:{}", st.port),
        format!("localhost:{}", st.port),
    ];
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    if !allowed_hosts.iter().any(|h| h == host) {
        return Some(denied(
            403,
            "Host is not this local daemon",
            "connect to http://127.0.0.1:<port>",
        ));
    }
    if let Some(origin) = headers.get("origin").and_then(|o| o.to_str().ok()) {
        if !allowed_hosts
            .iter()
            .any(|h| origin == format!("http://{h}"))
        {
            return Some(denied(
                403,
                "Origin is not this local daemon",
                "open the UI from http://127.0.0.1:<port>",
            ));
        }
    }
    let presented = headers
        .get("authorization")
        .and_then(|a| a.to_str().ok())
        .and_then(|a| a.strip_prefix("Bearer "))
        .or(query_token);
    match presented {
        Some(t) if constant_eq(t, &st.token) => None,
        _ => Some(denied(
            401,
            "missing or wrong token",
            "send Authorization: Bearer <token from $POPSICLE_HOME/daemon.json>",
        )),
    }
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .filter(|v| !v.is_empty())
}

async fn handle(
    State(st): State<Arc<AppState>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // The web UI itself: static files, gated by the local Host only.
    if method == Method::GET && !uri.path().starts_with("/v1/") {
        let host = headers
            .get("host")
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default();
        if host != format!("127.0.0.1:{}", st.port) && host != format!("localhost:{}", st.port) {
            return denied(
                403,
                "Host is not this local daemon",
                "connect to http://127.0.0.1:<port>",
            );
        }
        return web::serve(uri.path());
    }
    if let Some(r) = authorize(&st, &headers, None) {
        return r;
    }
    let query: BTreeMap<String, String> = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (routes::urldecode(k), routes::urldecode(v))
        })
        .collect();
    let body: Value = if body.is_empty() {
        Value::Null
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => {
                let err = routes::bad_request("body", format!("body is not JSON: {e}"));
                return reply(400, crate::exec::error_json(&err));
            }
        }
    };
    let endpoint = match routes::resolve(method.as_str(), uri.path(), &query, &body) {
        Ok(e) => e,
        Err(e) => return reply(status_for(&e), crate::exec::error_json(&e)),
    };
    let project = header(&headers, "popsicle-project").or_else(|| st.project.clone());
    let session = header(&headers, "popsicle-session");
    let result = tokio::task::spawn_blocking(move || {
        crate::workspace::with_session(session, || match endpoint {
            routes::Endpoint::Command(c) => {
                crate::exec::execute(c, project.as_deref()).map(|r| crate::exec::response_json(&r))
            }
            routes::Endpoint::Read(r) => reads::handle(r, project.as_deref()),
        })
    })
    .await;
    match result {
        Ok(Ok(v)) => reply(200, v),
        Ok(Err(e)) => reply(status_for(&e), crate::exec::error_json(&e)),
        Err(e) => reply(
            500,
            json!({"status": "error", "category": "io", "object": "request", "message": e.to_string(), "next": "retry"}),
        ),
    }
}

/// State kept in files next to the db: how many there are and when one was
/// last written.
fn files_version(state: &std::path::Path) -> (usize, Option<std::time::SystemTime>) {
    let dirs = [
        "runs",
        "artifacts/_topics",
        "artifacts/_deps",
        "artifacts/_decisions",
        "artifacts/_packs",
    ];
    let times: Vec<_> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(state.join(d)).ok())
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .collect();
    (times.len(), times.into_iter().max())
}

/// `/v1/ws`: push `{"type":"changed"}` whenever the state changes: the db
/// (`PRAGMA data_version`, including CLI writes; ADR-040 Decision 7) or the
/// files beside it.
async fn ws(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Query(q): Query<BTreeMap<String, String>>,
    upgrade: WebSocketUpgrade,
) -> Response {
    if let Some(r) = authorize(&st, &headers, q.get("token").map(String::as_str)) {
        return r;
    }
    let project = q.get("project").cloned().or_else(|| st.project.clone());
    upgrade.on_upgrade(move |socket| changes(socket, project))
}

async fn changes(mut socket: WebSocket, project: Option<String>) {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<()>(1);
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        let Ok(domain) = WorkspaceDomain::open_with(project.as_deref()) else {
            return;
        };
        let state = domain.store().workspace.state.clone();
        let look = || (domain.store().data_version(), files_version(&state));
        let mut last = look();
        // `hello` goes out only after the baseline is read, so a write right
        // after `hello` is always reported.
        let _ = ready_tx.send(());
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            let now = look();
            if now != last {
                last = now;
                if tx.blocking_send(()).is_err() {
                    return;
                }
            } else if tx.is_closed() {
                return;
            }
        }
    });
    if ready_rx.await.is_err() {
        return;
    }
    let _ = socket
        .send(Message::Text(json!({"type": "hello"}).to_string()))
        .await;
    loop {
        tokio::select! {
            changed = rx.recv() => {
                if changed.is_none()
                    || socket.send(Message::Text(json!({"type": "changed"}).to_string())).await.is_err()
                {
                    return;
                }
            }
            msg = socket.recv() => {
                if matches!(msg, None | Some(Err(_)) | Some(Ok(Message::Close(_)))) {
                    return;
                }
            }
        }
    }
}

/// Ctrl-C or SIGTERM (so `daemon.json` is removed on a plain `kill`).
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

fn new_token() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `popsicle ui`: reuse the running daemon or start one in the background,
/// then open the web UI with the token in the URL fragment (ADR-040 Decision 4).
pub fn open_ui(project: Option<&str>) -> Result<crate::CommandResponse, CliError> {
    let info = match daemon::read().filter(daemon::alive) {
        Some(info) => info,
        None => {
            let exe = std::env::current_exe().map_err(io_err)?;
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("serve")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            if let Some(p) = project {
                cmd.args(["--project", p]);
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }
            cmd.spawn().map_err(io_err)?;
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
            loop {
                if let Some(info) = daemon::read().filter(daemon::alive) {
                    break info;
                }
                if std::time::Instant::now() > deadline {
                    return Err(CliError::actionable(
                        "io",
                        "ui",
                        "run `popsicle serve` in a terminal to see why it does not start",
                        "the daemon did not start within 15s",
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    };
    let root = WorkspaceDomain::open_with(project)
        .ok()
        .map(|d| d.workspace_root().display().to_string());
    let mut launch = format!("{}/#token={}", info.url, info.token);
    if let Some(r) = &root {
        launch.push_str(&format!("&project={}", routes::urlencode(r)));
    }
    let opened = open::that(&launch).is_ok();
    let mut fields = std::collections::BTreeMap::from([
        ("url".to_string(), info.url.clone()),
        ("pid".to_string(), info.pid.to_string()),
        ("browser_opened".to_string(), opened.to_string()),
    ]);
    if let Some(r) = root {
        fields.insert("project".into(), r);
    }
    Ok(crate::CommandResponse {
        status: "ok",
        next_step: Some(if opened {
            format!("the UI is open; stop the daemon with `kill {}`", info.pid)
        } else {
            format!("open {launch} in a browser")
        }),
        fields,
    })
}

fn io_err(e: impl std::fmt::Display) -> CliError {
    CliError::actionable(
        "io",
        "serve",
        "check the port and POPSICLE_HOME",
        e.to_string(),
    )
}

/// Run the daemon until interrupted. Prints one JSON line (`url`, `pid`)
/// once listening; the token is only in `daemon.json`.
pub fn run(port: u16, project: Option<String>, open_browser: bool) -> Result<(), CliError> {
    if let Some(info) = daemon::read().filter(daemon::alive) {
        return Err(CliError::actionable(
            "pipeline",
            "serve",
            format!(
                "use the running daemon at {} (token in daemon.json)",
                info.url
            ),
            format!(
                "a daemon is already running at {} (pid {})",
                info.url, info.pid
            ),
        ));
    }
    // CollabI12: loopback only, by construction.
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).map_err(io_err)?;
    let port = listener.local_addr().map_err(io_err)?.port();
    let url = format!("http://127.0.0.1:{port}");
    // Requests of one page ask a team host once.
    storage::remote::share_answers();
    let token = new_token();
    let pid = std::process::id();
    daemon::write(&daemon::DaemonInfo {
        url: url.clone(),
        token: token.clone(),
        pid,
        started_at: storage::time::now_rfc3339(),
        project: project.clone(),
    })
    .map_err(io_err)?;
    println!(
        "{}",
        json!({"status": "ok", "url": url, "pid": pid, "next": format!("open {url} (token in daemon.json)")})
    );
    if open_browser {
        let _ = open::that(format!("{url}/#token={token}"));
    }
    listener.set_nonblocking(true).map_err(io_err)?;
    let state = Arc::new(AppState {
        token,
        port,
        project,
    });
    let app = Router::new()
        .route("/v1/ws", get(ws))
        .fallback(handle)
        .with_state(state);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(io_err)?;
    let served = runtime.block_on(async move {
        let listener = tokio::net::TcpListener::from_std(listener)?;
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await
    });
    daemon::remove_if_ours(pid);
    served.map_err(io_err)
}
