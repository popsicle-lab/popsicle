//! SQLite state backend (ADR-013, ADR-033, ADR-034).
//!
//! Every operation is its own transaction against `state.db`: reads see one
//! consistent snapshot, writes run inside `BEGIN IMMEDIATE` so concurrent
//! processes serialize on the write lock instead of overwriting each other.
//! The db runs in WAL mode with a busy timeout, and the issue / run / doc
//! counters are incremented atomically inside the write transaction.
//! Run and stage progress live here too; document bodies live in artifact
//! files under the workspace state directory.

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::topics::{IssueDependencies, Member, Place, Topic};
use crate::{
    ActivityRow, ClaimRow, DocumentRow, IssueRow, IssueTaskLink, ProductPinRow, RunNoteRow, RunRow,
    RunStateRow, SessionRow, StageRow, TelemetryEventRow, WorkspaceError,
};

const BUSY_TIMEOUT: Duration = Duration::from_millis(5000);

pub(crate) const SCHEMA: &str = "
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
    scope        TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS product_pins (
    product_id     TEXT PRIMARY KEY,
    pinned_sha     TEXT NOT NULL,
    updated_at     TEXT NOT NULL,
    updated_by_run TEXT
);
CREATE TABLE IF NOT EXISTS run_notes (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    at         TEXT NOT NULL,
    run_id     TEXT NOT NULL,
    stage      TEXT,
    session_id TEXT,
    body       TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS telemetry_events (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    at         TEXT NOT NULL,
    session_id TEXT,
    run_id     TEXT NOT NULL,
    span       TEXT NOT NULL,
    payload    TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS telemetry_events_by_run ON telemetry_events (run_id, id);
CREATE TABLE IF NOT EXISTS runs (
    run_id              TEXT PRIMARY KEY,
    issue_key           TEXT NOT NULL,
    pipeline_name       TEXT NOT NULL,
    spec_id             TEXT NOT NULL,
    spec_locked         INTEGER NOT NULL,
    base_sha            TEXT NOT NULL,
    branch              TEXT,
    worktree_path       TEXT,
    created_at          TEXT NOT NULL,
    run_status          TEXT NOT NULL,
    current_stage_index INTEGER NOT NULL,
    total_stages        INTEGER NOT NULL,
    head_sha            TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS stages (
    run_id            TEXT NOT NULL,
    idx               INTEGER NOT NULL,
    name              TEXT NOT NULL,
    status            TEXT NOT NULL,
    requires_approval INTEGER NOT NULL,
    approved_at       INTEGER NOT NULL,
    completed_at      TEXT,
    head_sha          TEXT,
    doc_ids           TEXT NOT NULL,
    PRIMARY KEY (run_id, idx)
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
CREATE TABLE IF NOT EXISTS sessions (
    id           TEXT PRIMARY KEY,
    label        TEXT NOT NULL,
    owner        TEXT NOT NULL,
    pid          INTEGER NOT NULL,
    host         TEXT NOT NULL,
    started_at   TEXT NOT NULL,
    last_seen_at TEXT NOT NULL,
    ended_at     TEXT
);
CREATE TABLE IF NOT EXISTS stage_claims (
    id          TEXT PRIMARY KEY,
    run_id      TEXT NOT NULL,
    stage       TEXT NOT NULL,
    session_id  TEXT NOT NULL REFERENCES sessions(id),
    claimed_at  TEXT NOT NULL,
    expires_at  TEXT NOT NULL,
    released_at TEXT
);
CREATE INDEX IF NOT EXISTS stage_claims_by_stage ON stage_claims (run_id, stage);
CREATE TABLE IF NOT EXISTS activity (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    at        TEXT NOT NULL,
    actor     TEXT NOT NULL,
    issue_key TEXT,
    run_id    TEXT,
    stage     TEXT,
    action    TEXT NOT NULL,
    payload   TEXT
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
CREATE TABLE IF NOT EXISTS topics (
    id           TEXT PRIMARY KEY,
    title        TEXT NOT NULL,
    description  TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    closed       INTEGER NOT NULL,
    branch       TEXT NOT NULL,
    base_sha     TEXT NOT NULL,
    machine      TEXT,
    machine_name TEXT,
    path         TEXT
);
CREATE TABLE IF NOT EXISTS topic_members (
    topic_id   TEXT NOT NULL REFERENCES topics(id),
    sort_order INTEGER NOT NULL,
    issue_key  TEXT NOT NULL,
    alone      INTEGER NOT NULL,
    awaiting   TEXT,
    returned   TEXT NOT NULL,
    PRIMARY KEY (topic_id, issue_key)
);
CREATE TABLE IF NOT EXISTS issue_dependencies (
    issue_key  TEXT NOT NULL,
    sort_order INTEGER NOT NULL,
    depends_on TEXT NOT NULL,
    PRIMARY KEY (issue_key, depends_on)
);
";

/// Counters handed out by [`WriteTx::next_counter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Counter {
    Issue,
    Doc,
}

impl Counter {
    fn key(self) -> &'static str {
        match self {
            Self::Issue => "next_issue_num",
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

impl SqliteStateDb {
    /// Merge the WAL into the main db file and truncate it.
    pub fn checkpoint(&self) -> Result<(), WorkspaceError> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .map_err(db_err)
    }

    /// Changes whenever another connection commits a write (the HTTP API's
    /// change feed, ADR-040 Decision 7).
    pub fn data_version(&self) -> Result<i64, WorkspaceError> {
        self.conn
            .query_row("PRAGMA data_version", [], |row| row.get(0))
            .map_err(db_err)
    }
}

/// A write transaction holding the db write lock.
pub struct WriteTx<'a>(Transaction<'a>);

impl SqliteStateDb {
    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }
}

impl WriteTx<'_> {
    pub(crate) fn conn(&self) -> &Connection {
        &self.0
    }
}

/// Row-level SQL shared by the local backends and the remote host
/// ([`crate::ops`] generates the traits and the op dispatch over these).
pub(crate) mod sql {
    use super::*;
    /// Allocate the next number of `counter` (starting at 1).
    pub(crate) fn next_counter(db: &Connection, counter: Counter) -> Result<u32, WorkspaceError> {
        db.query_row(
            "INSERT INTO meta (key, value) VALUES (?1, 2)
                 ON CONFLICT(key) DO UPDATE SET value = value + 1
                 RETURNING value - 1",
            [counter.key()],
            |row| row.get(0),
        )
        .map_err(db_err)
    }

    /// Insert or replace an issue row.
    pub(crate) fn put_issue(db: &Connection, issue: &IssueRow) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT OR REPLACE INTO issues (key, issue_type, priority, status, title, product_id, spec_id, pipeline, description, scope)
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
                    issue.scope.join("\n"),
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub(crate) fn insert_issue_task(
        db: &Connection,
        link: &IssueTaskLink,
    ) -> Result<(), WorkspaceError> {
        db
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
    pub(crate) fn delete_issue_tasks(
        db: &Connection,
        issue_key: &str,
        role: &str,
    ) -> Result<(), WorkspaceError> {
        db.execute(
            "DELETE FROM issue_tasks WHERE issue_key = ?1 AND role = ?2",
            params![issue_key, role],
        )
        .map(|_| ())
        .map_err(db_err)
    }

    /// Insert a new run with its initial pipeline state.
    pub(crate) fn insert_run(
        db: &Connection,
        run: &RunRow,
        state: &RunStateRow,
    ) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT INTO runs (run_id, issue_key, pipeline_name, spec_id, spec_locked, base_sha, branch, worktree_path, created_at, run_status, current_stage_index, total_stages, head_sha)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, '', 0, 0, '')",
                params![
                    run.run_id,
                    run.issue_key,
                    run.pipeline_name,
                    run.spec_id,
                    run.spec_locked as i64,
                    run.base_sha,
                    run.branch,
                    run.worktree_path,
                    run.created_at,
                ],
            )
            .map_err(db_err)?;
        put_run_state(db, &run.run_id, state)
    }

    /// Replace the pipeline state of an existing run.
    pub(crate) fn put_run_state(
        db: &Connection,
        run_id: &str,
        state: &RunStateRow,
    ) -> Result<(), WorkspaceError> {
        let updated = db
            .execute(
                "UPDATE runs SET run_status = ?2, current_stage_index = ?3, total_stages = ?4, head_sha = ?5
                 WHERE run_id = ?1",
                params![
                    run_id,
                    state.run_status,
                    state.current_stage_index,
                    state.total_stages,
                    state.head_sha,
                ],
            )
            .map_err(db_err)?;
        if updated == 0 {
            return Err(WorkspaceError::NotFound(format!("run {run_id}")));
        }
        db.execute("DELETE FROM stages WHERE run_id = ?1", [run_id])
            .map_err(db_err)?;
        for (idx, stage) in state.stages.iter().enumerate() {
            db
                .execute(
                    "INSERT INTO stages (run_id, idx, name, status, requires_approval, approved_at, completed_at, head_sha, doc_ids)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        run_id,
                        idx as i64,
                        stage.name,
                        stage.status,
                        stage.requires_approval as i64,
                        stage.approved_at,
                        stage.completed_at,
                        stage.head_sha,
                        stage.doc_ids.join(","),
                    ],
                )
                .map_err(db_err)?;
        }
        Ok(())
    }

    pub(crate) fn insert_session(db: &Connection, s: &SessionRow) -> Result<(), WorkspaceError> {
        db.execute(
            "INSERT INTO sessions (id, label, owner, pid, host, started_at, last_seen_at, ended_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                s.id,
                s.label,
                s.owner,
                s.pid,
                s.host,
                s.started_at,
                s.last_seen_at,
                s.ended_at
            ],
        )
        .map(|_| ())
        .map_err(db_err)
    }

    /// End a session and release the claims it holds.
    pub(crate) fn end_session(db: &Connection, id: &str, now: &str) -> Result<(), WorkspaceError> {
        db
            .execute(
                "UPDATE sessions SET ended_at = ?2, last_seen_at = ?2 WHERE id = ?1 AND ended_at IS NULL",
                params![id, now],
            )
            .map_err(db_err)?;
        db
            .execute(
                "UPDATE stage_claims SET released_at = ?2 WHERE session_id = ?1 AND released_at IS NULL",
                params![id, now],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Mark the session alive and extend its live claims to `lease_until`.
    pub(crate) fn heartbeat(
        db: &Connection,
        id: &str,
        now: &str,
        lease_until: &str,
    ) -> Result<(), WorkspaceError> {
        db.execute(
            "UPDATE sessions SET last_seen_at = ?2 WHERE id = ?1 AND ended_at IS NULL",
            params![id, now],
        )
        .map_err(db_err)?;
        db.execute(
            "UPDATE stage_claims SET expires_at = ?3
                 WHERE session_id = ?1 AND released_at IS NULL AND expires_at > ?2",
            params![id, now, lease_until],
        )
        .map(|_| ())
        .map_err(db_err)
    }

    pub(crate) fn insert_claim(db: &Connection, c: &ClaimRow) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT INTO stage_claims (id, run_id, stage, session_id, claimed_at, expires_at, released_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![c.id, c.run_id, c.stage, c.session_id, c.claimed_at, c.expires_at, c.released_at],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub(crate) fn set_claim_expiry(
        db: &Connection,
        claim_id: &str,
        expires_at: &str,
    ) -> Result<(), WorkspaceError> {
        db.execute(
            "UPDATE stage_claims SET expires_at = ?2 WHERE id = ?1",
            params![claim_id, expires_at],
        )
        .map(|_| ())
        .map_err(db_err)
    }

    /// Release every unreleased claim on `(run_id, stage)`.
    pub(crate) fn release_claims(
        db: &Connection,
        run_id: &str,
        stage: &str,
        now: &str,
    ) -> Result<(), WorkspaceError> {
        db
            .execute(
                "UPDATE stage_claims SET released_at = ?3 WHERE run_id = ?1 AND stage = ?2 AND released_at IS NULL",
                params![run_id, stage, now],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_activity(
        db: &Connection,
        at: &str,
        actor: &str,
        issue_key: Option<&str>,
        run_id: Option<&str>,
        stage: Option<&str>,
        action: &str,
        payload: Option<&str>,
    ) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT INTO activity (at, actor, issue_key, run_id, stage, action, payload) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![at, actor, issue_key, run_id, stage, action, payload],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Move a run's base commit (after a rebase was revalidated).
    pub(crate) fn set_run_base_sha(
        db: &Connection,
        run_id: &str,
        sha: &str,
    ) -> Result<(), WorkspaceError> {
        db.execute(
            "UPDATE runs SET base_sha = ?2 WHERE run_id = ?1",
            params![run_id, sha],
        )
        .map(|_| ())
        .map_err(db_err)
    }

    pub(crate) fn insert_run_note(db: &Connection, n: &RunNoteRow) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT INTO run_notes (at, run_id, stage, session_id, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![n.at, n.run_id, n.stage, n.session_id, n.body],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub(crate) fn put_product_pin(
        db: &Connection,
        pin: &ProductPinRow,
    ) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT OR REPLACE INTO product_pins (product_id, pinned_sha, updated_at, updated_by_run) VALUES (?1, ?2, ?3, ?4)",
                params![pin.product_id, pin.pinned_sha, pin.updated_at, pin.updated_by_run],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub(crate) fn insert_telemetry_event(
        db: &Connection,
        e: &TelemetryEventRow,
    ) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT INTO telemetry_events (at, session_id, run_id, span, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![e.at, e.session_id, e.run_id, e.span, e.payload],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Set an integer in `meta` (free-form keys, e.g. export progress).
    pub(crate) fn set_meta(db: &Connection, key: &str, value: i64) -> Result<(), WorkspaceError> {
        db
            .execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub(crate) fn insert_document(
        db: &Connection,
        doc: &DocumentRow,
    ) -> Result<(), WorkspaceError> {
        db.execute(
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

    pub(crate) fn list_issues(db: &Connection) -> Result<Vec<IssueRow>, WorkspaceError> {
        query_issues(db, "ORDER BY key", [])
    }

    pub(crate) fn get_issue(
        db: &Connection,
        key: &str,
    ) -> Result<Option<IssueRow>, WorkspaceError> {
        Ok(query_issues(db, "WHERE key = ?1", [key])?
            .into_iter()
            .next())
    }

    /// Topics with their members, oldest first.
    pub(crate) fn list_topics(db: &Connection) -> Result<Vec<Topic>, WorkspaceError> {
        let mut stmt = db
            .prepare(
                "SELECT id, title, description, created_at, closed, branch, base_sha,
                        machine, machine_name, path
                 FROM topics ORDER BY created_at, id",
            )
            .map_err(db_err)?;
        let rows = stmt.query_map([], |row| {
            let (machine, machine_name, path): (Option<_>, Option<_>, Option<_>) =
                (row.get(7)?, row.get(8)?, row.get(9)?);
            let place = match (machine, machine_name, path) {
                (Some(machine), Some(machine_name), Some(path)) => Some(Place {
                    machine,
                    machine_name,
                    path,
                }),
                _ => None,
            };
            Ok(Topic {
                id: row.get(0)?,
                title: row.get(1)?,
                description: row.get(2)?,
                created_at: row.get(3)?,
                closed: row.get(4)?,
                members: Vec::new(),
                branch: row.get(5)?,
                base_sha: row.get(6)?,
                place,
            })
        });
        let mut topics: Vec<Topic> = rows
            .and_then(Iterator::collect::<Result<_, _>>)
            .map_err(db_err)?;
        let mut stmt = db
            .prepare(
                "SELECT topic_id, issue_key, alone, awaiting, returned
                 FROM topic_members ORDER BY topic_id, sort_order",
            )
            .map_err(db_err)?;
        let members: Vec<(String, String, bool, Option<String>, String)> = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .and_then(Iterator::collect::<Result<_, _>>)
            .map_err(db_err)?;
        for (topic, issue, alone, awaiting, returned) in members {
            let Some(topic) = topics.iter_mut().find(|t| t.id == topic) else {
                continue;
            };
            topic.members.push(Member {
                issue,
                alone,
                awaiting: awaiting
                    .map(|a| serde_json::from_str(&a))
                    .transpose()
                    .map_err(json_err)?,
                returned: serde_json::from_str(&returned).map_err(json_err)?,
            });
        }
        Ok(topics)
    }

    /// Write a topic and its members as they are now.
    pub(crate) fn put_topic(db: &Connection, t: &Topic) -> Result<(), WorkspaceError> {
        let place = t.place.as_ref();
        db.execute(
            "INSERT OR REPLACE INTO topics
                 (id, title, description, created_at, closed, branch, base_sha,
                  machine, machine_name, path)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                t.id,
                t.title,
                t.description,
                t.created_at,
                t.closed,
                t.branch,
                t.base_sha,
                place.map(|p| &p.machine),
                place.map(|p| &p.machine_name),
                place.map(|p| &p.path),
            ],
        )
        .map_err(db_err)?;
        db.execute("DELETE FROM topic_members WHERE topic_id = ?1", [&t.id])
            .map_err(db_err)?;
        for (n, m) in t.members.iter().enumerate() {
            let awaiting = m.awaiting.as_ref().map(serde_json::to_string);
            db.execute(
                "INSERT INTO topic_members
                     (topic_id, sort_order, issue_key, alone, awaiting, returned)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    t.id,
                    n as i64,
                    m.issue,
                    m.alone,
                    awaiting.transpose().map_err(json_err)?,
                    serde_json::to_string(&m.returned).map_err(json_err)?,
                ],
            )
            .map_err(db_err)?;
        }
        Ok(())
    }

    pub(crate) fn list_issue_dependencies(
        db: &Connection,
    ) -> Result<Vec<IssueDependencies>, WorkspaceError> {
        let mut stmt = db
            .prepare(
                "SELECT issue_key, depends_on FROM issue_dependencies
                 ORDER BY issue_key, sort_order",
            )
            .map_err(db_err)?;
        let rows: Vec<(String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .and_then(Iterator::collect::<Result<_, _>>)
            .map_err(db_err)?;
        let mut out: Vec<IssueDependencies> = Vec::new();
        for (issue, on) in rows {
            match out.last_mut().filter(|d| d.issue == issue) {
                Some(d) => d.on.push(on),
                None => out.push(IssueDependencies {
                    issue,
                    on: vec![on],
                }),
            }
        }
        Ok(out)
    }

    /// Replace what one issue waits for.
    pub(crate) fn put_issue_dependencies(
        db: &Connection,
        d: &IssueDependencies,
    ) -> Result<(), WorkspaceError> {
        db.execute(
            "DELETE FROM issue_dependencies WHERE issue_key = ?1",
            [&d.issue],
        )
        .map_err(db_err)?;
        for (n, on) in d.on.iter().enumerate() {
            db.execute(
                "INSERT INTO issue_dependencies (issue_key, sort_order, depends_on)
                 VALUES (?1, ?2, ?3)",
                params![d.issue, n as i64, on],
            )
            .map_err(db_err)?;
        }
        Ok(())
    }

    pub(crate) fn list_issue_tasks(
        db: &Connection,
        issue_key: &str,
    ) -> Result<Vec<IssueTaskLink>, WorkspaceError> {
        query_issue_tasks(db, "WHERE issue_key = ?1", [issue_key])
    }

    /// The task links of every issue.
    pub(crate) fn all_issue_tasks(db: &Connection) -> Result<Vec<IssueTaskLink>, WorkspaceError> {
        query_issue_tasks(db, "", [])
    }

    fn query_issue_tasks(
        db: &Connection,
        filter: &str,
        params: impl rusqlite::Params,
    ) -> Result<Vec<IssueTaskLink>, WorkspaceError> {
        let mut stmt = db
            .prepare(&format!(
                "SELECT issue_key, sort_order, role, task_id, proposed_title, journey_stage, source
                 FROM issue_tasks {filter} ORDER BY issue_key, sort_order"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params, |row| {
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

    pub(crate) fn list_runs(db: &Connection) -> Result<Vec<RunRow>, WorkspaceError> {
        query_runs(db, "ORDER BY run_id", [])
    }

    pub(crate) fn runs_for_issue(
        db: &Connection,
        issue_key: &str,
    ) -> Result<Vec<RunRow>, WorkspaceError> {
        query_runs(db, "WHERE issue_key = ?1 ORDER BY run_id", [issue_key])
    }

    pub(crate) fn get_run(db: &Connection, run_id: &str) -> Result<Option<RunRow>, WorkspaceError> {
        Ok(query_runs(db, "WHERE run_id = ?1", [run_id])?
            .into_iter()
            .next())
    }

    pub(crate) fn get_run_state(
        db: &Connection,
        run_id: &str,
    ) -> Result<Option<RunStateRow>, WorkspaceError> {
        let head = db
            .query_row(
                "SELECT run_status, current_stage_index, total_stages, head_sha FROM runs WHERE run_id = ?1",
                [run_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(db_err)?;
        let Some((run_status, current_stage_index, total_stages, head_sha)) = head else {
            return Ok(None);
        };
        let mut stmt = db
            .prepare(
                "SELECT name, status, requires_approval, approved_at, completed_at, head_sha, doc_ids
                 FROM stages WHERE run_id = ?1 ORDER BY idx",
            )
            .map_err(db_err)?;
        let stages = stmt
            .query_map([run_id], |row| {
                let doc_ids: String = row.get(6)?;
                Ok(StageRow {
                    name: row.get(0)?,
                    status: row.get(1)?,
                    requires_approval: row.get::<_, i64>(2)? != 0,
                    approved_at: row.get(3)?,
                    completed_at: row.get(4)?,
                    head_sha: row.get(5)?,
                    doc_ids: doc_ids
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                })
            })
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        Ok(Some(RunStateRow {
            run_status,
            current_stage_index,
            total_stages,
            head_sha,
            stages,
        }))
    }

    /// Documents whose artifact path starts with `path_prefix` (all when empty).
    pub(crate) fn list_documents(
        db: &Connection,
        path_prefix: &str,
    ) -> Result<Vec<DocumentRow>, WorkspaceError> {
        query_documents(
            db,
            "WHERE substr(file_path, 1, length(?1)) = ?1 ORDER BY id",
            [path_prefix],
        )
    }

    pub(crate) fn get_session(
        db: &Connection,
        id: &str,
    ) -> Result<Option<SessionRow>, WorkspaceError> {
        Ok(query_sessions(db, "WHERE id = ?1", [id])?
            .into_iter()
            .next())
    }

    /// Sessions that have not ended, oldest first.
    pub(crate) fn open_sessions(db: &Connection) -> Result<Vec<SessionRow>, WorkspaceError> {
        query_sessions(db, "WHERE ended_at IS NULL ORDER BY started_at, id", [])
    }

    /// The live claim on `(run_id, stage)` at `now`: unreleased and not expired
    /// (an expired claim counts as no claim, CollabI3).
    pub(crate) fn live_claim(
        db: &Connection,
        run_id: &str,
        stage: &str,
        now: &str,
    ) -> Result<Option<ClaimRow>, WorkspaceError> {
        Ok(query_claims(
            db,
            "WHERE run_id = ?1 AND stage = ?2 AND released_at IS NULL AND expires_at > ?3 ORDER BY claimed_at DESC",
            [run_id, stage, now],
        )?
        .into_iter()
        .next())
    }

    /// The newest unreleased claim on a stage whose lease has run out.
    pub(crate) fn expired_claim(
        db: &Connection,
        run_id: &str,
        stage: &str,
        now: &str,
    ) -> Result<Option<ClaimRow>, WorkspaceError> {
        Ok(query_claims(
            db,
            "WHERE run_id = ?1 AND stage = ?2 AND released_at IS NULL AND expires_at <= ?3 ORDER BY claimed_at DESC",
            [run_id, stage, now],
        )?
        .into_iter()
        .next())
    }

    /// Live claims of every run, for the session overview.
    pub(crate) fn live_claims(db: &Connection, now: &str) -> Result<Vec<ClaimRow>, WorkspaceError> {
        query_claims(
            db,
            "WHERE released_at IS NULL AND expires_at > ?1 ORDER BY claimed_at",
            [now],
        )
    }

    pub(crate) fn get_product_pin(
        db: &Connection,
        product_id: &str,
    ) -> Result<Option<ProductPinRow>, WorkspaceError> {
        db
            .query_row(
                "SELECT product_id, pinned_sha, updated_at, updated_by_run FROM product_pins WHERE product_id = ?1",
                [product_id],
                |row| {
                    Ok(ProductPinRow {
                        product_id: row.get(0)?,
                        pinned_sha: row.get(1)?,
                        updated_at: row.get(2)?,
                        updated_by_run: row.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    pub(crate) fn telemetry_events(
        db: &Connection,
        run_id: &str,
    ) -> Result<Vec<TelemetryEventRow>, WorkspaceError> {
        let mut stmt = db
            .prepare(
                "SELECT id, at, session_id, run_id, span, payload FROM telemetry_events WHERE run_id = ?1 ORDER BY id",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([run_id], |row| {
                Ok(TelemetryEventRow {
                    id: row.get(0)?,
                    at: row.get(1)?,
                    session_id: row.get(2)?,
                    run_id: row.get(3)?,
                    span: row.get(4)?,
                    payload: row.get(5)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    /// Runs with telemetry, most recent activity first.
    pub(crate) fn telemetry_run_ids(
        db: &Connection,
        limit: usize,
    ) -> Result<Vec<String>, WorkspaceError> {
        let mut stmt = db
            .prepare(
                "SELECT run_id FROM telemetry_events GROUP BY run_id ORDER BY MAX(id) DESC LIMIT ?1",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([limit as i64], |row| row.get(0))
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    /// The latest `limit` notes of a run (of one stage when given), newest last.
    pub(crate) fn run_notes(
        db: &Connection,
        run_id: &str,
        stage: Option<&str>,
        limit: usize,
    ) -> Result<Vec<RunNoteRow>, WorkspaceError> {
        let mut stmt = db
            .prepare(
                "SELECT id, at, run_id, stage, session_id, body FROM run_notes
                 WHERE run_id = ?1 AND (?2 IS NULL OR stage = ?2) ORDER BY id DESC LIMIT ?3",
            )
            .map_err(db_err)?;
        let mut rows: Vec<RunNoteRow> = stmt
            .query_map(params![run_id, stage, limit as i64], |row| {
                Ok(RunNoteRow {
                    id: row.get(0)?,
                    at: row.get(1)?,
                    run_id: row.get(2)?,
                    stage: row.get(3)?,
                    session_id: row.get(4)?,
                    body: row.get(5)?,
                })
            })
            .map_err(db_err)?
            .collect::<Result<_, _>>()
            .map_err(db_err)?;
        rows.reverse();
        Ok(rows)
    }

    /// Activity entries, newest first, optionally of one run or issue.
    pub(crate) fn activity(
        db: &Connection,
        run_id: Option<&str>,
        issue_key: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ActivityRow>, WorkspaceError> {
        let mut stmt = db
            .prepare(
                "SELECT id, at, actor, issue_key, run_id, stage, action, payload FROM activity
                 WHERE (?1 IS NULL OR run_id = ?1) AND (?2 IS NULL OR issue_key = ?2)
                 ORDER BY id DESC LIMIT ?3",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map(params![run_id, issue_key, limit as i64], |row| {
                Ok(ActivityRow {
                    id: row.get(0)?,
                    at: row.get(1)?,
                    actor: row.get(2)?,
                    issue_key: row.get(3)?,
                    run_id: row.get(4)?,
                    stage: row.get(5)?,
                    action: row.get(6)?,
                    payload: row.get(7)?,
                })
            })
            .map_err(db_err)?;
        rows.collect::<Result<_, _>>().map_err(db_err)
    }

    pub(crate) fn get_meta(db: &Connection, key: &str) -> Result<Option<i64>, WorkspaceError> {
        db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| {
            row.get(0)
        })
        .optional()
        .map_err(db_err)
    }

    /// Every run with its state and every document row, in one read (lets a
    /// remote client answer run/document lookups without a round trip each).
    pub(crate) fn run_snapshot(db: &Connection) -> Result<crate::ops::RunSnapshot, WorkspaceError> {
        let runs = list_runs(db)?;
        let mut states = Vec::with_capacity(runs.len());
        for r in &runs {
            if let Some(st) = get_run_state(db, &r.run_id)? {
                states.push((r.run_id.clone(), st));
            }
        }
        Ok(crate::ops::RunSnapshot {
            runs,
            states,
            documents: list_documents(db, "")?,
        })
    }
    pub(crate) fn get_document(
        db: &Connection,
        id: &str,
    ) -> Result<Option<DocumentRow>, WorkspaceError> {
        Ok(query_documents(db, "WHERE id = ?1", [id])?
            .into_iter()
            .next())
    }
}

fn query_issues<P: rusqlite::Params>(
    conn: &Connection,
    tail: &str,
    p: P,
) -> Result<Vec<IssueRow>, WorkspaceError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT key, issue_type, priority, status, title, product_id, spec_id, pipeline, description, scope FROM issues {tail}"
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
                scope: row
                    .get::<_, String>(9)?
                    .lines()
                    .filter(|l| !l.is_empty())
                    .map(str::to_string)
                    .collect(),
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
            "SELECT run_id, issue_key, pipeline_name, spec_id, spec_locked, base_sha, branch, worktree_path, created_at FROM runs {tail}"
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
                base_sha: row.get(5)?,
                branch: row.get(6)?,
                worktree_path: row.get(7)?,
                created_at: row.get(8)?,
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<_, _>>().map_err(db_err)
}

fn query_sessions<P: rusqlite::Params>(
    conn: &Connection,
    tail: &str,
    p: P,
) -> Result<Vec<SessionRow>, WorkspaceError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, label, owner, pid, host, started_at, last_seen_at, ended_at FROM sessions {tail}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(p, |row| {
            Ok(SessionRow {
                id: row.get(0)?,
                label: row.get(1)?,
                owner: row.get(2)?,
                pid: row.get(3)?,
                host: row.get(4)?,
                started_at: row.get(5)?,
                last_seen_at: row.get(6)?,
                ended_at: row.get(7)?,
            })
        })
        .map_err(db_err)?;
    rows.collect::<Result<_, _>>().map_err(db_err)
}

fn query_claims<P: rusqlite::Params>(
    conn: &Connection,
    tail: &str,
    p: P,
) -> Result<Vec<ClaimRow>, WorkspaceError> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT id, run_id, stage, session_id, claimed_at, expires_at, released_at FROM stage_claims {tail}"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(p, |row| {
            Ok(ClaimRow {
                id: row.get(0)?,
                run_id: row.get(1)?,
                stage: row.get(2)?,
                session_id: row.get(3)?,
                claimed_at: row.get(4)?,
                expires_at: row.get(5)?,
                released_at: row.get(6)?,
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

fn json_err(e: serde_json::Error) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

fn db_err(e: rusqlite::Error) -> WorkspaceError {
    WorkspaceError::Io(format!("sqlite: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StateRead, StateWrite};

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
            scope: vec![],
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

    #[test]
    fn run_state_round_trips_and_replaces_stages() {
        let dir = tempdir();
        let mut db = SqliteStateDb::open(&dir.join("state.db")).unwrap();
        let run = RunRow {
            run_id: "01RUN".into(),
            issue_key: "PROJ-1".into(),
            pipeline_name: "p".into(),
            spec_id: "p".into(),
            spec_locked: true,
            base_sha: "abc".into(),
            branch: None,
            worktree_path: None,
            created_at: "2026-12-01T00:00:00Z".into(),
        };
        let stage = |name: &str, status: &str| StageRow {
            name: name.into(),
            status: status.into(),
            requires_approval: false,
            approved_at: 0,
            completed_at: None,
            head_sha: None,
            doc_ids: vec![],
        };
        let mut state = RunStateRow {
            run_status: "run_in_progress".into(),
            current_stage_index: 0,
            total_stages: 2,
            head_sha: String::new(),
            stages: vec![stage("a", "stage_in_progress"), stage("b", "stage_pending")],
        };
        db.write(|tx| tx.insert_run(&run, &state)).unwrap();
        assert_eq!(db.get_run_state("01RUN").unwrap().unwrap(), state);
        assert_eq!(db.get_run("01RUN").unwrap().unwrap(), run);

        state.current_stage_index = 1;
        state.head_sha = "def".into();
        state.stages[0].status = "stage_completed".into();
        state.stages[0].completed_at = Some("2026-12-01T01:00:00Z".into());
        state.stages[0].head_sha = Some("def".into());
        state.stages[0].doc_ids = vec!["doc-1".into(), "doc-2".into()];
        db.write(|tx| tx.put_run_state("01RUN", &state)).unwrap();
        assert_eq!(db.get_run_state("01RUN").unwrap().unwrap(), state);
        assert!(db.get_run_state("missing").unwrap().is_none());
        assert!(db.write(|tx| tx.put_run_state("missing", &state)).is_err());
    }

    fn tempdir() -> std::path::PathBuf {
        crate::test_dirs::unique_dir("sqlite")
    }
}
