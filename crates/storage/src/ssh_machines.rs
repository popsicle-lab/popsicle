//! Machines looked at over SSH (PDR-037): `$POPSICLE_HOME/ssh-machines.db`.
//!
//! Which alias stands for which machine, and what it said last. It is a file of
//! its own, so that nothing in it can be taken for a machine or a job of the
//! registry (`machines.db`): what is here is only ever shown. It stays on this
//! computer and is readable by its owner only.

use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};

use crate::WorkspaceError;

pub const SSH_MACHINES_FILE: &str = "ssh-machines.db";

const FORMAT_VERSION: i64 = 1;
const SCHEMA: &str = "
CREATE TABLE ssh_machines (
    alias      TEXT PRIMARY KEY,
    host       TEXT NOT NULL UNIQUE,
    machine_id TEXT NOT NULL,
    added_at   INTEGER NOT NULL,
    asked_at   INTEGER NOT NULL,
    problem    TEXT,
    seen_at    INTEGER NOT NULL,
    snapshot   TEXT NOT NULL
);
";

/// Who answers at an alias: the physical machine, and its record there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// Digest that recognizes the machine; see [`crate::machines::view_key`].
    pub host: String,
    pub machine_id: String,
}

/// A machine looked at over SSH. Times are Unix milliseconds of this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshMachine {
    /// The alias of the user's SSH configuration; names it here.
    pub alias: String,
    /// Who the user took it to be.
    pub identity: Identity,
    pub added_at: i64,
    /// When it was asked last, whatever came of it.
    pub asked_at: i64,
    /// Why there was no answer then, as JSON.
    pub problem: Option<String>,
    /// When it was asked for `snapshot`, the last one that arrived, as JSON.
    pub seen_at: i64,
    pub snapshot: String,
}

fn db_err(e: rusqlite::Error) -> WorkspaceError {
    WorkspaceError::Io(format!("{SSH_MACHINES_FILE}: {e}"))
}

fn row(r: &Row) -> rusqlite::Result<SshMachine> {
    Ok(SshMachine {
        alias: r.get("alias")?,
        identity: Identity {
            host: r.get("host")?,
            machine_id: r.get("machine_id")?,
        },
        added_at: r.get("added_at")?,
        asked_at: r.get("asked_at")?,
        problem: r.get("problem")?,
        seen_at: r.get("seen_at")?,
        snapshot: r.get("snapshot")?,
    })
}

/// The SSH machines of one `$POPSICLE_HOME`.
pub struct SshMachines {
    conn: Connection,
}

impl SshMachines {
    /// Open the file, creating it when missing.
    pub fn open(home: &Path) -> Result<Self, WorkspaceError> {
        std::fs::create_dir_all(home).map_err(|e| WorkspaceError::Io(e.to_string()))?;
        let path = home.join(SSH_MACHINES_FILE);
        private(&path).map_err(|e| WorkspaceError::Io(format!("{SSH_MACHINES_FILE}: {e}")))?;
        let mut conn = Connection::open(&path).map_err(db_err)?;
        conn.busy_timeout(Duration::from_secs(5)).map_err(db_err)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let version: i64 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_err)?;
        if version > FORMAT_VERSION {
            return Err(WorkspaceError::InvalidState(format!(
                "ssh-machines:{} has format {version}, this popsicle supports {FORMAT_VERSION}; upgrade popsicle",
                path.display()
            )));
        }
        if version < FORMAT_VERSION {
            tx.execute_batch(SCHEMA).map_err(db_err)?;
            tx.pragma_update(None, "user_version", FORMAT_VERSION)
                .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(Self { conn })
    }

    /// Open it if a machine was ever added here. One that cannot be written is
    /// opened for reading: what was seen can still be shown.
    pub fn open_existing(home: &Path) -> Result<Option<Self>, WorkspaceError> {
        let path = home.join(SSH_MACHINES_FILE);
        if !path.is_file() {
            return Ok(None);
        }
        match Self::open(home) {
            Err(WorkspaceError::Io(_)) => {
                let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
                let conn = Connection::open_with_flags(&path, flags).map_err(db_err)?;
                Ok(Some(Self { conn }))
            }
            opened => opened.map(Some),
        }
    }

    /// Every machine by alias.
    pub fn list(&self) -> Result<Vec<SshMachine>, WorkspaceError> {
        let mut stmt = self
            .conn
            .prepare("SELECT * FROM ssh_machines ORDER BY alias")
            .map_err(db_err)?;
        let all = stmt
            .query_map([], row)
            .and_then(Iterator::collect::<Result<Vec<_>, _>>)
            .map_err(db_err)?;
        Ok(all)
    }

    pub fn get(&self, alias: &str) -> Result<Option<SshMachine>, WorkspaceError> {
        self.one("alias", alias)
    }

    /// The machine with this `host` digest, under whatever alias.
    pub fn of_host(&self, host: &str) -> Result<Option<SshMachine>, WorkspaceError> {
        self.one("host", host)
    }

    fn one(&self, column: &str, value: &str) -> Result<Option<SshMachine>, WorkspaceError> {
        self.conn
            .query_row(
                &format!("SELECT * FROM ssh_machines WHERE {column} = ?1"),
                [value],
                row,
            )
            .optional()
            .map_err(db_err)
    }

    /// Add `machine` unless its alias or the machine itself is here already.
    pub fn add(&self, machine: &SshMachine) -> Result<bool, WorkspaceError> {
        let m = machine;
        self.conn
            .execute(
                "INSERT INTO ssh_machines (alias, host, machine_id, added_at, asked_at, problem, seen_at, snapshot)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) ON CONFLICT DO NOTHING",
                params![
                    m.alias,
                    m.identity.host,
                    m.identity.machine_id,
                    m.added_at,
                    m.asked_at,
                    m.problem,
                    m.seen_at,
                    m.snapshot
                ],
            )
            .map(|n| n == 1)
            .map_err(db_err)
    }

    /// Keep what `alias` said when asked at `at`. `false`, and nothing changes,
    /// when it is not `who` any more or was asked again since.
    pub fn saw(
        &self,
        alias: &str,
        who: &Identity,
        snapshot: &str,
        at: i64,
    ) -> Result<bool, WorkspaceError> {
        self.conn
            .execute(
                "UPDATE ssh_machines SET asked_at = ?4, seen_at = ?4, problem = NULL, snapshot = ?5
                 WHERE alias = ?1 AND host = ?2 AND machine_id = ?3 AND asked_at <= ?4",
                params![alias, who.host, who.machine_id, at, snapshot],
            )
            .map(|n| n == 1)
            .map_err(db_err)
    }

    /// Keep why `alias` did not answer when asked at `at`. What it said before
    /// stays, with its time.
    pub fn missed(
        &self,
        alias: &str,
        who: &Identity,
        problem: &str,
        at: i64,
    ) -> Result<bool, WorkspaceError> {
        self.conn
            .execute(
                "UPDATE ssh_machines SET asked_at = ?4, problem = ?5
                 WHERE alias = ?1 AND host = ?2 AND machine_id = ?3 AND asked_at <= ?4",
                params![alias, who.host, who.machine_id, at, problem],
            )
            .map(|n| n == 1)
            .map_err(db_err)
    }

    /// `alias` stands for `who` from now on. `false` when it was asked again
    /// since, or that machine is here under another alias.
    pub fn rebind(
        &self,
        alias: &str,
        who: &Identity,
        snapshot: &str,
        at: i64,
    ) -> Result<bool, WorkspaceError> {
        self.conn
            .execute(
                "UPDATE OR IGNORE ssh_machines
                 SET host = ?2, machine_id = ?3, asked_at = ?4, seen_at = ?4, problem = NULL, snapshot = ?5
                 WHERE alias = ?1 AND asked_at <= ?4",
                params![alias, who.host, who.machine_id, at, snapshot],
            )
            .map(|n| n == 1)
            .map_err(db_err)
    }

    /// `false` when there was none.
    pub fn remove(&self, alias: &str) -> Result<bool, WorkspaceError> {
        self.conn
            .execute("DELETE FROM ssh_machines WHERE alias = ?1", [alias])
            .map(|n| n == 1)
            .map_err(db_err)
    }
}

/// Make the file, if missing, readable by its owner only.
fn private(path: &Path) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(n: u32) -> Identity {
        Identity {
            host: format!("h{n}"),
            machine_id: format!("M{n}"),
        }
    }

    fn machine(alias: &str, n: u32) -> SshMachine {
        SshMachine {
            alias: alias.into(),
            identity: who(n),
            added_at: 100,
            asked_at: 100,
            problem: None,
            seen_at: 100,
            snapshot: "first".into(),
        }
    }

    fn store() -> (std::path::PathBuf, SshMachines) {
        let home = crate::test_dirs::unique_dir("ssh-machines");
        let store = SshMachines::open(&home).unwrap();
        (home, store)
    }

    #[test]
    fn one_machine_is_here_once_under_whatever_alias() {
        let (home, s) = store();
        assert!(s.add(&machine("build", 1)).unwrap());
        assert!(!s.add(&machine("build", 2)).unwrap(), "the alias is taken");
        assert!(!s.add(&machine("build-2", 1)).unwrap(), "the same machine");
        assert!(s.add(&machine("lab", 2)).unwrap());
        assert_eq!(s.of_host("h1").unwrap().unwrap().alias, "build");
        assert!(!s.rebind("lab", &who(1), "x", 200).unwrap());
        assert!(s.remove("build").unwrap());
        assert!(!s.remove("build").unwrap());
        assert!(s.rebind("lab", &who(1), "x", 200).unwrap());
        let again = SshMachines::open_existing(&home).unwrap().unwrap();
        assert_eq!(again.list().unwrap().len(), 1);
    }

    #[test]
    fn a_miss_keeps_what_was_seen_and_when() {
        let (_home, s) = store();
        s.add(&machine("build", 1)).unwrap();
        assert!(s.missed("build", &who(1), "why", 200).unwrap());
        let m = s.get("build").unwrap().unwrap();
        assert_eq!((m.seen_at, m.asked_at, &*m.snapshot), (100, 200, "first"));
        assert_eq!(m.problem.as_deref(), Some("why"));
        // An answer to an earlier question comes too late.
        assert!(!s.saw("build", &who(1), "late", 150).unwrap());
        assert!(!s.saw("build", &who(2), "another machine", 300).unwrap());
        assert!(s.saw("build", &who(1), "second", 300).unwrap());
        let m = s.get("build").unwrap().unwrap();
        assert_eq!((m.seen_at, m.problem, &*m.snapshot), (300, None, "second"));
    }

    #[cfg(unix)]
    #[test]
    fn only_its_owner_reads_it_and_it_can_be_read_where_nothing_is_written() {
        use std::os::unix::fs::PermissionsExt;
        let (home, s) = store();
        s.add(&machine("build", 1)).unwrap();
        drop(s);
        let file = home.join(SSH_MACHINES_FILE);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        let set = |p: &Path, m| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
        };
        set(&file, 0o400);
        set(&home, 0o500);
        let read = SshMachines::open_existing(&home).unwrap().unwrap();
        assert_eq!(read.list().unwrap().len(), 1);
        assert!(read.missed("build", &who(1), "why", 200).is_err());
        set(&home, 0o700);
    }

    #[test]
    fn nothing_is_made_for_those_who_never_added_one() {
        let home = crate::test_dirs::unique_dir("no-ssh-machines");
        assert!(SshMachines::open_existing(&home).unwrap().is_none());
        assert_eq!(std::fs::read_dir(&home).unwrap().count(), 0);
    }
}
