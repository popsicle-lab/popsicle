//! SQLite state backend (ADR-013, ADR-033).
//!
//! Every operation is its own transaction against `state.db`: reads see one
//! consistent snapshot, writes run inside `BEGIN IMMEDIATE` so concurrent
//! processes serialize on the write lock instead of overwriting each other.
//! The db runs in WAL mode with a busy timeout, and the issue / run / doc
//! counters are incremented atomically inside the write transaction.
//! Document bodies live in artifact files, not in the db.

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, Transaction, TransactionBehavior};

use crate::{DocumentRow, IssueRow, IssueTaskLink, RunRow, WorkspaceError};

const BUSY_TIMEOUT: Duration = Duration::from_millis(5000);

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS issues (
    key          TEXT PRIMARY KEY,
    issue_type   TEXT NOT NULL,
    priority     TEXT NOT NULL,
    status       TEXT NOT NULL,
    title        TEXT NOT NULL,
    spec_id      TEXT NOT NULL,
    pipeline     TEXT,
    description  TEXT NOT NULL,
    product_id   TEXT NOT NULL DEFAULT '',
    epic_task_id TEXT
);
CREATE TABLE IF NOT EXISTS runs (
    run_id        TEXT PRIMARY KEY,
    issue_key     TEXT NOT NULL,
    pipeline_name TEXT NOT NULL,
    spec_id       TEXT NOT NULL,
    spec_locked   INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS documents (
    id        TEXT PRIMARY KEY,
    doc_type  TEXT NOT NULL,
    title     TEXT NOT NULL,
    status    TEXT NOT NULL,
    version   INTEGER NOT NULL,
    parent_id TEXT,
    file_path TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS issue_tasks (
    issue_key      TEXT NOT NULL,
    sort_order     INTEGER NOT NULL,
    role           TEXT NOT NULL,
    task_id        TEXT,
    proposed_title TEXT,
    journey_stage  TEXT,
    source         TEXT NOT NULL,
    PRIMARY KEY (issue_key, sort_order)
);
";

/// Counters handed out by [`WriteTx::next_counter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Counter {
    Issue,
    Run,
    Doc,
}

impl Counter {
    fn key(self) -> &'static str {
        match self {
            Self::Issue => "next_issue_num",
            Self::Run => "next_run_num",
            Self::Doc => "next_doc_num",
        }
    }
}

/// Handle on the SQLite state database.
pub struct SqliteStateDb {
    conn: Connection,
}

impl SqliteStateDb {
    /// Open (creating the file and schema if needed) the db at `path`.
    pub fn open(path: &Path) -> Result<Self, WorkspaceError> {
        let conn = Connection::open(path).map_err(db_err)?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(db_err)?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(db_err)?;
        let mut db = Self { conn };
        db.write(|tx| tx.0.execute_batch(SCHEMA).map_err(db_err))?;
        Ok(db)
    }

    /// Run `f` inside one `BEGIN IMMEDIATE` transaction; commits when `f`
    /// returns `Ok`, rolls back otherwise.
    pub fn write<T>(
        &mut self,
        f: impl FnOnce(&WriteTx<'_>) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        let tx = WriteTx(
            self.conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_err)?,
        );
        let out = f(&tx)?;
        tx.0.commit().map_err(db_err)?;
        Ok(out)
    }
}

/// A write transaction holding the db write lock.
pub struct WriteTx<'a>(Transaction<'a>);

impl WriteTx<'_> {
    /// Allocate the next number of `counter` (starting at 1).
    pub fn next_counter(&self, counter: Counter) -> Result<u32, WorkspaceError> {
        self.0
            .query_row(
                "INSERT INTO meta (key, value) VALUES (?1, 2)
                 ON CONFLICT(key) DO UPDATE SET value = value + 1
                 RETURNING value - 1",
                [counter.key()],
                |row| row.get(0),
            )
            .map_err(db_err)
    }

    /// Insert or replace an issue row.
    pub fn put_issue(&self, issue: &IssueRow) -> Result<(), WorkspaceError> {
        self.0
            .execute(
                "INSERT OR REPLACE INTO issues (key, issue_type, priority, status, title, product_id, spec_id, pipeline, description, epic_task_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    issue.key,
                    issue.issue_type,
                    issue.priority,
                    issue.status,
                    issue.title,
                    issue.product_id,
                    issue.spec_id,
                    issue.pipeline,
                    issue.description,
                    issue.epic_task_id,
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn insert_issue_task(&self, link: &IssueTaskLink) -> Result<(), WorkspaceError> {
        self.0
            .execute(
                "INSERT INTO issue_tasks (issue_key, sort_order, role, task_id, proposed_title, journey_stage, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    link.issue_key,
                    link.sort_order as i64,
                    link.role,
                    link.task_id,
                    link.proposed_title,
                    link.journey_stage,
                    link.source,
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Delete the task links of `issue_key` that have `role`.
    pub fn delete_issue_tasks(&self, issue_key: &str, role: &str) -> Result<(), WorkspaceError> {
        self.0
            .execute(
                "DELETE FROM issue_tasks WHERE issue_key = ?1 AND role = ?2",
                params![issue_key, role],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn insert_run(&self, run: &RunRow) -> Result<(), WorkspaceError> {
        self.0
            .execute(
                "INSERT INTO runs (run_id, issue_key, pipeline_name, spec_id, spec_locked)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    run.run_id,
                    run.issue_key,
                    run.pipeline_name,
                    run.spec_id,
                    run.spec_locked as i64,
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn insert_document(&self, doc: &DocumentRow) -> Result<(), WorkspaceError> {
        self.0
            .execute(
                "INSERT INTO documents (id, doc_type, title, status, version, parent_id, file_path)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    doc.id,
                    doc.doc_type,
                    doc.title,
                    doc.status,
                    doc.version,
                    doc.parent_id,
                    doc.file_path,
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }
}

/// Row-level reads, available outside and inside a write transaction.
pub trait StateRead {
    #[doc(hidden)]
    fn conn(&self) -> &Connection;

    fn list_issues(&self) -> Result<Vec<IssueRow>, WorkspaceError> {
        query_issues(self.conn(), "ORDER BY key", [])
    }

    fn get_issue(&self, key: &str) -> Result<Option<IssueRow>, WorkspaceError> {
        Ok(query_issues(self.conn(), "WHERE key = ?1", [key])?
            .into_iter()
            .next())
    }

    fn list_issue_tasks(&self, issue_key: &str) -> Result<Vec<IssueTaskLink>, WorkspaceError> {
        let mut stmt = self
            .conn()
            .prepare(
                "SELECT issue_key, sort_order, role, task_id, proposed_title, journey_stage, source
                 FROM issue_tasks WHERE issue_key = ?1 ORDER BY sort_order",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([issue_key], |row| {
                Ok(IssueTaskLink {
                    issue_key: row.get(0)?,
                    sort_order: row.get::<_, i64>(1)? as u32,
                    role: row.get(2)?,
                    task_id: row.get(3)?,
                    proposed_title: row.get(4)?,
                    journey_stage: row.get(5)?,
                    source: row.get(6)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    fn list_runs(&self) -> Result<Vec<RunRow>, WorkspaceError> {
        query_runs(self.conn(), "ORDER BY run_id", [])
    }

    fn runs_for_issue(&self, issue_key: &str) -> Result<Vec<RunRow>, WorkspaceError> {
        query_runs(
            self.conn(),
            "WHERE issue_key = ?1 ORDER BY run_id",
            [issue_key],
        )
    }

    fn get_run(&self, run_id: &str) -> Result<Option<RunRow>, WorkspaceError> {
        Ok(query_runs(self.conn(), "WHERE run_id = ?1", [run_id])?
            .into_iter()
            .next())
    }

    /// Documents whose artifact path starts with `path_prefix` (all when empty).
    fn list_documents(&self, path_prefix: &str) -> Result<Vec<DocumentRow>, WorkspaceError> {
        query_documents(
            self.conn(),
            "WHERE substr(file_path, 1, length(?1)) = ?1 ORDER BY id",
            [path_prefix],
        )
    }

    fn get_document(&self, id: &str) -> Result<Option<DocumentRow>, WorkspaceError> {
        Ok(query_documents(self.conn(), "WHERE id = ?1", [id])?
            .into_iter()
            .next())
    }
}

impl StateRead for SqliteStateDb {
    fn conn(&self) -> &Connection {
        &self.conn
    }
}

impl StateRead for WriteTx<'_> {
    fn conn(&self) -> &Connection {
        &self.0
    }
}

fn query_issues<P: rusqlite::Params>(
    conn: &Connection,
    tail: &str,
    p: P,
) -> Result<Vec<IssueRow>, WorkspaceError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT key, issue_type, priority, status, title, product_id, spec_id, pipeline, description, epic_task_id FROM issues {tail}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(p, |row| {
            Ok(IssueRow {
                key: row.get(0)?,
                issue_type: row.get(1)?,
                priority: row.get(2)?,
                status: row.get(3)?,
                title: row.get(4)?,
                product_id: row.get(5)?,
                spec_id: row.get(6)?,
                pipeline: row.get(7)?,
                description: row.get(8)?,
                epic_task_id: row.get(9)?,
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<_, _>>().map_err(db_err)
}

fn query_runs<P: rusqlite::Params>(
    conn: &Connection,
    tail: &str,
    p: P,
) -> Result<Vec<RunRow>, WorkspaceError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT run_id, issue_key, pipeline_name, spec_id, spec_locked FROM runs {tail}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(p, |row| {
            Ok(RunRow {
                run_id: row.get(0)?,
                issue_key: row.get(1)?,
                pipeline_name: row.get(2)?,
                spec_id: row.get(3)?,
                spec_locked: row.get::<_, i64>(4)? != 0,
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<_, _>>().map_err(db_err)
}

fn query_documents<P: rusqlite::Params>(
    conn: &Connection,
    tail: &str,
    p: P,
) -> Result<Vec<DocumentRow>, WorkspaceError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, doc_type, title, status, version, parent_id, file_path FROM documents {tail}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(p, |row| {
            Ok(DocumentRow {
                id: row.get(0)?,
                doc_type: row.get(1)?,
                title: row.get(2)?,
                status: row.get(3)?,
                version: row.get(4)?,
                parent_id: row.get(5)?,
                file_path: row.get(6)?,
                body: String::new(),
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<_, _>>().map_err(db_err)
}

fn db_err(e: rusqlite::Error) -> WorkspaceError {
    WorkspaceError::Io(format!("sqlite: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(key: &str) -> IssueRow {
        IssueRow {
            key: key.into(),
            issue_type: "technical".into(),
            priority: "medium".into(),
            status: "open".into(),
            title: "t".into(),
            product_id: "p".into(),
            spec_id: "p".into(),
            pipeline: None,
            description: String::new(),
            epic_task_id: None,
        }
    }

    #[test]
    fn counters_start_at_one_and_are_independent() {
        let dir = tempdir();
        let mut db = SqliteStateDb::open(&dir.join("state.db")).unwrap();
        let got = db
            .write(|tx| {
                Ok([
                    tx.next_counter(Counter::Issue)?,
                    tx.next_counter(Counter::Issue)?,
                    tx.next_counter(Counter::Doc)?,
                ])
            })
            .unwrap();
        assert_eq!(got, [1, 2, 1]);
    }

    #[test]
    fn failed_write_rolls_back() {
        let dir = tempdir();
        let mut db = SqliteStateDb::open(&dir.join("state.db")).unwrap();
        let err = db.write(|tx| {
            tx.next_counter(Counter::Issue)?;
            tx.put_issue(&issue("PROJ-1"))?;
            Err::<(), _>(WorkspaceError::InvalidState("boom".into()))
        });
        assert!(err.is_err());
        assert!(db.list_issues().unwrap().is_empty());
        assert_eq!(db.write(|tx| tx.next_counter(Counter::Issue)).unwrap(), 1);
    }

    #[test]
    fn reopen_uses_wal_and_keeps_rows() {
        let dir = tempdir();
        let path = dir.join("state.db");
        let mut db = SqliteStateDb::open(&path).unwrap();
        db.write(|tx| tx.put_issue(&issue("PROJ-1"))).unwrap();
        drop(db);
        let db = SqliteStateDb::open(&path).unwrap();
        let mode: String = db
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        assert_eq!(db.get_issue("PROJ-1").unwrap().unwrap().key, "PROJ-1");
        assert!(db.get_issue("PROJ-2").unwrap().is_none());
    }

    fn tempdir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "storage-sqlite-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
