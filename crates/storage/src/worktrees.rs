//! Who may write in a worktree popsicle made (PDR-023): one run at a time.
//! Kept in the machine registry, because a directory is on one machine; taking
//! and handing over are one transaction. Reading is nobody's business here.

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;

use crate::machines::{db_err, Registry};
use crate::WorkspaceError;

/// Registry format 4, on top of format 3.
pub(crate) const SCHEMA_4: &str = "
CREATE TABLE worktrees (
    path         TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL,
    topic        TEXT,
    branch       TEXT NOT NULL,
    base_sha     TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    issue_key    TEXT,
    run_id       TEXT,
    since        INTEGER
);
";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Holder {
    pub issue_key: String,
    pub run_id: String,
    pub since: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Worktree {
    pub path: String,
    pub workspace_id: String,
    pub topic: Option<String>,
    pub branch: String,
    pub base_sha: String,
    pub created_at: i64,
    /// The only run that may write there now.
    pub holder: Option<Holder>,
}

/// A worktree popsicle made, to be recorded.
#[derive(Debug, Clone)]
pub struct NewWorktree<'a> {
    pub path: &'a str,
    pub workspace_id: &'a str,
    pub topic: Option<&'a str>,
    pub branch: &'a str,
    pub base_sha: &'a str,
}

fn worktree_row(r: &Row) -> rusqlite::Result<Worktree> {
    let holder = match (r.get("issue_key")?, r.get("run_id")?, r.get("since")?) {
        (Some(issue_key), Some(run_id), Some(since)) => Some(Holder {
            issue_key,
            run_id,
            since,
        }),
        _ => None,
    };
    Ok(Worktree {
        path: r.get("path")?,
        workspace_id: r.get("workspace_id")?,
        topic: r.get("topic")?,
        branch: r.get("branch")?,
        base_sha: r.get("base_sha")?,
        created_at: r.get("created_at")?,
        holder,
    })
}

fn one(db: &Connection, path: &str) -> Result<Option<Worktree>, WorkspaceError> {
    db.query_row("SELECT * FROM worktrees WHERE path = ?1", [path], |r| {
        worktree_row(r)
    })
    .optional()
    .map_err(db_err)
}

impl Registry {
    pub fn worktree(&self, path: &str) -> Result<Option<Worktree>, WorkspaceError> {
        one(&self.conn, path)
    }

    /// Worktrees of one project, or of all, oldest first.
    pub fn worktrees(&self, workspace_id: Option<&str>) -> Result<Vec<Worktree>, WorkspaceError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT * FROM worktrees WHERE ?1 IS NULL OR workspace_id = ?1
                 ORDER BY created_at, path",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([workspace_id], worktree_row)
            .and_then(Iterator::collect::<Result<Vec<_>, _>>);
        rows.map_err(db_err)
    }

    /// Record a worktree just made. A record of a directory that was there
    /// before is replaced.
    pub fn add_worktree(&self, new: &NewWorktree, now: i64) -> Result<(), WorkspaceError> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO worktrees (path, workspace_id, topic, branch, base_sha, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![new.path, new.workspace_id, new.topic, new.branch, new.base_sha, now],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub fn forget_worktree(&self, path: &str) -> Result<(), WorkspaceError> {
        self.conn
            .execute("DELETE FROM worktrees WHERE path = ?1", [path])
            .map(|_| ())
            .map_err(db_err)
    }

    /// Make the run the one that writes at `path`. `may_replace` decides
    /// whether whoever does now has to give way; `Err` names who does not.
    /// `None`: popsicle did not make this directory.
    pub fn take_worktree(
        &mut self,
        path: &str,
        issue_key: &str,
        run_id: &str,
        may_replace: impl FnOnce(&Holder) -> bool,
        now: i64,
    ) -> Result<Option<Result<(), Holder>>, WorkspaceError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let Some(tree) = one(&tx, path)? else {
            return Ok(None);
        };
        match tree.holder {
            Some(h) if h.run_id == run_id => return Ok(Some(Ok(()))),
            Some(h) if !may_replace(&h) => return Ok(Some(Err(h))),
            _ => {}
        }
        tx.execute(
            "UPDATE worktrees SET issue_key = ?2, run_id = ?3, since = ?4 WHERE path = ?1",
            params![path, issue_key, run_id, now],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        Ok(Some(Ok(())))
    }

    /// The run writes nowhere any more; a directory taken over stays taken.
    pub fn release_worktrees(&self, run_id: &str) -> Result<(), WorkspaceError> {
        self.conn
            .execute(
                "UPDATE worktrees SET issue_key = NULL, run_id = NULL, since = NULL WHERE run_id = ?1",
                [run_id],
            )
            .map(|_| ())
            .map_err(db_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::tests::{registry, NOW};

    fn with_tree() -> (std::path::PathBuf, Registry) {
        let (home, r) = registry();
        let new = NewWorktree {
            path: "/w",
            workspace_id: "WA",
            topic: Some("t"),
            branch: "topic/t",
            base_sha: "c0",
        };
        r.add_worktree(&new, NOW).unwrap();
        (home, r)
    }

    fn who(r: &Registry) -> Option<String> {
        r.worktree("/w").unwrap().unwrap().holder.map(|h| h.run_id)
    }

    #[test]
    fn one_run_writes_until_it_gives_way_or_is_done() {
        let (_h, mut r) = with_tree();
        let mut take = |run: &str, replace: bool| {
            r.take_worktree("/w", "A-1", run, |_| replace, NOW)
                .unwrap()
                .unwrap()
        };
        assert!(take("R1", false).is_ok());
        assert!(take("R1", false).is_ok(), "it has it already");
        assert_eq!(take("R2", false).unwrap_err().run_id, "R1");
        assert!(take("R2", true).is_ok());
        assert_eq!(who(&r).as_deref(), Some("R2"));
        // The former one giving up does not take it from the new one.
        r.release_worktrees("R1").unwrap();
        assert_eq!(who(&r).as_deref(), Some("R2"));
        r.release_worktrees("R2").unwrap();
        assert_eq!(who(&r), None);
        let elsewhere = r.take_worktree("/elsewhere", "A-1", "R1", |_| true, NOW);
        assert!(elsewhere.unwrap().is_none());
    }

    #[test]
    fn of_many_that_ask_at_once_one_gets_it() {
        let (home, r) = with_tree();
        drop(r);
        let got: usize = std::thread::scope(|s| {
            let asks: Vec<_> = (0..8)
                .map(|i| {
                    let home = &home;
                    s.spawn(move || {
                        let mut r = Registry::open(home).unwrap();
                        let run = format!("R{i}");
                        let taken = r.take_worktree("/w", "A-1", &run, |_| false, NOW);
                        usize::from(taken.unwrap().unwrap().is_ok())
                    })
                })
                .collect();
            asks.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(got, 1);
    }
}
