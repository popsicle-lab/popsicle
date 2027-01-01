//! Host core: serves the store API for any number of workspaces under one
//! data directory. Transport-agnostic — an HTTP layer maps requests onto
//! these methods and [`HostError`] onto [`super::ErrorBody`].
//!
//! Layout: `<data_dir>/workspaces/<workspace_id>/{state.db, files.db, files/…}`.
//!
//! A remote transaction (CollabI14) is a thread that owns its own connection
//! and holds `BEGIN IMMEDIATE`; ops arrive over a channel. The transaction
//! rolls back on `rollback`, when the client disappears, or after `lease`
//! without an op.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use super::{is_synced_path, sha256_hex, ErrorBody, FileMeta, Info};
use crate::{ops, SqliteStateDb, StoreOp, WorkspaceError};

const FILES_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS files (
    path       TEXT PRIMARY KEY,
    sha256     TEXT NOT NULL,
    size       INTEGER NOT NULL,
    seq        INTEGER NOT NULL,
    updated_at TEXT NOT NULL,
    updated_by TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS files_by_seq ON files (seq);
";

/// Errors a host operation returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostError {
    NotFound(String),
    BadRequest(String),
    /// The workspace's write lock is held past the busy timeout.
    Busy(String),
    /// `PUT` with a stale base; carries the host's current version.
    Conflict {
        path: String,
        current: Option<Box<FileMeta>>,
    },
    Store(WorkspaceError),
}

impl From<WorkspaceError> for HostError {
    fn from(e: WorkspaceError) -> Self {
        Self::Store(e)
    }
}

impl HostError {
    pub fn body(&self) -> ErrorBody {
        let (kind, message) = match self {
            Self::NotFound(m) => ("not_found", m.clone()),
            Self::BadRequest(m) => ("bad_request", m.clone()),
            Self::Busy(m) => ("busy", m.clone()),
            Self::Conflict { path, current } => (
                "conflict",
                match current {
                    Some(c) => format!("{path}:host has {} from {}", c.sha256, c.updated_by),
                    None => format!("{path}:host has no such file"),
                },
            ),
            Self::Store(e) => return ErrorBody::from_workspace(e),
        };
        ErrorBody {
            kind: kind.into(),
            message,
        }
    }
}

/// Precondition of a file write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IfMatch {
    /// The host must not have the file yet.
    None,
    /// The host's copy must have this sha256.
    Sha(String),
    /// Unconditional (import).
    Any,
}

impl IfMatch {
    /// Parse an `If-Match` header value (`none`, a sha256, or `*`).
    pub fn parse(header: Option<&str>) -> Self {
        match header.map(|h| h.trim().trim_matches('"')) {
            None | Some("*") => Self::Any,
            Some("none") => Self::None,
            Some(sha) => Self::Sha(sha.to_string()),
        }
    }
}

enum TxMsg {
    Op(Box<StoreOp>, mpsc::Sender<Result<Value, WorkspaceError>>),
    Commit(mpsc::Sender<Result<(), WorkspaceError>>),
    Rollback,
}

struct Ws {
    dir: PathBuf,
    read: Mutex<Connection>,
    files: Mutex<Connection>,
    version: AtomicU64,
}

struct Shared {
    workspaces: Mutex<HashMap<String, Arc<Ws>>>,
    /// tx id → (workspace id, channel to the transaction thread).
    txs: Mutex<HashMap<String, (String, mpsc::Sender<TxMsg>)>>,
}

/// The store host.
pub struct Host {
    data_dir: PathBuf,
    server: String,
    lease: Duration,
    busy: Duration,
    shared: Arc<Shared>,
}

impl Host {
    /// A host over `data_dir`; `server` names the implementation in
    /// [`Info::server`].
    pub fn new(data_dir: impl Into<PathBuf>, server: impl Into<String>) -> Self {
        Self {
            data_dir: data_dir.into(),
            server: server.into(),
            lease: Duration::from_secs(30),
            busy: Duration::from_secs(10),
            shared: Arc::new(Shared {
                workspaces: Mutex::new(HashMap::new()),
                txs: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Override the transaction lease and the write-lock wait (tests).
    pub fn with_timeouts(mut self, lease: Duration, busy: Duration) -> Self {
        self.lease = lease;
        self.busy = busy;
        self
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    fn ws_dir(&self, id: &str) -> Result<PathBuf, HostError> {
        if !crate::workspace_dir::is_valid_workspace_id(id) {
            return Err(HostError::BadRequest(format!(
                "invalid workspace id `{id}`"
            )));
        }
        Ok(self.data_dir.join("workspaces").join(id))
    }

    /// Workspace ids the host has.
    pub fn workspace_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(self.data_dir.join("workspaces"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("state.db").is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        ids.sort();
        ids
    }

    fn ws(&self, id: &str) -> Result<Arc<Ws>, HostError> {
        let dir = self.ws_dir(id)?;
        let mut map = self.shared.workspaces.lock().expect("host lock");
        if let Some(ws) = map.get(id) {
            return Ok(ws.clone());
        }
        if !dir.join("state.db").is_file() {
            return Err(HostError::NotFound(format!("workspace {id}")));
        }
        // Made by an earlier release: it gets the tables that came since.
        SqliteStateDb::open(&dir.join("state.db"))?;
        let ws = Arc::new(Ws {
            read: Mutex::new(open_conn(&dir.join("state.db"), self.busy)?),
            files: Mutex::new(open_files_db(&dir)?),
            dir,
            version: AtomicU64::new(now_millis()),
        });
        map.insert(id.to_string(), ws.clone());
        Ok(ws)
    }

    /// Create the workspace (state db with the current schema); a no-op when
    /// it exists.
    pub fn create(&self, id: &str) -> Result<Info, HostError> {
        let dir = self.ws_dir(id)?;
        std::fs::create_dir_all(dir.join("files")).map_err(io)?;
        SqliteStateDb::open(&dir.join("state.db"))?;
        self.info(id)
    }

    /// Install `src` (a personal-edition `state.db`) as the state db of a new
    /// workspace. Refuses when the workspace already exists.
    pub fn install_state_db(&self, id: &str, src: &Path) -> Result<(), HostError> {
        let dir = self.ws_dir(id)?;
        if dir.join("state.db").exists() {
            return Err(HostError::Store(WorkspaceError::InvalidState(format!(
                "workspace {id} already exists on this host"
            ))));
        }
        std::fs::create_dir_all(dir.join("files")).map_err(io)?;
        let source = Connection::open(src).map_err(db)?;
        source
            .execute("VACUUM INTO ?1", [dir.join("state.db").to_string_lossy()])
            .map_err(db)?;
        drop(source);
        // Bring the copy to the current schema (CREATE IF NOT EXISTS).
        SqliteStateDb::open(&dir.join("state.db"))?;
        Ok(())
    }

    pub fn info(&self, id: &str) -> Result<Info, HostError> {
        let ws = self.ws(id)?;
        Ok(Info {
            workspace_id: id.to_string(),
            schema_version: ops::schema_version(),
            data_version: ws.version.load(Ordering::SeqCst),
            server: self.server.clone(),
        })
    }

    /// One read outside a transaction.
    pub fn read(&self, id: &str, op: StoreOp) -> Result<Value, HostError> {
        if op.is_write() {
            return Err(HostError::BadRequest(format!(
                "`{}` writes; open a transaction",
                op.name()
            )));
        }
        let ws = self.ws(id)?;
        let conn = ws.read.lock().expect("read lock");
        Ok(ops::apply(&conn, op)?)
    }

    /// Open a write transaction; returns its id.
    pub fn begin(&self, id: &str) -> Result<String, HostError> {
        let ws = self.ws(id)?;
        let tx_id = ulid_like();
        let (tx, rx) = mpsc::channel::<TxMsg>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), HostError>>();
        let path = ws.dir.join("state.db");
        let (lease, busy) = (self.lease, self.busy);
        let shared = self.shared.clone();
        let my_id = tx_id.clone();
        self.shared
            .txs
            .lock()
            .expect("tx lock")
            .insert(tx_id.clone(), (id.to_string(), tx));
        std::thread::spawn(move || {
            let begun = open_conn(&path, busy).and_then(|c| {
                c.execute_batch("BEGIN IMMEDIATE").map(|_| c).map_err(|e| {
                    match e.sqlite_error_code() {
                        Some(rusqlite::ErrorCode::DatabaseBusy) => {
                            HostError::Busy("another transaction holds the write lock".into())
                        }
                        _ => db(e),
                    }
                })
            });
            let conn = match begun {
                Ok(c) => {
                    let _ = ready_tx.send(Ok(()));
                    c
                }
                Err(e) => {
                    shared.txs.lock().expect("tx lock").remove(&my_id);
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            loop {
                match rx.recv_timeout(lease) {
                    Ok(TxMsg::Op(op, reply)) => {
                        let _ = reply.send(ops::apply(&conn, *op));
                    }
                    Ok(TxMsg::Commit(reply)) => {
                        let r = conn
                            .execute_batch("COMMIT")
                            .map_err(|e| WorkspaceError::Io(e.to_string()));
                        if r.is_ok() {
                            ws.version.fetch_add(1, Ordering::SeqCst);
                        } else {
                            let _ = conn.execute_batch("ROLLBACK");
                        }
                        let _ = reply.send(r);
                        break;
                    }
                    Ok(TxMsg::Rollback) | Err(_) => {
                        let _ = conn.execute_batch("ROLLBACK");
                        break;
                    }
                }
            }
            shared.txs.lock().expect("tx lock").remove(&my_id);
        });
        ready_rx.recv().map_err(|_| {
            HostError::Store(WorkspaceError::Io("transaction thread died".into()))
        })??;
        Ok(tx_id)
    }

    fn tx_sender(&self, id: &str, tx: &str) -> Result<mpsc::Sender<TxMsg>, HostError> {
        self.shared
            .txs
            .lock()
            .expect("tx lock")
            .get(tx)
            .filter(|(ws, _)| ws == id)
            .map(|(_, s)| s.clone())
            .ok_or_else(|| {
                HostError::NotFound(format!("transaction {tx} (rolled back or expired)"))
            })
    }

    /// Run one op inside transaction `tx`.
    pub fn tx_op(&self, id: &str, tx: &str, op: StoreOp) -> Result<Value, HostError> {
        let (reply, rx) = mpsc::channel();
        self.tx_sender(id, tx)?
            .send(TxMsg::Op(Box::new(op), reply))
            .map_err(|_| HostError::NotFound(format!("transaction {tx}")))?;
        rx.recv()
            .map_err(|_| HostError::NotFound(format!("transaction {tx}")))?
            .map_err(HostError::Store)
    }

    pub fn commit(&self, id: &str, tx: &str) -> Result<(), HostError> {
        let (reply, rx) = mpsc::channel();
        self.tx_sender(id, tx)?
            .send(TxMsg::Commit(reply))
            .map_err(|_| HostError::NotFound(format!("transaction {tx}")))?;
        rx.recv()
            .map_err(|_| HostError::NotFound(format!("transaction {tx}")))?
            .map_err(HostError::Store)
    }

    pub fn rollback(&self, id: &str, tx: &str) -> Result<(), HostError> {
        if let Ok(s) = self.tx_sender(id, tx) {
            let _ = s.send(TxMsg::Rollback);
        }
        Ok(())
    }

    /// Files changed after `since`, oldest first.
    pub fn list_files(&self, id: &str, since: u64) -> Result<Vec<FileMeta>, HostError> {
        let ws = self.ws(id)?;
        let conn = ws.files.lock().expect("files lock");
        let mut stmt = conn
            .prepare(
                "SELECT path, sha256, size, seq, updated_at, updated_by FROM files
                 WHERE seq > ?1 ORDER BY seq",
            )
            .map_err(db)?;
        let rows = stmt
            .query_map([since as i64], file_row)
            .map_err(db)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db)?;
        Ok(rows)
    }

    pub fn get_file(&self, id: &str, path: &str) -> Result<(Vec<u8>, FileMeta), HostError> {
        check_path(path)?;
        let ws = self.ws(id)?;
        let meta = {
            let conn = ws.files.lock().expect("files lock");
            current(&conn, path)?
        }
        .ok_or_else(|| HostError::NotFound(format!("file {path}")))?;
        let bytes = std::fs::read(ws.dir.join("files").join(path)).map_err(io)?;
        Ok((bytes, meta))
    }

    /// Store `bytes` at `path` if `if_match` holds (CollabI18).
    pub fn put_file(
        &self,
        id: &str,
        path: &str,
        bytes: &[u8],
        if_match: IfMatch,
        by: &str,
    ) -> Result<FileMeta, HostError> {
        check_path(path)?;
        let ws = self.ws(id)?;
        let conn = ws.files.lock().expect("files lock");
        let cur = current(&conn, path)?;
        let sha = sha256_hex(bytes);
        let ok = match (&if_match, &cur) {
            (IfMatch::Any, _) | (IfMatch::None, None) => true,
            (IfMatch::Sha(base), Some(c)) => *base == c.sha256,
            _ => false,
        };
        if let Some(c) = cur.as_ref().filter(|c| c.sha256 == sha) {
            return Ok(c.clone());
        }
        if !ok {
            return Err(HostError::Conflict {
                path: path.to_string(),
                current: cur.map(Box::new),
            });
        }
        let target = ws.dir.join("files").join(path);
        std::fs::create_dir_all(target.parent().expect("file has a parent")).map_err(io)?;
        let tmp = target.with_extension("upload.tmp");
        std::fs::write(&tmp, bytes).map_err(io)?;
        std::fs::rename(&tmp, &target).map_err(io)?;
        let seq: i64 = conn
            .query_row("SELECT COALESCE(MAX(seq), 0) + 1 FROM files", [], |r| {
                r.get(0)
            })
            .map_err(db)?;
        let meta = FileMeta {
            path: path.to_string(),
            sha256: sha,
            size: bytes.len() as u64,
            seq: seq as u64,
            updated_at: crate::time::now_rfc3339(),
            updated_by: by.to_string(),
        };
        conn.execute(
            "INSERT OR REPLACE INTO files (path, sha256, size, seq, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                meta.path,
                meta.sha256,
                meta.size as i64,
                seq,
                meta.updated_at,
                meta.updated_by
            ],
        )
        .map_err(db)?;
        ws.version.fetch_add(1, Ordering::SeqCst);
        Ok(meta)
    }
}

fn check_path(path: &str) -> Result<(), HostError> {
    if is_synced_path(path) {
        Ok(())
    } else {
        Err(HostError::BadRequest(format!(
            "`{path}` is not a synced state file (artifacts/** or runs/*.evidence.json)"
        )))
    }
}

fn current(conn: &Connection, path: &str) -> Result<Option<FileMeta>, HostError> {
    conn.query_row(
        "SELECT path, sha256, size, seq, updated_at, updated_by FROM files WHERE path = ?1",
        [path],
        file_row,
    )
    .optional()
    .map_err(db)
}

fn file_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<FileMeta> {
    Ok(FileMeta {
        path: r.get(0)?,
        sha256: r.get(1)?,
        size: r.get::<_, i64>(2)? as u64,
        seq: r.get::<_, i64>(3)? as u64,
        updated_at: r.get(4)?,
        updated_by: r.get(5)?,
    })
}

fn open_conn(path: &Path, busy: Duration) -> Result<Connection, HostError> {
    let conn = Connection::open(path).map_err(db)?;
    conn.busy_timeout(busy).map_err(db)?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(db)?;
    Ok(conn)
}

fn open_files_db(dir: &Path) -> Result<Connection, HostError> {
    let conn = open_conn(&dir.join("files.db"), Duration::from_secs(10))?;
    conn.execute_batch(FILES_SCHEMA).map_err(db)?;
    Ok(conn)
}

fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// A unique, unguessable transaction id (time, counter, per-process random).
fn ulid_like() -> String {
    use std::hash::{BuildHasher, Hasher};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(n);
    format!("tx-{:x}-{n:x}-{:016x}", now_millis(), h.finish())
}

fn db(e: rusqlite::Error) -> HostError {
    HostError::Store(WorkspaceError::Io(e.to_string()))
}

fn io(e: std::io::Error) -> HostError {
    HostError::Store(WorkspaceError::Io(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{OpTransport, Remote, WriteTransport};
    use crate::{Counter, IssueRow, StateRead, StateWrite};

    fn host() -> (Host, PathBuf) {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "storage-host-{}-{}-{}",
            std::process::id(),
            now_millis(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let h = Host::new(&dir, "test-host")
            .with_timeouts(Duration::from_millis(300), Duration::from_millis(200));
        h.create("ws1").unwrap();
        (h, dir)
    }

    struct Tx<'a>(&'a Host, String);
    impl OpTransport for Tx<'_> {
        fn call(&self, op: StoreOp) -> Result<Value, WorkspaceError> {
            self.0
                .tx_op("ws1", &self.1, op)
                .map_err(|e| e.body().into_workspace())
        }
    }
    impl WriteTransport for Tx<'_> {}

    fn issue(key: &str) -> IssueRow {
        IssueRow {
            key: key.into(),
            issue_type: "bug".into(),
            priority: "low".into(),
            status: "open".into(),
            title: "t".into(),
            product_id: "p".into(),
            spec_id: "s".into(),
            pipeline: None,
            description: String::new(),
            scope: vec![],
        }
    }

    #[test]
    fn committed_tx_is_visible_and_bumps_version() {
        let (h, _) = host();
        let v0 = h.info("ws1").unwrap().data_version;
        let id = h.begin("ws1").unwrap();
        let tx = Remote(Tx(&h, id.clone()));
        assert_eq!(tx.next_counter(Counter::Issue).unwrap(), 1);
        tx.put_issue(&issue("PROJ-1")).unwrap();
        assert_eq!(tx.list_issues().unwrap().len(), 1);
        h.commit("ws1", &id).unwrap();
        let v = h.read("ws1", StoreOp::list_issues {}).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 1);
        assert!(h.info("ws1").unwrap().data_version > v0);
    }

    #[test]
    fn a_workspace_of_an_earlier_release_gets_the_new_tables() {
        let (h, _) = host();
        let id = h.begin("ws1").unwrap();
        Remote(Tx(&h, id.clone()))
            .put_issue(&issue("PROJ-1"))
            .unwrap();
        h.commit("ws1", &id).unwrap();
        let old = Connection::open(h.data_dir().join("workspaces/ws1/state.db")).unwrap();
        old.execute_batch(
            "DROP TABLE topic_members; DROP TABLE topics; DROP TABLE issue_dependencies;",
        )
        .unwrap();
        // As after an upgrade: a host that has not opened it yet.
        let again = Host::new(h.data_dir(), "test");
        let topics = again.read("ws1", StoreOp::list_topics {}).unwrap();
        assert_eq!(topics, serde_json::json!([]));
        let issues = again.read("ws1", StoreOp::list_issues {}).unwrap();
        assert_eq!(issues.as_array().unwrap().len(), 1);
    }

    #[test]
    fn rolled_back_and_expired_txs_leave_nothing() {
        let (h, _) = host();
        let id = h.begin("ws1").unwrap();
        Remote(Tx(&h, id.clone()))
            .put_issue(&issue("PROJ-1"))
            .unwrap();
        h.rollback("ws1", &id).unwrap();
        let id = h.begin("ws1").unwrap();
        Remote(Tx(&h, id.clone()))
            .put_issue(&issue("PROJ-2"))
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(matches!(h.commit("ws1", &id), Err(HostError::NotFound(_))));
        let v = h.read("ws1", StoreOp::list_issues {}).unwrap();
        assert!(v.as_array().unwrap().is_empty());
    }

    #[test]
    fn second_writer_waits_then_is_busy() {
        let (h, _) = host();
        let first = h.begin("ws1").unwrap();
        assert!(matches!(h.begin("ws1"), Err(HostError::Busy(_))));
        h.commit("ws1", &first).unwrap();
        let again = h.begin("ws1").unwrap();
        h.rollback("ws1", &again).unwrap();
    }

    #[test]
    fn reads_reject_writes_and_unknown_workspaces() {
        let (h, _) = host();
        let op = StoreOp::put_issue { issue: issue("X") };
        assert!(matches!(h.read("ws1", op), Err(HostError::BadRequest(_))));
        assert!(matches!(h.info("nope"), Err(HostError::NotFound(_))));
        assert!(matches!(h.info("../x"), Err(HostError::BadRequest(_))));
    }

    #[test]
    fn file_writes_need_the_current_base() {
        let (h, _) = host();
        let p = "artifacts/01R/doc-1.prd.md";
        let a = h.put_file("ws1", p, b"v1", IfMatch::None, "mac").unwrap();
        assert!(matches!(
            h.put_file("ws1", p, b"v2", IfMatch::None, "ecs"),
            Err(HostError::Conflict { .. })
        ));
        let b = h
            .put_file("ws1", p, b"v2", IfMatch::Sha(a.sha256.clone()), "ecs")
            .unwrap();
        assert!(b.seq > a.seq);
        assert!(matches!(
            h.put_file("ws1", p, b"v3", IfMatch::Sha(a.sha256.clone()), "mac"),
            Err(HostError::Conflict { .. })
        ));
        assert_eq!(h.get_file("ws1", p).unwrap().0, b"v2");
        assert_eq!(h.list_files("ws1", a.seq).unwrap(), vec![b.clone()]);
        assert!(matches!(
            h.put_file("ws1", "state.db", b"x", IfMatch::Any, "mac"),
            Err(HostError::BadRequest(_))
        ));
    }
}
