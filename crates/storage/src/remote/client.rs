//! HTTP client of the store API (ADR-042). Every failure to reach the host is
//! a `team-unreachable` error; there is no offline queue (CollabI16).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::held::{self, HeldAnswers};
use super::{ErrorBody, FileMeta, Info};
use crate::ops::{OpTransport, Remote, RunSnapshot, WriteTransport};
use crate::{StateWrite, StoreOp, WorkspaceError};

/// How long one look at the host's data version is good for.
const VERSION_GOOD_FOR: Duration = Duration::from_secs(1);

/// What is known about a host's workspace. A client has its own; those of a
/// daemon share one, so that requests of one page ask the host once.
#[derive(Default)]
struct Known {
    /// When it was asked, how long that took, and the answer.
    info: Mutex<Option<(Instant, Duration, Info)>>,
    /// Answers given at a data version. Each has a lock of its own, held
    /// while it is asked for: others who want it wait instead of asking.
    answers: Mutex<(u64, HashMap<String, Slot>)>,
}

type Slot = Arc<Mutex<Option<Value>>>;

static SHARED: AtomicBool = AtomicBool::new(false);

/// From now on clients of the same workspace in this process share what they
/// know (`popsicle serve`).
pub fn share_answers() {
    SHARED.store(true, Ordering::Relaxed);
}

fn known(base: &str, workspace_id: &str, token: &str) -> Arc<Known> {
    static ALL: Mutex<Option<HashMap<[String; 3], Arc<Known>>>> = Mutex::new(None);
    if !SHARED.load(Ordering::Relaxed) {
        return Arc::default();
    }
    let key = [base, workspace_id, token].map(str::to_string);
    let mut all = locked(&ALL);
    all.get_or_insert_default().entry(key).or_default().clone()
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A connection to one workspace on a host.
pub struct RemoteStore {
    base: String,
    workspace_id: String,
    token: String,
    host_label: String,
    session: Option<String>,
    http: Client,
    requests: std::sync::atomic::AtomicU64,
    known: Arc<Known>,
    /// Answers kept on disk for the next process.
    held: Option<HeldAnswers>,
    /// Run and document rows for reads outside a transaction, fetched once
    /// with `run_snapshot` and dropped on every write.
    snapshot: Mutex<Option<RunSnapshot>>,
}

impl Drop for RemoteStore {
    /// `POPSICLE_TEAM_TRACE=1`: report how many round trips this process made.
    fn drop(&mut self) {
        if std::env::var_os("POPSICLE_TEAM_TRACE").is_some() {
            eprintln!(
                "popsicle team: {} requests to {}",
                self.requests.load(std::sync::atomic::Ordering::Relaxed),
                self.base
            );
        }
    }
}

/// An open remote transaction.
pub struct TxChannel<'a> {
    store: &'a RemoteStore,
    tx: String,
}

/// Reads outside a transaction.
pub struct ReadChannel<'a>(&'a RemoteStore);

impl OpTransport for ReadChannel<'_> {
    fn call(&self, op: StoreOp) -> Result<Value, WorkspaceError> {
        if let Some(v) = self.0.answer_from_snapshot(&op)? {
            return Ok(v);
        }
        self.0.answer(&op)
    }
}

impl OpTransport for TxChannel<'_> {
    fn call(&self, op: StoreOp) -> Result<Value, WorkspaceError> {
        self.store.post_json(&format!("/tx/{}", self.tx), Some(&op))
    }
}

impl WriteTransport for TxChannel<'_> {}

impl RemoteStore {
    /// `base` is the host URL (`http://127.0.0.1:4200`).
    pub fn new(base: &str, workspace_id: &str, token: &str) -> Self {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("http client");
        let base = base.trim_end_matches('/');
        Self {
            known: known(base, workspace_id, token),
            held: None,
            base: base.to_string(),
            workspace_id: workspace_id.to_string(),
            token: token.to_string(),
            host_label: String::new(),
            session: None,
            http,
            requests: std::sync::atomic::AtomicU64::new(0),
            snapshot: Mutex::new(None),
        }
    }

    /// Identify the machine and session in requests (`Popsicle-Host`,
    /// `Popsicle-Session`) for the host's audit log.
    pub fn with_identity(mut self, host_label: &str, session: Option<&str>) -> Self {
        self.host_label = host_label.to_string();
        self.session = session.map(str::to_string);
        self
    }

    /// Keep answers in `dir` for later processes.
    pub fn with_held_answers(mut self, dir: &Path) -> Self {
        self.held = Some(HeldAnswers::at(dir.to_path_buf()));
        self
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn workspace_id(&self) -> &str {
        &self.workspace_id
    }

    fn url(&self, tail: &str) -> String {
        format!("{}/v1/store/{}{tail}", self.base, self.workspace_id)
    }

    fn send(&self, req: RequestBuilder) -> Result<Response, WorkspaceError> {
        self.requests
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut req = req.bearer_auth(&self.token);
        if !self.host_label.is_empty() {
            req = req.header("Popsicle-Host", &self.host_label);
        }
        if let Some(s) = &self.session {
            req = req.header("Popsicle-Session", s);
        }
        let resp = req.send().map_err(|e| {
            WorkspaceError::InvalidState(format!(
                "team-unreachable:{}:{}",
                self.base,
                e.without_url()
            ))
        })?;
        if resp.status().is_success() {
            return Ok(resp);
        }
        let status = resp.status().as_u16();
        let body: ErrorBody = resp.json().unwrap_or(ErrorBody {
            kind: if status == 401 { "auth" } else { "io" }.into(),
            message: format!("HTTP {status}"),
        });
        Err(body.into_workspace())
    }

    fn decode<T: DeserializeOwned>(resp: Response) -> Result<T, WorkspaceError> {
        resp.json()
            .map_err(|e| WorkspaceError::Io(format!("bad store reply: {e}")))
    }

    fn post_json<T: DeserializeOwned>(
        &self,
        tail: &str,
        body: Option<&StoreOp>,
    ) -> Result<T, WorkspaceError> {
        let mut req = self.http.post(self.url(tail));
        req = match body {
            Some(b) => req.json(b),
            None => req.json(&serde_json::json!({})),
        };
        Self::decode(self.send(req)?)
    }

    pub fn info(&self) -> Result<Info, WorkspaceError> {
        Self::decode(self.send(self.http.get(self.url("/info")))?)
    }

    /// What [`Self::info`] said within the last second, else what it says now.
    pub fn recent_info(&self) -> Result<Info, WorkspaceError> {
        let mut last = locked(&self.known.info);
        if let Some((_, _, info)) = last
            .as_ref()
            .filter(|(at, ..)| at.elapsed() < VERSION_GOOD_FOR)
        {
            return Ok(info.clone());
        }
        // The age counts from before the host was asked.
        let at = Instant::now();
        let info = self.info()?;
        *last = Some((at, at.elapsed(), info.clone()));
        Ok(info)
    }

    /// How long the host took to say its version last time.
    pub fn latency(&self) -> Option<Duration> {
        locked(&self.known.info).as_ref().map(|(_, took, _)| *took)
    }

    /// After a write of our own the next look has to see it.
    fn forget(&self) {
        *locked(&self.known.info) = None;
        *locked(&self.snapshot) = None;
    }

    /// Answer a read: from what the host said before when its data version is
    /// still the same, else by asking it.
    fn answer(&self, op: &StoreOp) -> Result<Value, WorkspaceError> {
        let Some(key) = held::key(op) else {
            return self.post_json("/read", Some(op));
        };
        let version = self.recent_info()?.data_version;
        let slot = {
            let mut answers = locked(&self.known.answers);
            if answers.0 != version {
                *answers = (version, HashMap::new());
            }
            answers.1.entry(key).or_default().clone()
        };
        let mut slot = locked(&slot);
        if let Some(v) = slot.as_ref() {
            return Ok(v.clone());
        }
        let v = match self.held.as_ref().and_then(|h| h.get(op, version)) {
            Some(v) => v,
            None => {
                let v: Value = self.post_json("/read", Some(op))?;
                if let Some(h) = &self.held {
                    h.put(op, version, &v);
                }
                v
            }
        };
        *slot = Some(v.clone());
        Ok(v)
    }

    /// Create the workspace on the host (no-op when it exists).
    pub fn create(&self) -> Result<Info, WorkspaceError> {
        self.post_json("", None)
    }

    /// Fail unless the host runs the same storage contract (CollabI17).
    pub fn ensure_schema(&self) -> Result<Info, WorkspaceError> {
        let info = self.recent_info()?;
        let mine = crate::schema_version();
        if info.schema_version != mine {
            return Err(WorkspaceError::InvalidState(format!(
                "team-schema:{}:host {} has state schema {}, this popsicle has {mine}; upgrade the older side so both come from the same release",
                self.base, info.server, info.schema_version
            )));
        }
        Ok(info)
    }

    /// Answer run and document lookups from the cached snapshot (fetching it
    /// on first use); `None` for every other op.
    fn answer_from_snapshot(&self, op: &StoreOp) -> Result<Option<Value>, WorkspaceError> {
        let wanted = matches!(
            op,
            StoreOp::list_runs {}
                | StoreOp::runs_for_issue { .. }
                | StoreOp::get_run { .. }
                | StoreOp::get_run_state { .. }
                | StoreOp::list_documents { .. }
                | StoreOp::get_document { .. }
        );
        if !wanted {
            return Ok(None);
        }
        let mut guard = locked(&self.snapshot);
        if guard.is_none() {
            let all = self.answer(&StoreOp::run_snapshot {})?;
            *guard = Some(
                serde_json::from_value(all)
                    .map_err(|e| WorkspaceError::Io(format!("bad store reply: {e}")))?,
            );
        }
        let snap = guard.as_ref().expect("snapshot loaded");
        let to = |v: serde_json::Result<Value>| v.map_err(|e| WorkspaceError::Io(e.to_string()));
        let v = match op {
            StoreOp::list_runs {} => to(serde_json::to_value(&snap.runs))?,
            StoreOp::runs_for_issue { issue_key } => to(serde_json::to_value(
                snap.runs
                    .iter()
                    .filter(|r| &r.issue_key == issue_key)
                    .collect::<Vec<_>>(),
            ))?,
            StoreOp::get_run { run_id } => to(serde_json::to_value(
                snap.runs.iter().find(|r| &r.run_id == run_id),
            ))?,
            StoreOp::get_run_state { run_id } => to(serde_json::to_value(
                snap.states
                    .iter()
                    .find(|(id, _)| id == run_id)
                    .map(|(_, s)| s),
            ))?,
            StoreOp::list_documents { path_prefix } => to(serde_json::to_value(
                snap.documents
                    .iter()
                    .filter(|d| d.file_path.starts_with(path_prefix.as_str()))
                    .collect::<Vec<_>>(),
            ))?,
            StoreOp::get_document { id } => to(serde_json::to_value(
                snap.documents.iter().find(|d| &d.id == id),
            ))?,
            _ => unreachable!("filtered above"),
        };
        Ok(Some(v))
    }

    /// Reads outside a transaction.
    pub fn reader(&self) -> Remote<ReadChannel<'_>> {
        Remote(ReadChannel(self))
    }

    /// Run `f` in one remote transaction: commit on `Ok`, roll back on `Err`.
    pub fn write<T>(
        &self,
        f: impl FnOnce(&dyn StateWrite) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        #[derive(serde::Deserialize)]
        struct Begun {
            tx: String,
        }
        self.forget();
        let begun: Begun = self.post_json("/tx", None)?;
        let tx = Remote(TxChannel {
            store: self,
            tx: begun.tx.clone(),
        });
        let out = f(&tx);
        self.forget();
        match out {
            Ok(v) => {
                let done = self.post_json::<Value>(&format!("/tx/{}/commit", begun.tx), None);
                self.forget();
                done?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.post_json::<Value>(&format!("/tx/{}/rollback", begun.tx), None);
                Err(e)
            }
        }
    }

    pub fn list_files(&self, since: u64) -> Result<Vec<FileMeta>, WorkspaceError> {
        let url = format!("{}?since={since}", self.url("/files"));
        Self::decode(self.send(self.http.get(url))?)
    }

    pub fn get_file(&self, path: &str) -> Result<Vec<u8>, WorkspaceError> {
        let resp = self.send(self.http.get(self.url(&format!("/files/{path}"))))?;
        resp.bytes()
            .map(|b| b.to_vec())
            .map_err(|e| WorkspaceError::Io(e.to_string()))
    }

    /// Upload `bytes`; `base` is the sha256 this machine last synced (`None`:
    /// the file is new here). A stale base is a `sync-conflict` (CollabI18).
    pub fn put_file(
        &self,
        path: &str,
        bytes: Vec<u8>,
        base: Option<&str>,
    ) -> Result<FileMeta, WorkspaceError> {
        let req = self
            .http
            .put(self.url(&format!("/files/{path}")))
            .header("If-Match", base.unwrap_or("none"))
            .body(bytes);
        let sent = self.send(req);
        *locked(&self.known.info) = None;
        Self::decode(sent?)
    }
}
