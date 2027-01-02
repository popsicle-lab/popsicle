//! The machine registry (ADR-044): `$POPSICLE_HOME/machines.db`.
//!
//! A machine is shared by every project on it, so it lives outside the
//! per-workspace `state.db`. Each machine owns its own record: commands
//! running on it refresh what they observe, and records of other machines are
//! only read. Whether a machine can take work is computed by [`refusals`].

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;

use crate::queue::SCHEMA_3;
use crate::remote::config::host_label;
use crate::remote::sha256_hex;
use crate::resources::{attach, decode_list, Executor, Reservation, SCHEMA_2};
use crate::worktrees::SCHEMA_4;
use crate::WorkspaceError;

pub const REGISTRY_FILE: &str = "machines.db";
/// The identifier of a system that has none of its own.
const KEY_FILE: &str = "machine-key";
/// A machine not heard from for this long is offline, and an observation this
/// old is stale.
pub const CONTACT_TTL_SECS: i64 = 120;

const FORMAT_VERSION: i64 = 4;
const SCHEMA_1: &str = "
CREATE TABLE machines (
    id                TEXT PRIMARY KEY,
    host_key          TEXT NOT NULL UNIQUE,
    name              TEXT NOT NULL,
    os                TEXT NOT NULL,
    arch              TEXT NOT NULL,
    cpus              INTEGER,
    memory_total      INTEGER,
    disk_total        INTEGER,
    registered_at     INTEGER NOT NULL,
    acceptance        TEXT NOT NULL,
    acceptance_reason TEXT,
    acceptance_at     INTEGER NOT NULL,
    last_seen_at      INTEGER NOT NULL,
    observed_at       INTEGER NOT NULL,
    memory_available  INTEGER,
    disk_available    INTEGER
);
CREATE TABLE machine_projects (
    machine_id   TEXT NOT NULL REFERENCES machines(id),
    workspace_id TEXT NOT NULL,
    name         TEXT NOT NULL,
    linked_at    INTEGER NOT NULL,
    PRIMARY KEY (machine_id, workspace_id)
);
";

/// What a machine's owner wants from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Acceptance {
    Accepting,
    /// No new work for now.
    Paused,
    /// No longer in use.
    Retired,
}

impl Acceptance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Accepting => "accepting",
            Self::Paused => "paused",
            Self::Retired => "retired",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Accepting, Self::Paused, Self::Retired]
            .into_iter()
            .find(|a| a.as_str() == s)
    }
}

/// A project allowed to use a machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectLink {
    pub workspace_id: String,
    pub name: String,
    pub linked_at: i64,
}

/// A registered machine. Times are Unix seconds, sizes bytes; `None` is a
/// value the machine could not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub host_key: String,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub cpus: Option<u32>,
    pub memory_total: Option<u64>,
    pub disk_total: Option<u64>,
    pub registered_at: i64,
    pub acceptance: Acceptance,
    pub acceptance_reason: Option<String>,
    pub acceptance_at: i64,
    pub last_seen_at: i64,
    pub observed_at: i64,
    pub memory_available: Option<u64>,
    pub disk_available: Option<u64>,
    pub projects: Vec<ProjectLink>,
    /// How much it runs at once (PDR-019); see [`crate::resources`].
    pub slots: u32,
    pub roles: Vec<String>,
    pub tools: Vec<String>,
    pub executors: Vec<Executor>,
    pub pools: Vec<String>,
    pub reservations: Vec<Reservation>,
}

/// Why a machine cannot take work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    Retired,
    Paused,
    /// Not heard from within [`CONTACT_TTL_SECS`], or heard from in the future.
    Offline,
    /// The asking project is not linked to the machine.
    NotLinked,
}

fn is_recent(at: i64, now: i64) -> bool {
    (now - at).abs() <= CONTACT_TTL_SECS
}

impl Machine {
    pub fn is_online(&self, now: i64) -> bool {
        is_recent(self.last_seen_at, now)
    }

    /// Whether the available memory and disk are too old to rely on.
    pub fn is_stale(&self, now: i64) -> bool {
        !is_recent(self.observed_at, now)
    }

    pub fn is_linked(&self, workspace_id: &str) -> bool {
        self.projects.iter().any(|p| p.workspace_id == workspace_id)
    }
}

/// Every reason `machine` cannot take work from the project `workspace_id`
/// (`None`: from any project linked to it); none means it can.
pub fn refusals(machine: &Machine, workspace_id: Option<&str>, now: i64) -> Vec<Refusal> {
    let acceptance = match machine.acceptance {
        Acceptance::Accepting => None,
        Acceptance::Paused => Some(Refusal::Paused),
        Acceptance::Retired => Some(Refusal::Retired),
    };
    let offline = (!machine.is_online(now)).then_some(Refusal::Offline);
    let not_linked = workspace_id
        .is_some_and(|w| !machine.is_linked(w))
        .then_some(Refusal::NotLinked);
    [acceptance, offline, not_linked]
        .into_iter()
        .flatten()
        .collect()
}

pub(crate) fn db_err(e: rusqlite::Error) -> WorkspaceError {
    WorkspaceError::Io(format!("machine registry: {e}"))
}

/// The registry of one `$POPSICLE_HOME`.
pub struct Registry {
    pub(crate) conn: Connection,
}

impl Registry {
    /// Open the registry, creating it when missing.
    pub fn open(home: &Path) -> Result<Self, WorkspaceError> {
        std::fs::create_dir_all(home).map_err(|e| WorkspaceError::Io(e.to_string()))?;
        let mut conn = Connection::open(home.join(REGISTRY_FILE)).map_err(db_err)?;
        conn.busy_timeout(Duration::from_secs(5)).map_err(db_err)?;
        // Not WAL: switching a new file to WAL fails with "locked", without
        // waiting, when several processes register at once.
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let version: i64 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_err)?;
        if version > FORMAT_VERSION {
            return Err(WorkspaceError::InvalidState(format!(
                "machine-registry:{} has format {version}, this popsicle supports {FORMAT_VERSION}; upgrade popsicle",
                home.join(REGISTRY_FILE).display()
            )));
        }
        for (format, schema) in [(1, SCHEMA_1), (2, SCHEMA_2), (3, SCHEMA_3), (4, SCHEMA_4)] {
            if version < format {
                tx.execute_batch(schema).map_err(db_err)?;
            }
        }
        if version < FORMAT_VERSION {
            tx.pragma_update(None, "user_version", FORMAT_VERSION)
                .map_err(db_err)?;
        }
        tx.commit().map_err(db_err)?;
        Ok(Self { conn })
    }

    /// Open the registry if any machine was ever registered here.
    pub fn open_existing(home: &Path) -> Result<Option<Self>, WorkspaceError> {
        if home.join(REGISTRY_FILE).is_file() {
            Self::open(home).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Open the registry to read from it only: nothing is created, upgraded or
    /// refreshed, so it also works where nothing can be written (PDR-037).
    pub fn open_read_only(home: &Path) -> Result<Option<Self>, WorkspaceError> {
        let file = home.join(REGISTRY_FILE);
        // Asked this way, a directory that may not be read is an error.
        if !file
            .try_exists()
            .map_err(|e| WorkspaceError::Io(e.to_string()))?
        {
            return Ok(None);
        }
        let conn =
            Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(db_err)?;
        conn.busy_timeout(Duration::from_secs(2)).map_err(db_err)?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(db_err)?;
        if version != FORMAT_VERSION {
            return Err(WorkspaceError::InvalidState(format!(
                "machine-registry:it has format {version}, this popsicle reads {FORMAT_VERSION}"
            )));
        }
        Ok(Some(Self { conn }))
    }

    /// Register `host`: refresh its record, or create one with id `new_id`.
    /// An existing record keeps its id, links and management state, and its
    /// name unless `name` is given.
    pub fn register(
        &mut self,
        host: &Host,
        name: Option<&str>,
        new_id: &str,
        now: i64,
    ) -> Result<Machine, WorkspaceError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        tx.execute(
            "INSERT INTO machines (id, host_key, name, os, arch, registered_at, acceptance, acceptance_at, last_seen_at, observed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'accepting', ?6, ?6, ?6)
             ON CONFLICT(host_key) DO NOTHING",
            params![new_id, host.key, name.unwrap_or(&host.label), host.os, host.arch, now],
        )
        .map_err(db_err)?;
        // A new record gets the executor popsicle starts work on.
        tx.execute(
            "INSERT INTO executors SELECT id, 'local', 'local' FROM machines WHERE id = ?1",
            [new_id],
        )
        .map_err(db_err)?;
        tx.execute(
            "UPDATE machines SET name = COALESCE(?2, name), os = ?3, arch = ?4, cpus = ?5, memory_total = ?6, disk_total = ?7
             WHERE host_key = ?1",
            params![
                host.key,
                name,
                host.os,
                host.arch,
                host.cpus,
                host.memory_total.map(|v| v as i64),
                host.disk_total.map(|v| v as i64),
            ],
        )
        .map_err(db_err)?;
        tx.commit().map_err(db_err)?;
        self.observe(host, now)?;
        self.of_host(&host.key)?
            .ok_or_else(|| WorkspaceError::Io("machine registry: record vanished".into()))
    }

    /// Record that `host` is here now and what it has available. Does nothing
    /// when `host` is not registered.
    pub fn observe(&self, host: &Host, now: i64) -> Result<(), WorkspaceError> {
        self.conn
            .execute(
                "UPDATE machines SET last_seen_at = ?2, observed_at = ?2, memory_available = ?3, disk_available = ?4
                 WHERE host_key = ?1",
                params![
                    host.key,
                    now,
                    host.memory_available.map(|v| v as i64),
                    host.disk_available.map(|v| v as i64),
                ],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    /// Every machine, oldest registration first.
    pub fn list(&self) -> Result<Vec<Machine>, WorkspaceError> {
        load(&self.conn)
    }

    pub fn of_host(&self, host_key: &str) -> Result<Option<Machine>, WorkspaceError> {
        self.conn
            .query_row(
                "SELECT * FROM machines WHERE host_key = ?1",
                [host_key],
                machine_row,
            )
            .optional()
            .map_err(db_err)?
            .map(|m| with_details(&self.conn, m))
            .transpose()
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), WorkspaceError> {
        self.update_one(
            id,
            "UPDATE machines SET name = ?2 WHERE id = ?1",
            params![id, name],
        )
    }

    /// Change the management state. A retired machine cannot be paused: that
    /// would turn "no longer used" into "back later".
    pub fn set_acceptance(
        &self,
        id: &str,
        acceptance: Acceptance,
        reason: Option<&str>,
        now: i64,
    ) -> Result<(), WorkspaceError> {
        let changed = self
            .conn
            .execute(
                "UPDATE machines SET acceptance = ?2, acceptance_reason = ?3, acceptance_at = ?4
                 WHERE id = ?1 AND NOT (acceptance = 'retired' AND ?2 = 'paused')",
                params![id, acceptance.as_str(), reason, now],
            )
            .map_err(db_err)?;
        if changed == 1 {
            return Ok(());
        }
        let exists = self
            .conn
            .query_row("SELECT 1 FROM machines WHERE id = ?1", [id], |_| Ok(()))
            .optional()
            .map_err(db_err)?;
        Err(match exists {
            Some(()) => WorkspaceError::InvalidState(format!("machine-retired:{id}")),
            None => WorkspaceError::NotFound(format!("machine {id}")),
        })
    }

    /// Allow a project to use the machine; linking again refreshes its name.
    pub fn link(
        &self,
        id: &str,
        workspace_id: &str,
        name: &str,
        now: i64,
    ) -> Result<(), WorkspaceError> {
        self.update_one(
            id,
            "INSERT INTO machine_projects (machine_id, workspace_id, name, linked_at)
             SELECT id, ?2, ?3, ?4 FROM machines WHERE id = ?1
             ON CONFLICT(machine_id, workspace_id) DO UPDATE SET name = excluded.name",
            params![id, workspace_id, name, now],
        )
    }

    /// Withdraw a project's use of the machine; `false` when it had none.
    pub fn unlink(&self, id: &str, workspace_id: &str) -> Result<bool, WorkspaceError> {
        self.conn
            .execute(
                "DELETE FROM machine_projects WHERE machine_id = ?1 AND workspace_id = ?2",
                params![id, workspace_id],
            )
            .map(|n| n > 0)
            .map_err(db_err)
    }

    /// Withdraw a project's use of every machine (its state was purged).
    pub fn forget_project(&self, workspace_id: &str) -> Result<(), WorkspaceError> {
        self.conn
            .execute(
                "DELETE FROM machine_projects WHERE workspace_id = ?1",
                [workspace_id],
            )
            .map(|_| ())
            .map_err(db_err)
    }

    pub(crate) fn update_one(
        &self,
        id: &str,
        sql: &str,
        params: impl rusqlite::Params,
    ) -> Result<(), WorkspaceError> {
        match self.conn.execute(sql, params).map_err(db_err)? {
            0 => Err(WorkspaceError::NotFound(format!("machine {id}"))),
            _ => Ok(()),
        }
    }
}

/// Every machine with its links, executors, pools and reservations, oldest
/// registration first.
pub(crate) fn load(db: &Connection) -> Result<Vec<Machine>, WorkspaceError> {
    let mut stmt = db
        .prepare("SELECT * FROM machines ORDER BY registered_at, id")
        .map_err(db_err)?;
    let machines = stmt
        .query_map([], machine_row)
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(db_err)?;
    machines.into_iter().map(|m| with_details(db, m)).collect()
}

fn with_details(db: &Connection, mut machine: Machine) -> Result<Machine, WorkspaceError> {
    let mut stmt = db
        .prepare(
            "SELECT workspace_id, name, linked_at FROM machine_projects
             WHERE machine_id = ?1 ORDER BY linked_at, workspace_id",
        )
        .map_err(db_err)?;
    machine.projects = stmt
        .query_map([&machine.id], |r| {
            Ok(ProjectLink {
                workspace_id: r.get(0)?,
                name: r.get(1)?,
                linked_at: r.get(2)?,
            })
        })
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(db_err)?;
    attach(db, &mut machine)?;
    Ok(machine)
}

fn machine_row(r: &Row) -> rusqlite::Result<Machine> {
    let bytes = |column: &str| -> rusqlite::Result<Option<u64>> {
        Ok(r.get::<_, Option<i64>>(column)?.map(|v| v as u64))
    };
    let acceptance: String = r.get("acceptance")?;
    Ok(Machine {
        id: r.get("id")?,
        host_key: r.get("host_key")?,
        name: r.get("name")?,
        os: r.get("os")?,
        arch: r.get("arch")?,
        cpus: r.get("cpus")?,
        memory_total: bytes("memory_total")?,
        disk_total: bytes("disk_total")?,
        registered_at: r.get("registered_at")?,
        // An unreadable state must not count as accepting.
        acceptance: Acceptance::parse(&acceptance).unwrap_or(Acceptance::Retired),
        acceptance_reason: r.get("acceptance_reason")?,
        acceptance_at: r.get("acceptance_at")?,
        last_seen_at: r.get("last_seen_at")?,
        observed_at: r.get("observed_at")?,
        memory_available: bytes("memory_available")?,
        disk_available: bytes("disk_available")?,
        projects: Vec::new(),
        slots: r.get("slots")?,
        roles: decode_list(&r.get::<_, String>("roles")?),
        tools: decode_list(&r.get::<_, String>("tools")?),
        executors: Vec::new(),
        pools: Vec::new(),
        reservations: Vec::new(),
    })
}

/// The physical machine this process runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    /// Digest of the system's machine identifier; recognizes the machine again.
    pub key: String,
    /// Default display name.
    pub label: String,
    pub os: String,
    pub arch: String,
    pub cpus: Option<u32>,
    pub memory_total: Option<u64>,
    pub memory_available: Option<u64>,
    /// Of the volume that holds `$POPSICLE_HOME`.
    pub disk_total: Option<u64>,
    pub disk_available: Option<u64>,
}

impl Host {
    pub fn current(home: &Path) -> Result<Self, WorkspaceError> {
        Ok(Self::with_key(host_key(home)?, home))
    }

    /// The same without writing anything; `None` when this system has no
    /// identifier of its own and never got one.
    pub fn observed(home: &Path) -> Result<Option<Self>, WorkspaceError> {
        Ok(system_id(home, false)?.map(|id| Self::with_key(key_of(&id), home)))
    }

    fn with_key(key: String, home: &Path) -> Self {
        let (memory_total, memory_available) = memory();
        let (disk_total, disk_available) = output("df", &["-Pk", &home.display().to_string()])
            .and_then(|s| parse_df(&s))
            .unzip();
        Self {
            key,
            label: host_label(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            cpus: std::thread::available_parallelism()
                .ok()
                .and_then(|n| u32::try_from(n.get()).ok()),
            memory_total,
            memory_available,
            disk_total,
            disk_available,
        }
    }
}

fn key_of(system_id: &str) -> String {
    sha256_hex(format!("popsicle-machine:{system_id}").as_bytes())
}

/// Digest of the system's machine identifier.
pub fn host_key(home: &Path) -> Result<String, WorkspaceError> {
    system_id(home, true)?
        .map(|id| key_of(&id))
        .ok_or_else(|| WorkspaceError::Io("machine-identity: none was made".into()))
}

/// Names this machine to those who look at it from another one (PDR-037). Like
/// [`check_origin`] it does not give away the registry's key.
pub fn view_key(host_key: &str) -> String {
    sha256_hex(format!("popsicle-view:{host_key}").as_bytes())
}

/// Names this machine in check records, which are shared in team mode. Works
/// without registration and does not give away the registry's key.
pub fn check_origin(home: &Path) -> Result<String, WorkspaceError> {
    Ok(sha256_hex(
        format!("popsicle-check:{}", host_key(home)?).as_bytes(),
    ))
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The system's machine identifier. A system that has one but does not give it
/// out is an error: falling back would register the same machine twice.
/// One that has none gets one, if `make`.
fn system_id(home: &Path, make: bool) -> Result<Option<String>, WorkspaceError> {
    let unreadable = |source: &str| {
        WorkspaceError::Io(format!(
            "machine-identity: cannot read this machine's identifier from {source}"
        ))
    };
    match std::env::consts::OS {
        "macos" => output("/usr/sbin/ioreg", &["-rd1", "-c", "IOPlatformExpertDevice"])
            .and_then(|s| parse_ioreg_uuid(&s))
            .map(Some)
            .ok_or_else(|| unreadable("ioreg")),
        "windows" => output(
            "reg",
            &[
                "query",
                r"HKLM\SOFTWARE\Microsoft\Cryptography",
                "/v",
                "MachineGuid",
            ],
        )
        .and_then(|s| s.split_whitespace().last().map(str::to_string))
        .map(Some)
        .ok_or_else(|| unreadable("the registry (MachineGuid)")),
        _ => {
            let files = ["/etc/machine-id", "/var/lib/dbus/machine-id"].map(PathBuf::from);
            match machine_id_from(&files)? {
                Some(id) => Ok(Some(id)),
                None if make || home.join(KEY_FILE).is_file() => generated_id(home).map(Some),
                None => Ok(None),
            }
        }
    }
}

/// First machine id in `files`; `None` when no file has one (containers).
fn machine_id_from(files: &[PathBuf]) -> Result<Option<String>, WorkspaceError> {
    for file in files {
        match std::fs::read_to_string(file) {
            Ok(s) if !matches!(s.trim(), "" | "uninitialized") => {
                return Ok(Some(s.trim().to_string()))
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(WorkspaceError::Io(format!(
                    "machine-identity: cannot read {}: {e}",
                    file.display()
                )))
            }
        }
    }
    Ok(None)
}

/// `$POPSICLE_HOME/machine-key`: a random identifier for a system without one.
fn generated_id(home: &Path) -> Result<String, WorkspaceError> {
    let io = |e: std::io::Error| WorkspaceError::Io(format!("machine-identity: {e}"));
    let path = home.join(KEY_FILE);
    if !path.is_file() {
        std::fs::create_dir_all(home).map_err(io)?;
        let id = std::fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(io)?;
        let tmp = home.join(format!("machine-key.{}.tmp", std::process::id()));
        std::fs::write(&tmp, id).map_err(io)?;
        // Linking fails when another process got there first; its key wins.
        let linked = std::fs::hard_link(&tmp, &path);
        let _ = std::fs::remove_file(&tmp);
        if let Err(e) = linked.or_else(|e| if path.is_file() { Ok(()) } else { Err(e) }) {
            return Err(io(e));
        }
    }
    std::fs::read_to_string(&path)
        .map(|s| s.trim().to_string())
        .map_err(io)
}

/// Total and available memory in bytes.
fn memory() -> (Option<u64>, Option<u64>) {
    match std::env::consts::OS {
        "macos" => (
            output("/usr/sbin/sysctl", &["-n", "hw.memsize"]).and_then(|s| s.trim().parse().ok()),
            output("/usr/bin/vm_stat", &[]).and_then(|s| parse_vm_stat(&s)),
        ),
        "linux" => {
            let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
            (
                parse_meminfo(&info, "MemTotal"),
                parse_meminfo(&info, "MemAvailable"),
            )
        }
        _ => (None, None),
    }
}

fn parse_ioreg_uuid(text: &str) -> Option<String> {
    text.lines()
        .find(|l| l.contains("\"IOPlatformUUID\""))?
        .split('"')
        .nth(3)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
}

/// Free, inactive and speculative pages: what macOS can hand out without
/// swapping.
fn parse_vm_stat(text: &str) -> Option<u64> {
    let page: u64 = text
        .split_once("page size of ")?
        .1
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let pages = |label: &str| -> Option<u64> {
        text.lines()
            .find_map(|l| l.strip_prefix(label))?
            .trim()
            .trim_end_matches('.')
            .parse()
            .ok()
    };
    Some((pages("Pages free:")? + pages("Pages inactive:")? + pages("Pages speculative:")?) * page)
}

fn parse_meminfo(text: &str, key: &str) -> Option<u64> {
    let kib: u64 = text
        .lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    Some(kib * 1024)
}

/// `(total, available)` of `df -Pk <path>`. Counted from the capacity column:
/// device and mount names may contain spaces.
fn parse_df(text: &str) -> Option<(u64, u64)> {
    let fields: Vec<&str> = text.lines().nth(1)?.split_whitespace().collect();
    let capacity = fields.iter().position(|f| {
        f.strip_suffix('%')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })?;
    let kib = |back: usize| -> Option<u64> {
        let v: u64 = fields.get(capacity.checked_sub(back)?)?.parse().ok()?;
        Some(v * 1024)
    };
    Some((kib(3)?, kib(1)?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const NOW: i64 = 1_800_000_000;

    pub(crate) fn host(key: &str) -> Host {
        Host {
            key: key.into(),
            label: format!("{key}.local"),
            os: "linux".into(),
            arch: "x86_64".into(),
            cpus: Some(8),
            memory_total: Some(16 << 30),
            memory_available: Some(4 << 30),
            disk_total: Some(500 << 30),
            disk_available: None,
        }
    }

    pub(crate) fn registry() -> (PathBuf, Registry) {
        let home = crate::test_dirs::unique_dir("machines");
        let registry = Registry::open(&home).unwrap();
        (home, registry)
    }

    #[test]
    fn registering_again_keeps_one_record_its_id_links_and_state() {
        let (_home, mut r) = registry();
        let first = r.register(&host("a"), Some("desk"), "ID1", NOW).unwrap();
        r.link("ID1", "WA", "A", NOW).unwrap();
        r.set_acceptance("ID1", Acceptance::Paused, Some("demo"), NOW)
            .unwrap();
        let bigger = Host {
            memory_total: Some(32 << 30),
            ..host("a")
        };
        let again = r.register(&bigger, None, "ID2", NOW + 5).unwrap();
        assert_eq!(r.list().unwrap(), std::slice::from_ref(&again));
        assert_eq!((&*again.id, &*again.name), ("ID1", "desk"));
        assert_eq!(again.acceptance, Acceptance::Paused);
        assert_eq!(again.acceptance_reason.as_deref(), Some("demo"));
        assert_eq!(again.registered_at, first.registered_at);
        assert_eq!(again.projects.len(), 1);
        assert_eq!(again.memory_total, Some(32 << 30));
        assert_eq!(again.last_seen_at, NOW + 5);
    }

    #[test]
    fn concurrent_registrations_make_one_record() {
        let home = crate::test_dirs::unique_dir("machines-race");
        let ids: Vec<String> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|i| {
                    let home = &home;
                    s.spawn(move || {
                        Registry::open(home)
                            .unwrap()
                            .register(&host("a"), None, &format!("ID{i}"), NOW)
                            .unwrap()
                            .id
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
        assert_eq!(Registry::open(&home).unwrap().list().unwrap().len(), 1);
    }

    #[test]
    fn a_home_copied_to_another_machine_is_a_second_machine() {
        let (_home, mut r) = registry();
        r.register(&host("a"), Some("desk"), "ID1", NOW).unwrap();
        // The copy runs on host b: it is not registered there yet.
        assert!(r.of_host("b").unwrap().is_none());
        r.observe(&host("b"), NOW + 500).unwrap();
        r.register(&host("b"), Some("desk"), "ID2", NOW + 500)
            .unwrap();
        let machines = r.list().unwrap();
        assert_eq!(machines.len(), 2);
        // Nothing on b speaks for a.
        assert_eq!(machines[0].last_seen_at, NOW);
        assert_eq!(refusals(&machines[0], None, NOW + 500), [Refusal::Offline]);
        assert!(machines[0].is_stale(NOW + 500));
        assert!(refusals(&machines[1], None, NOW + 500).is_empty());
    }

    #[test]
    fn renaming_changes_only_the_name() {
        let (_home, mut r) = registry();
        r.register(&host("a"), None, "ID1", NOW).unwrap();
        r.link("ID1", "WA", "A", NOW).unwrap();
        let before = r.list().unwrap().remove(0);
        r.rename("ID1", "lab").unwrap();
        let after = r.list().unwrap().remove(0);
        assert_eq!(after.name, "lab");
        assert_eq!(
            Machine {
                name: before.name.clone(),
                ..after
            },
            before
        );
        assert!(r.rename("nope", "x").is_err());
    }

    #[test]
    fn pausing_refuses_every_project_until_resumed() {
        let (_home, mut r) = registry();
        r.register(&host("a"), None, "ID1", NOW).unwrap();
        r.link("ID1", "WA", "A", NOW).unwrap();
        r.link("ID1", "WB", "B", NOW).unwrap();
        let check = |r: &Registry, expected: &[Refusal]| {
            let m = r.list().unwrap().remove(0);
            for w in ["WA", "WB"] {
                assert_eq!(refusals(&m, Some(w), NOW), expected, "{w}");
            }
        };
        check(&r, &[]);
        r.set_acceptance("ID1", Acceptance::Paused, None, NOW)
            .unwrap();
        check(&r, &[Refusal::Paused]);
        r.set_acceptance("ID1", Acceptance::Accepting, None, NOW)
            .unwrap();
        check(&r, &[]);
    }

    #[test]
    fn a_retired_machine_is_resumed_not_paused() {
        let (_home, mut r) = registry();
        r.register(&host("a"), None, "ID1", NOW).unwrap();
        r.set_acceptance("ID1", Acceptance::Retired, None, NOW)
            .unwrap();
        let err = r
            .set_acceptance("ID1", Acceptance::Paused, None, NOW)
            .unwrap_err();
        assert!(err.to_string().contains("machine-retired"), "{err}");
        let m = r.list().unwrap().remove(0);
        assert_eq!(refusals(&m, None, NOW), [Refusal::Retired]);
        r.set_acceptance("ID1", Acceptance::Accepting, None, NOW)
            .unwrap();
        let missing = r.set_acceptance("nope", Acceptance::Paused, None, NOW);
        assert!(matches!(missing, Err(WorkspaceError::NotFound(_))));
    }

    #[test]
    fn every_reason_is_given_and_an_unlinked_project_is_refused() {
        let (_home, mut r) = registry();
        r.register(&host("a"), None, "ID1", NOW).unwrap();
        r.link("ID1", "WA", "A", NOW).unwrap();
        let m = r.list().unwrap().remove(0);
        assert_eq!(refusals(&m, Some("WC"), NOW), [Refusal::NotLinked]);
        r.set_acceptance("ID1", Acceptance::Paused, None, NOW)
            .unwrap();
        let m = r.list().unwrap().remove(0);
        assert_eq!(
            refusals(&m, Some("WC"), NOW + CONTACT_TTL_SECS + 1),
            [Refusal::Paused, Refusal::Offline, Refusal::NotLinked]
        );
        assert!(r.unlink("ID1", "WA").unwrap());
        assert!(!r.unlink("ID1", "WA").unwrap());
        assert!(r.link("nope", "WA", "A", NOW).is_err());
    }

    #[test]
    fn a_contact_time_in_the_future_is_not_trusted() {
        let (_home, mut r) = registry();
        let m = r
            .register(&host("a"), None, "ID1", NOW + CONTACT_TTL_SECS + 1)
            .unwrap();
        assert!(!m.is_online(NOW));
        assert!(m.is_online(NOW + 1));
    }

    /// `cli-ux/ssh-view#AnswerSnapshot/frame`.
    #[test]
    fn opening_it_to_read_creates_and_changes_nothing() {
        let empty = crate::test_dirs::unique_dir("machines-none").join("home");
        assert!(Registry::open_read_only(&empty).unwrap().is_none());
        assert!(!empty.exists());

        let (home, mut r) = registry();
        r.register(&host("a"), Some("desk"), "ID1", NOW).unwrap();
        let read = Registry::open_read_only(&home).unwrap().unwrap();
        assert_eq!(read.list().unwrap(), r.list().unwrap());
        assert!(read.observe(&host("a"), NOW + 9).is_err());
        // One of another format is neither upgraded nor guessed at.
        r.conn.pragma_update(None, "user_version", 1).unwrap();
        let err = Registry::open_read_only(&home).err().unwrap().to_string();
        assert!(err.contains("has format 1"), "{err}");
    }

    #[test]
    fn a_registry_from_a_newer_popsicle_is_refused() {
        let (home, r) = registry();
        r.conn
            .pragma_update(None, "user_version", FORMAT_VERSION + 1)
            .unwrap();
        drop(r);
        let err = Registry::open(&home).err().unwrap().to_string();
        assert!(err.contains("upgrade popsicle"), "{err}");
    }

    #[test]
    fn a_format_1_registry_is_upgraded_in_place() {
        let home = crate::test_dirs::unique_dir("machines-v1");
        let conn = Connection::open(home.join(REGISTRY_FILE)).unwrap();
        conn.execute_batch(SCHEMA_1).unwrap();
        conn.execute_batch(
            "INSERT INTO machines (id, host_key, name, os, arch, registered_at, acceptance, acceptance_at, last_seen_at, observed_at)
             VALUES ('ID1', 'a', 'desk', 'linux', 'x86_64', 1, 'paused', 1, 1, 1);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(conn);
        for _ in 0..2 {
            let m = Registry::open(&home).unwrap().list().unwrap().remove(0);
            assert_eq!((&*m.name, m.acceptance), ("desk", Acceptance::Paused));
            assert_eq!((m.slots, m.executors.len()), (1, 1));
        }
    }

    #[test]
    fn the_registry_does_not_change_the_team_store_contract() {
        assert!(!crate::ops::OP_NAMES.iter().any(|op| op.contains("machine")));
        assert!(!crate::sqlite::SCHEMA.contains("EXISTS machines"));
    }

    #[test]
    fn an_unreadable_machine_id_is_an_error_not_a_new_machine() {
        let dir = crate::test_dirs::unique_dir("machine-id");
        let file = dir.join("machine-id");
        assert_eq!(machine_id_from(std::slice::from_ref(&file)).unwrap(), None);
        for (text, id) in [
            ("", None),
            ("uninitialized\n", None),
            ("abc\n", Some("abc")),
        ] {
            std::fs::write(&file, text).unwrap();
            assert_eq!(
                machine_id_from(std::slice::from_ref(&file))
                    .unwrap()
                    .as_deref(),
                id
            );
        }
        // A directory in its place exists but cannot be read.
        assert!(machine_id_from(std::slice::from_ref(&dir)).is_err());
    }

    #[test]
    fn this_host_is_recognized_again() {
        let home = crate::test_dirs::unique_dir("this-host");
        let (a, b) = (Host::current(&home).unwrap(), Host::current(&home).unwrap());
        assert_eq!(a.key, b.key);
        assert_eq!(a.key.len(), 64);
        let origin = check_origin(&home).unwrap();
        assert_eq!(origin, check_origin(&home).unwrap());
        assert_ne!(origin, a.key);
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            for v in [
                a.memory_total,
                a.memory_available,
                a.disk_total,
                a.disk_available,
            ] {
                assert!(v.is_some_and(|v| v > 0), "{a:?}");
            }
        }
    }

    #[test]
    fn parses_system_reports() {
        let ioreg = "    \"IOPlatformSerialNumber\" = \"X\"\n    \"IOPlatformUUID\" = \"AB-12\"\n";
        assert_eq!(parse_ioreg_uuid(ioreg).as_deref(), Some("AB-12"));
        let vm = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free:    10.\nPages active:  99.\nPages inactive:  5.\nPages speculative:  1.\n";
        assert_eq!(parse_vm_stat(vm), Some(16 * 16384));
        assert_eq!(parse_vm_stat("nonsense"), None);
        let mem = "MemTotal:       100 kB\nMemFree: 1 kB\nMemAvailable:    40 kB\n";
        assert_eq!(parse_meminfo(mem, "MemTotal"), Some(100 * 1024));
        assert_eq!(parse_meminfo(mem, "MemAvailable"), Some(40 * 1024));
        let df = "Filesystem 1024-blocks Used Available Capacity Mounted on\nmap auto home 100 60 40 60% /Volumes/My Disk\n";
        assert_eq!(parse_df(df), Some((100 * 1024, 40 * 1024)));
        assert_eq!(parse_df("Filesystem\n"), None);
    }
}
