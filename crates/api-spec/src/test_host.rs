//! A minimal HTTP wrapper around [`storage::remote::Host`] for tests: one
//! static token, a temporary data directory, no audit log, no backups. Not a
//! server to deploy — the team server lives in `popsicle-team`.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use storage::remote::{ErrorBody, Host, HostError, IfMatch};
use storage::StoreOp;

pub struct TestHost {
    pub url: String,
    pub token: String,
    pub data_dir: PathBuf,
    _rt: tokio::runtime::Runtime,
}

#[derive(Clone)]
struct App {
    host: Arc<Host>,
    token: String,
}

fn err(e: HostError) -> Response {
    let body = e.body();
    (
        StatusCode::from_u16(body.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(body),
    )
        .into_response()
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, HostError> + Send + 'static,
) -> Result<T, Box<Response>> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Box::new(err(HostError::BadRequest(e.to_string()))))?
        .map_err(|e| Box::new(err(e)))
}

async fn auth(State(app): State<App>, req: Request, next: Next) -> Response {
    let ok = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        == Some(app.token.as_str());
    if !ok {
        let body = ErrorBody {
            kind: "auth".into(),
            message: "missing or wrong token".into(),
        };
        return (StatusCode::UNAUTHORIZED, Json(body)).into_response();
    }
    next.run(req).await
}

fn json_or(r: Result<Value, Box<Response>>) -> Response {
    match r {
        Ok(v) => Json(v).into_response(),
        Err(e) => *e,
    }
}

fn to_json<T: serde::Serialize>(v: T) -> Result<Value, HostError> {
    serde_json::to_value(v).map_err(|e| HostError::BadRequest(e.to_string()))
}

pub fn router(host: Arc<Host>, token: &str) -> Router {
    let app = App {
        host,
        token: token.to_string(),
    };
    Router::new()
        .route(
            "/v1/store/:ws",
            post(|State(a): State<App>, Path(ws): Path<String>| async move {
                json_or(blocking(move || a.host.create(&ws).and_then(to_json)).await)
            }),
        )
        .route(
            "/v1/store/:ws/info",
            get(|State(a): State<App>, Path(ws): Path<String>| async move {
                json_or(blocking(move || a.host.info(&ws).and_then(to_json)).await)
            }),
        )
        .route(
            "/v1/store/:ws/read",
            post(
                |State(a): State<App>, Path(ws): Path<String>, Json(op): Json<StoreOp>| async move {
                    json_or(blocking(move || a.host.read(&ws, op)).await)
                },
            ),
        )
        .route(
            "/v1/store/:ws/tx",
            post(|State(a): State<App>, Path(ws): Path<String>| async move {
                json_or(blocking(move || a.host.begin(&ws).map(|tx| json!({ "tx": tx }))).await)
            }),
        )
        .route(
            "/v1/store/:ws/tx/:tx",
            post(
                |State(a): State<App>,
                 Path((ws, tx)): Path<(String, String)>,
                 Json(op): Json<StoreOp>| async move {
                    json_or(blocking(move || a.host.tx_op(&ws, &tx, op)).await)
                },
            ),
        )
        .route(
            "/v1/store/:ws/tx/:tx/commit",
            post(
                |State(a): State<App>, Path((ws, tx)): Path<(String, String)>| async move {
                    json_or(blocking(move || a.host.commit(&ws, &tx).map(|_| json!({}))).await)
                },
            ),
        )
        .route(
            "/v1/store/:ws/tx/:tx/rollback",
            post(
                |State(a): State<App>, Path((ws, tx)): Path<(String, String)>| async move {
                    json_or(blocking(move || a.host.rollback(&ws, &tx).map(|_| json!({}))).await)
                },
            ),
        )
        .route(
            "/v1/store/:ws/files",
            get(
                |State(a): State<App>,
                 Path(ws): Path<String>,
                 Query(q): Query<std::collections::HashMap<String, String>>| async move {
                    let since = q.get("since").and_then(|v| v.parse().ok()).unwrap_or(0);
                    json_or(blocking(move || a.host.list_files(&ws, since).and_then(to_json)).await)
                },
            ),
        )
        .route(
            "/v1/store/:ws/files/*path",
            get(
                |State(a): State<App>, Path((ws, path)): Path<(String, String)>| async move {
                    match blocking(move || a.host.get_file(&ws, &path)).await {
                        Ok((bytes, meta)) => ([("etag", meta.sha256)], bytes).into_response(),
                        Err(e) => *e,
                    }
                },
            )
            .put(
                |State(a): State<App>,
                 Path((ws, path)): Path<(String, String)>,
                 headers: HeaderMap,
                 body: Bytes| async move {
                    let if_match =
                        IfMatch::parse(headers.get("if-match").and_then(|v| v.to_str().ok()));
                    let by = headers
                        .get("popsicle-host")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("unknown")
                        .to_string();
                    json_or(
                        blocking(move || {
                            a.host
                                .put_file(&ws, &path, &body, if_match, &by)
                                .and_then(to_json)
                        })
                        .await,
                    )
                },
            ),
        )
        .layer(middleware::from_fn_with_state(app.clone(), auth))
        .with_state(app)
}

impl TestHost {
    /// Serve a fresh host on 127.0.0.1 (random port).
    pub fn start(token: &str) -> Self {
        let data_dir = std::env::temp_dir().join(format!(
            "popsicle-test-host-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let host = Arc::new(Host::new(&data_dir, "popsicle test-host"));
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("runtime");
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .expect("bind");
        let url = format!("http://{}", listener.local_addr().expect("addr"));
        let app = router(host, token);
        rt.spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Self {
            url,
            token: token.to_string(),
            data_dir,
            _rt: rt,
        }
    }
}
