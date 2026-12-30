//! What a machine can run and how much at once (PDR-019).
//!
//! Every reservation is counted on the machine, whichever project, pool or
//! executor asked for it, and is decided and written in one transaction of
//! the registry, so a machine's slots are never handed out twice.

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::machines::{db_err, load, refusals, Machine, Refusal, Registry};
use crate::WorkspaceError;

/// Registry format 2, on top of format 1.
pub(crate) const SCHEMA_2: &str = "
ALTER TABLE machines ADD COLUMN slots INTEGER NOT NULL DEFAULT 1;
ALTER TABLE machines ADD COLUMN roles TEXT NOT NULL DEFAULT '[]';
ALTER TABLE machines ADD COLUMN tools TEXT NOT NULL DEFAULT '[]';
CREATE TABLE executors (
    machine_id TEXT NOT NULL REFERENCES machines(id),
    name       TEXT NOT NULL,
    kind       TEXT NOT NULL,
    PRIMARY KEY (machine_id, name)
);
INSERT INTO executors SELECT id, 'local', 'local' FROM machines;
CREATE TABLE pool_machines (
    pool       TEXT NOT NULL,
    machine_id TEXT NOT NULL REFERENCES machines(id),
    PRIMARY KEY (pool, machine_id)
);
CREATE TABLE reservations (
    id           TEXT PRIMARY KEY,
    machine_id   TEXT NOT NULL REFERENCES machines(id),
    executor     TEXT NOT NULL,
    pool         TEXT,
    workspace_id TEXT NOT NULL,
    holder       TEXT NOT NULL,
    slots        INTEGER NOT NULL,
    exclusive    TEXT NOT NULL,
    acquired_at  INTEGER NOT NULL
);
";

/// A channel that receives work on a machine, and who hands work to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExecutorKind {
    /// popsicle starts the work itself.
    Local,
    /// GitHub hands work to its runner; popsicle only knows about it.
    GithubActions,
}

impl ExecutorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::GithubActions => "github-actions",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Self::Local, Self::GithubActions]
            .into_iter()
            .find(|k| k.as_str() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Executor {
    pub name: String,
    pub kind: ExecutorKind,
}

/// Slots of a machine in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reservation {
    pub id: String,
    pub machine_id: String,
    pub executor: String,
    pub pool: Option<String>,
    pub workspace_id: String,
    /// What holds it, for people: `popsicle PROJ-20 unit`.
    pub holder: String,
    pub slots: u32,
    pub exclusive: Vec<String>,
    pub acquired_at: i64,
}

/// What a check needs from a machine (`checks.<name>.resources`). Unknown keys
/// are errors: a misspelled need must not count as no need.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Needs {
    /// Slots it takes while it runs, at least one.
    #[serde(deserialize_with = "at_least_one")]
    pub slots: u32,
    /// Names of things only one task on a machine may use at a time.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exclusive: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// Free disk space it needs before it starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk_gb: Option<u64>,
}

fn at_least_one<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    match u32::deserialize(d)? {
        0 => Err(serde::de::Error::custom("`slots` is a number from 1")),
        n => Ok(n),
    }
}

impl Default for Needs {
    fn default() -> Self {
        Self {
            slots: 1,
            exclusive: Vec::new(),
            os: None,
            arch: None,
            role: None,
            tools: Vec::new(),
            pool: None,
            disk_gb: None,
        }
    }
}

/// Why a machine does not get a task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denial {
    Refused(Refusal),
    WrongOs {
        needs: String,
    },
    WrongArch {
        needs: String,
    },
    MissingRole(String),
    MissingTools(Vec<String>),
    NotInPool(String),
    /// No executor popsicle hands work to.
    NoExecutor,
    TooLarge {
        needs: u32,
        slots: u32,
    },
    SlotsFull {
        needs: u32,
        free: u32,
    },
    ExclusiveInUse {
        name: String,
        holder: String,
    },
    LowDisk {
        needs_gb: u64,
        free_gb: u64,
    },
}

impl Denial {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(Refusal::Retired) => "retired",
            Self::Refused(Refusal::Paused) => "paused",
            Self::Refused(Refusal::Offline) => "offline",
            Self::Refused(Refusal::NotLinked) => "not_linked",
            Self::WrongOs { .. } => "wrong_os",
            Self::WrongArch { .. } => "wrong_arch",
            Self::MissingRole(_) => "missing_role",
            Self::MissingTools(_) => "missing_tools",
            Self::NotInPool(_) => "not_in_pool",
            Self::NoExecutor => "no_executor",
            Self::TooLarge { .. } => "too_large",
            Self::SlotsFull { .. } => "slots_full",
            Self::ExclusiveInUse { .. } => "exclusive_in_use",
            Self::LowDisk { .. } => "low_disk",
        }
    }

    /// Whether waiting does not help: someone has to change something.
    pub fn is_lasting(&self) -> bool {
        !matches!(
            self,
            Self::Refused(Refusal::Paused | Refusal::Offline)
                | Self::SlotsFull { .. }
                | Self::ExclusiveInUse { .. }
                | Self::LowDisk { .. }
        )
    }

    pub fn message(&self) -> String {
        match self {
            Self::Refused(Refusal::Retired) => "the machine is retired".into(),
            Self::Refused(Refusal::Paused) => "the machine is paused".into(),
            Self::Refused(Refusal::Offline) => "the machine has not been heard from".into(),
            Self::Refused(Refusal::NotLinked) => "the project is not linked to the machine".into(),
            Self::WrongOs { needs } | Self::WrongArch { needs } => format!("needs {needs}"),
            Self::MissingRole(role) => format!("needs the role {role}"),
            Self::MissingTools(tools) => format!("needs {}", tools.join(", ")),
            Self::NotInPool(pool) => format!("not in the pool {pool}"),
            Self::NoExecutor => "no executor that popsicle hands work to".into(),
            Self::TooLarge { needs, slots } => {
                format!("needs {needs} slots, the machine has {slots}")
            }
            Self::SlotsFull { needs, free } => format!("needs {needs} slots, {free} free"),
            Self::ExclusiveInUse { name, holder } => format!("{name} is in use by {holder}"),
            Self::LowDisk { needs_gb, free_gb } => {
                format!("needs {needs_gb} GiB of free disk, {free_gb} GiB available")
            }
        }
    }
}

impl Machine {
    pub fn used_slots(&self) -> u32 {
        self.reservations.iter().map(|r| r.slots).sum()
    }

    pub fn free_slots(&self) -> u32 {
        self.slots.saturating_sub(self.used_slots())
    }

    fn executor(&self) -> Option<&Executor> {
        self.executors
            .iter()
            .find(|e| e.kind == ExecutorKind::Local)
    }
}

/// Every reason `machine` does not get a task with `needs` from the project
/// now; none means it does.
pub fn denials(machine: &Machine, needs: &Needs, workspace_id: &str, now: i64) -> Vec<Denial> {
    let mut out: Vec<Denial> = refusals(machine, Some(workspace_id), now)
        .into_iter()
        .map(Denial::Refused)
        .collect();
    if let Some(os) = needs.os.as_ref().filter(|os| **os != machine.os) {
        out.push(Denial::WrongOs { needs: os.clone() });
    }
    if let Some(arch) = needs.arch.as_ref().filter(|a| **a != machine.arch) {
        out.push(Denial::WrongArch {
            needs: arch.clone(),
        });
    }
    if let Some(role) = needs.role.as_ref().filter(|r| !machine.roles.contains(r)) {
        out.push(Denial::MissingRole(role.clone()));
    }
    let missing: Vec<String> = needs
        .tools
        .iter()
        .filter(|t| !machine.tools.contains(t))
        .cloned()
        .collect();
    if !missing.is_empty() {
        out.push(Denial::MissingTools(missing));
    }
    if let Some(pool) = needs.pool.as_ref().filter(|p| !machine.pools.contains(p)) {
        out.push(Denial::NotInPool(pool.clone()));
    }
    if machine.executor().is_none() {
        out.push(Denial::NoExecutor);
    }
    let cost = needs.slots;
    if cost > machine.slots {
        out.push(Denial::TooLarge {
            needs: cost,
            slots: machine.slots,
        });
    } else if cost > machine.free_slots() {
        out.push(Denial::SlotsFull {
            needs: cost,
            free: machine.free_slots(),
        });
    }
    // An amount the machine could not read does not hold anything up.
    if let (Some(needs_gb), Some(free)) = (needs.disk_gb, machine.disk_available) {
        let free_gb = free >> 30;
        if free_gb < needs_gb {
            out.push(Denial::LowDisk { needs_gb, free_gb });
        }
    }
    for name in &needs.exclusive {
        if let Some(r) = machine
            .reservations
            .iter()
            .find(|r| r.exclusive.contains(name))
        {
            out.push(Denial::ExclusiveInUse {
                name: name.clone(),
                holder: r.holder.clone(),
            });
        }
    }
    out
}

/// Who asks for slots.
#[derive(Debug, Clone)]
pub struct Request<'a> {
    pub id: &'a str,
    pub workspace_id: &'a str,
    pub holder: &'a str,
    pub needs: &'a Needs,
}

/// Machines that did not get a task, with their reasons.
pub type Denied = Vec<(Machine, Vec<Denial>)>;

fn json<T: Serialize>(v: &T) -> Result<String, WorkspaceError> {
    serde_json::to_string(v).map_err(|e| WorkspaceError::Io(e.to_string()))
}

pub(crate) fn decode_list(text: &str) -> Vec<String> {
    serde_json::from_str(text).unwrap_or_default()
}

/// Fill in executors, pools and reservations of `machine`.
pub(crate) fn attach(db: &Connection, machine: &mut Machine) -> Result<(), WorkspaceError> {
    let mut stmt = db
        .prepare("SELECT name, kind FROM executors WHERE machine_id = ?1 ORDER BY name")
        .map_err(db_err)?;
    machine.executors = stmt
        .query_map([&machine.id], |r| {
            let kind: String = r.get(1)?;
            Ok(Executor {
                name: r.get(0)?,
                // A kind this version does not know is not ours to use.
                kind: ExecutorKind::parse(&kind).unwrap_or(ExecutorKind::GithubActions),
            })
        })
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(db_err)?;
    let mut stmt = db
        .prepare("SELECT pool FROM pool_machines WHERE machine_id = ?1 ORDER BY pool")
        .map_err(db_err)?;
    machine.pools = stmt
        .query_map([&machine.id], |r| r.get(0))
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(db_err)?;
    let mut stmt = db
        .prepare(
            "SELECT id, machine_id, executor, pool, workspace_id, holder, slots, exclusive, acquired_at
             FROM reservations WHERE machine_id = ?1 ORDER BY acquired_at, id",
        )
        .map_err(db_err)?;
    machine.reservations = stmt
        .query_map([&machine.id], |r| {
            Ok(Reservation {
                id: r.get(0)?,
                machine_id: r.get(1)?,
                executor: r.get(2)?,
                pool: r.get(3)?,
                workspace_id: r.get(4)?,
                holder: r.get(5)?,
                slots: r.get(6)?,
                exclusive: decode_list(&r.get::<_, String>(7)?),
                acquired_at: r.get(8)?,
            })
        })
        .and_then(Iterator::collect::<Result<Vec<_>, _>>)
        .map_err(db_err)?;
    Ok(())
}

/// [`Registry::reserve`] inside the caller's write transaction: the machine
/// with most slots free gets the task.
pub(crate) fn reserve_in(
    tx: &Connection,
    request: &Request,
    now: i64,
) -> Result<Result<Reservation, Denied>, WorkspaceError> {
    if request.needs.slots == 0 {
        // It would run beside anything without being counted.
        return Err(WorkspaceError::InvalidState(
            "a task takes at least one slot".into(),
        ));
    }
    let (mut fitting, denied): (Vec<_>, Denied) = load(tx)?
        .into_iter()
        .map(|m| {
            let why = denials(&m, request.needs, request.workspace_id, now);
            (m, why)
        })
        .partition(|(_, why)| why.is_empty());
    // Stable: machines are listed by registration.
    fitting.sort_by_key(|(m, _)| std::cmp::Reverse(m.free_slots()));
    let Some((machine, _)) = fitting.first() else {
        return Ok(Err(denied));
    };
    let reservation = Reservation {
        id: request.id.to_string(),
        machine_id: machine.id.clone(),
        executor: machine
            .executor()
            .map(|e| e.name.clone())
            .unwrap_or_default(),
        pool: request.needs.pool.clone(),
        workspace_id: request.workspace_id.to_string(),
        holder: request.holder.to_string(),
        slots: request.needs.slots,
        exclusive: request.needs.exclusive.clone(),
        acquired_at: now,
    };
    tx.execute(
            "INSERT INTO reservations (id, machine_id, executor, pool, workspace_id, holder, slots, exclusive, acquired_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                reservation.id,
                reservation.machine_id,
                reservation.executor,
                reservation.pool,
                reservation.workspace_id,
                reservation.holder,
                reservation.slots,
                json(&reservation.exclusive)?,
                reservation.acquired_at,
            ],
        )
        .map_err(db_err)?;
    Ok(Ok(reservation))
}

impl Registry {
    /// Declare what the machine offers; `None` leaves a part as it is.
    pub fn configure(
        &self,
        id: &str,
        slots: Option<u32>,
        roles: Option<&[String]>,
        tools: Option<&[String]>,
    ) -> Result<(), WorkspaceError> {
        let roles = roles.map(|v| json(&v)).transpose()?;
        let tools = tools.map(|v| json(&v)).transpose()?;
        self.update_one(
            id,
            "UPDATE machines SET slots = COALESCE(?2, slots), roles = COALESCE(?3, roles), tools = COALESCE(?4, tools)
             WHERE id = ?1",
            params![id, slots, roles, tools],
        )
    }

    pub fn put_executor(
        &self,
        id: &str,
        name: &str,
        kind: ExecutorKind,
    ) -> Result<(), WorkspaceError> {
        self.update_one(
            id,
            "INSERT INTO executors (machine_id, name, kind) SELECT id, ?2, ?3 FROM machines WHERE id = ?1
             ON CONFLICT(machine_id, name) DO UPDATE SET kind = excluded.kind",
            params![id, name, kind.as_str()],
        )
    }

    pub fn remove_executor(&self, id: &str, name: &str) -> Result<(), WorkspaceError> {
        self.delete(
            "DELETE FROM executors WHERE machine_id = ?1 AND name = ?2",
            [id, name],
        )
    }

    /// Put the machine in a pool; a pool exists as long as it has machines.
    pub fn add_to_pool(&self, id: &str, pool: &str) -> Result<(), WorkspaceError> {
        self.update_one(
            id,
            "INSERT INTO pool_machines (pool, machine_id) SELECT ?2, id FROM machines WHERE id = ?1
             ON CONFLICT(pool, machine_id) DO UPDATE SET pool = excluded.pool",
            params![id, pool],
        )
    }

    pub fn remove_from_pool(&self, id: &str, pool: &str) -> Result<(), WorkspaceError> {
        self.delete(
            "DELETE FROM pool_machines WHERE machine_id = ?1 AND pool = ?2",
            [id, pool],
        )
    }

    fn delete(&self, sql: &str, params: [&str; 2]) -> Result<(), WorkspaceError> {
        match self.conn.execute(sql, params).map_err(db_err)? {
            0 => Err(WorkspaceError::NotFound(params[1].to_string())),
            _ => Ok(()),
        }
    }

    /// Take slots for `request`, or say for every machine why it cannot have
    /// them.
    pub fn reserve(
        &mut self,
        request: &Request,
        now: i64,
    ) -> Result<Result<Reservation, Denied>, WorkspaceError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let result = reserve_in(&tx, request, now)?;
        tx.commit().map_err(db_err)?;
        Ok(result)
    }

    /// Give a reservation back; `false` when it was given back already.
    pub fn release(&self, id: &str) -> Result<bool, WorkspaceError> {
        self.conn
            .execute("DELETE FROM reservations WHERE id = ?1", [id])
            .map(|n| n > 0)
            .map_err(db_err)
    }

    pub fn holds(&self, id: &str) -> Result<bool, WorkspaceError> {
        self.conn
            .query_row("SELECT 1 FROM reservations WHERE id = ?1", [id], |_| Ok(()))
            .optional()
            .map(|r| r.is_some())
            .map_err(db_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::tests::{host, registry, NOW};
    use crate::machines::Acceptance;

    fn need(slots: u32) -> Needs {
        Needs {
            slots,
            ..Default::default()
        }
    }

    fn take(r: &mut Registry, id: &str, project: &str, needs: &Needs) -> Result<(), Vec<String>> {
        let request = Request {
            id,
            workspace_id: project,
            holder: project,
            needs,
        };
        r.reserve(&request, NOW)
            .unwrap()
            .map(|_| ())
            .map_err(|denied| {
                denied
                    .iter()
                    .flat_map(|(_, why)| why.iter().map(|d| d.code().to_string()))
                    .collect()
            })
    }

    /// One machine, linked to two projects, in two pools.
    fn shared(slots: u32) -> (std::path::PathBuf, Registry) {
        let (home, mut r) = registry();
        r.register(&host("a"), None, "M1", NOW).unwrap();
        r.link("M1", "WA", "A", NOW).unwrap();
        r.link("M1", "WB", "B", NOW).unwrap();
        r.add_to_pool("M1", "ci").unwrap();
        r.add_to_pool("M1", "nightly").unwrap();
        r.configure("M1", Some(slots), None, None).unwrap();
        (home, r)
    }

    /// `cli-ux/machine#ReserveMachine/fits`: pools, projects and executors do
    /// not multiply the budget.
    #[test]
    fn two_pools_and_two_projects_share_one_heavy_slot() {
        let (_home, mut r) = shared(4);
        r.put_executor("M1", "second", ExecutorKind::Local).unwrap();
        let heavy = |pool: &str| Needs {
            pool: Some(pool.into()),
            ..need(3)
        };
        take(&mut r, "R1", "WA", &heavy("ci")).unwrap();
        assert_eq!(
            take(&mut r, "R2", "WB", &heavy("nightly")),
            Err(vec!["slots_full".into()])
        );
        // A light task fits beside the heavy one.
        take(&mut r, "R3", "WB", &need(1)).unwrap();
        assert_eq!(r.list().unwrap()[0].used_slots(), 4);
        // Giving back twice does not return more than was taken.
        assert!(r.release("R1").unwrap());
        assert!(!r.release("R1").unwrap());
        assert_eq!(r.list().unwrap()[0].used_slots(), 1);
        take(&mut r, "R2", "WB", &heavy("nightly")).unwrap();
    }

    #[test]
    fn concurrent_requests_never_exceed_the_slots() {
        let (home, r) = shared(3);
        drop(r);
        let granted: usize = std::thread::scope(|s| {
            let handles: Vec<_> = (0..12)
                .map(|i| {
                    let home = &home;
                    s.spawn(move || {
                        let mut r = Registry::open(home).unwrap();
                        let project = if i % 2 == 0 { "WA" } else { "WB" };
                        usize::from(take(&mut r, &format!("R{i}"), project, &need(1)).is_ok())
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(granted, 3);
        assert_eq!(
            Registry::open(&home).unwrap().list().unwrap()[0].used_slots(),
            3
        );
    }

    #[test]
    fn every_kind_of_mismatch_has_its_own_reason() {
        let (_home, mut r) = shared(2);
        r.configure("M1", None, Some(&["dev".into()]), Some(&["rust".into()]))
            .unwrap();
        let why = |r: &mut Registry, needs: Needs| take(r, "R", "WA", &needs).unwrap_err();
        assert_eq!(
            why(
                &mut r,
                Needs {
                    os: Some("windows".into()),
                    arch: Some("riscv64".into()),
                    role: Some("build".into()),
                    tools: vec!["rust".into(), "docker".into()],
                    pool: Some("gpu".into()),
                    ..need(3)
                }
            ),
            [
                "wrong_os",
                "wrong_arch",
                "missing_role",
                "missing_tools",
                "not_in_pool",
                "too_large"
            ]
        );
        let exclusive = Needs {
            exclusive: vec!["target".into()],
            ..need(1)
        };
        take(&mut r, "R1", "WB", &exclusive).unwrap();
        assert_eq!(why(&mut r, exclusive.clone()), ["exclusive_in_use"]);
        assert_eq!(why(&mut r, need(2)), ["slots_full"]);
        r.set_acceptance("M1", Acceptance::Paused, None, NOW)
            .unwrap();
        assert_eq!(why(&mut r, need(1)), ["paused"]);
    }

    #[test]
    fn waiting_helps_only_with_passing_reasons() {
        let lasting = [
            Denial::WrongOs { needs: "x".into() },
            Denial::MissingTools(vec![]),
            Denial::NoExecutor,
            Denial::TooLarge { needs: 2, slots: 1 },
            Denial::Refused(Refusal::NotLinked),
            Denial::Refused(Refusal::Retired),
        ];
        assert!(lasting.iter().all(Denial::is_lasting));
        let passing = [
            Denial::SlotsFull { needs: 1, free: 0 },
            Denial::ExclusiveInUse {
                name: "t".into(),
                holder: "h".into(),
            },
            Denial::Refused(Refusal::Paused),
            Denial::Refused(Refusal::Offline),
        ];
        assert!(!passing.iter().any(Denial::is_lasting));
    }

    /// GitHub hands out its runner; an idle one is not free for popsicle.
    #[test]
    fn a_github_runner_is_not_an_executor_of_ours() {
        let (_home, mut r) = shared(1);
        r.put_executor("M1", "runner", ExecutorKind::GithubActions)
            .unwrap();
        r.remove_executor("M1", "local").unwrap();
        assert_eq!(
            take(&mut r, "R1", "WA", &need(1)),
            Err(vec!["no_executor".into()])
        );
        assert!(r.remove_executor("M1", "local").is_err());
    }

    #[test]
    fn fewer_slots_do_not_take_away_what_is_in_use() {
        let (_home, mut r) = shared(4);
        take(&mut r, "R1", "WA", &need(3)).unwrap();
        r.configure("M1", Some(2), None, None).unwrap();
        assert_eq!(r.list().unwrap()[0].free_slots(), 0);
        assert_eq!(
            take(&mut r, "R2", "WA", &need(1)),
            Err(vec!["slots_full".into()])
        );
        r.release("R1").unwrap();
        take(&mut r, "R2", "WA", &need(1)).unwrap();
    }

    #[test]
    fn the_machine_with_most_free_slots_gets_the_task() {
        let (_home, mut r) = shared(2);
        r.register(&host("b"), None, "M2", NOW + 1).unwrap();
        r.link("M2", "WA", "A", NOW).unwrap();
        r.configure("M2", Some(8), None, None).unwrap();
        take(&mut r, "R1", "WA", &need(1)).unwrap();
        assert_eq!(r.list().unwrap()[1].used_slots(), 1);
    }

    #[test]
    fn needs_that_would_not_be_counted_are_refused() {
        assert!(serde_json::from_str::<Needs>(r#"{"slot": 3}"#).is_err());
        assert!(serde_json::from_str::<Needs>(r#"{"slots": 0}"#).is_err());
        let (_home, mut r) = shared(1);
        let needs = need(0);
        let request = Request {
            id: "R1",
            workspace_id: "WA",
            holder: "a",
            needs: &needs,
        };
        assert!(r.reserve(&request, NOW).is_err());
    }
}
