//! The state-db operation list, written once (ADR-042 Decision 1).
//!
//! [`store_ops!`] turns the list into the [`StateRead`] / [`StateWrite`]
//! traits the engine programs against, the serializable [`StoreOp`] a remote
//! client sends, and [`apply`], which runs a [`StoreOp`] on a SQLite
//! connection (used by the remote host). The local backends forward each
//! trait method to the same `sql::*` function, so local and remote execution
//! cannot diverge.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::sqlite::sql;
use crate::topics::{IssueDependencies, Topic};
use crate::{
    ActivityRow, ClaimRow, Counter, DocumentRow, IssueRow, IssueTaskLink, ProductPinRow,
    RunNoteRow, RunRow, RunStateRow, SessionRow, SqliteStateDb, TelemetryEventRow, WorkspaceError,
    WriteTx,
};

/// All runs, their states and all document rows ([`StateRead::run_snapshot`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RunSnapshot {
    pub runs: Vec<RunRow>,
    pub states: Vec<(String, RunStateRow)>,
    pub documents: Vec<DocumentRow>,
}

/// Borrow an op argument from its owned (wire) form.
pub trait Lend<'a, B> {
    fn lend(&'a self) -> B;
}

impl<'a, T> Lend<'a, &'a T> for T {
    fn lend(&'a self) -> &'a T {
        self
    }
}

impl<'a> Lend<'a, &'a str> for String {
    fn lend(&'a self) -> &'a str {
        self
    }
}

impl<'a> Lend<'a, Option<&'a str>> for Option<String> {
    fn lend(&'a self) -> Option<&'a str> {
        self.as_deref()
    }
}

macro_rules! lend_by_value {
    ($($t:ty),*) => {$(
        impl<'a> Lend<'a, $t> for $t {
            fn lend(&'a self) -> $t {
                *self
            }
        }
    )*};
}
lend_by_value!(Counter, usize, i64);

/// Turn a borrowed op argument into its owned (wire) form.
pub trait IntoWire<O> {
    fn into_wire(self) -> O;
}

impl IntoWire<String> for &str {
    fn into_wire(self) -> String {
        self.to_string()
    }
}

impl IntoWire<Option<String>> for Option<&str> {
    fn into_wire(self) -> Option<String> {
        self.map(str::to_string)
    }
}

macro_rules! wire_by_clone {
    ($($t:ty),*) => {$(
        impl IntoWire<$t> for &$t {
            fn into_wire(self) -> $t {
                self.clone()
            }
        }
    )*};
}
wire_by_clone!(
    IssueRow,
    IssueTaskLink,
    RunRow,
    RunStateRow,
    SessionRow,
    ClaimRow,
    RunNoteRow,
    ProductPinRow,
    TelemetryEventRow,
    DocumentRow,
    Topic,
    IssueDependencies
);

macro_rules! wire_by_value {
    ($($t:ty),*) => {$(
        impl IntoWire<$t> for $t {
            fn into_wire(self) -> $t {
                self
            }
        }
    )*};
}
wire_by_value!(Counter, usize, i64);

/// Sends one [`StoreOp`] and returns its JSON result (a remote read channel
/// or an open remote transaction).
pub trait OpTransport {
    fn call(&self, op: StoreOp) -> Result<serde_json::Value, WorkspaceError>;
}

/// Marks a transport that runs inside a write transaction.
pub trait WriteTransport: OpTransport {}

/// A [`StateRead`] (and, over a [`WriteTransport`], [`StateWrite`]) that sends
/// every operation through `T`.
pub struct Remote<T>(pub T);

fn decode<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Result<T, WorkspaceError> {
    serde_json::from_value(v).map_err(|e| WorkspaceError::Io(format!("bad store reply: {e}")))
}

macro_rules! store_ops {
    (
        read { $( $(#[$rm:meta])* $r:ident ( $( $ra:ident : $rb:ty => $ro:ty ),* ) -> $rret:ty; )* }
        write { $( $(#[$wm:meta])* $w:ident ( $( $wa:ident : $wb:ty => $wo:ty ),* ) -> $wret:ty; )* }
    ) => {
        /// Row-level reads, available outside and inside a write transaction.
        pub trait StateRead {
            $( $(#[$rm])* fn $r(&self $(, $ra: $rb)*) -> Result<$rret, WorkspaceError>; )*
        }

        /// Row-level writes inside one write transaction.
        #[allow(clippy::too_many_arguments)]
        pub trait StateWrite: StateRead {
            $( $(#[$wm])* fn $w(&self $(, $wa: $wb)*) -> Result<$wret, WorkspaceError>; )*
        }

        /// One state-db operation in wire form (`{"op": "<name>", ...args}`).
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(tag = "op")]
        #[allow(non_camel_case_types)]
        pub enum StoreOp {
            $( $r { $( $ra: $ro ),* }, )*
            $( $w { $( $wa: $wo ),* }, )*
        }

        impl StoreOp {
            pub fn name(&self) -> &'static str {
                match self {
                    $( Self::$r { .. } => stringify!($r), )*
                    $( Self::$w { .. } => stringify!($w), )*
                }
            }

            /// Whether the op writes (only allowed inside a transaction).
            pub fn is_write(&self) -> bool {
                match self {
                    $( Self::$r { .. } => false, )*
                    $( Self::$w { .. } => true, )*
                }
            }
        }

        /// Run `op` on `db` and return its result as JSON.
        pub fn apply(db: &Connection, op: StoreOp) -> Result<serde_json::Value, WorkspaceError> {
            fn json<V: Serialize>(v: V) -> Result<serde_json::Value, WorkspaceError> {
                serde_json::to_value(v).map_err(|e| WorkspaceError::Io(e.to_string()))
            }
            match op {
                $( StoreOp::$r { $( $ra ),* } => json(sql::$r(db $(, Lend::lend(&$ra))*)?), )*
                $( StoreOp::$w { $( $wa ),* } => json(sql::$w(db $(, Lend::lend(&$wa))*)?), )*
            }
        }

        /// Names of every op, in declaration order (part of the schema version).
        pub const OP_NAMES: &[&str] = &[ $( stringify!($r), )* $( stringify!($w), )* ];

        impl StateRead for SqliteStateDb {
            $( fn $r(&self $(, $ra: $rb)*) -> Result<$rret, WorkspaceError> { sql::$r(self.conn() $(, $ra)*) } )*
        }

        impl StateRead for WriteTx<'_> {
            $( fn $r(&self $(, $ra: $rb)*) -> Result<$rret, WorkspaceError> { sql::$r(self.conn() $(, $ra)*) } )*
        }

        #[allow(clippy::too_many_arguments)]
        impl StateWrite for WriteTx<'_> {
            $( fn $w(&self $(, $wa: $wb)*) -> Result<$wret, WorkspaceError> { sql::$w(self.conn() $(, $wa)*) } )*
        }

        impl<T: OpTransport> StateRead for Remote<T> {
            $( fn $r(&self $(, $ra: $rb)*) -> Result<$rret, WorkspaceError> {
                decode(self.0.call(StoreOp::$r { $( $ra: IntoWire::into_wire($ra) ),* })?)
            } )*
        }

        #[allow(clippy::too_many_arguments)]
        impl<T: WriteTransport> StateWrite for Remote<T> {
            $( fn $w(&self $(, $wa: $wb)*) -> Result<$wret, WorkspaceError> {
                decode(self.0.call(StoreOp::$w { $( $wa: IntoWire::into_wire($wa) ),* })?)
            } )*
        }
    };
}

store_ops! {
    read {
        list_issues() -> Vec<IssueRow>;
        get_issue(key: &str => String) -> Option<IssueRow>;
        list_issue_tasks(issue_key: &str => String) -> Vec<IssueTaskLink>;
        all_issue_tasks() -> Vec<IssueTaskLink>;
        list_topics() -> Vec<Topic>;
        list_issue_dependencies() -> Vec<IssueDependencies>;
        list_runs() -> Vec<RunRow>;
        runs_for_issue(issue_key: &str => String) -> Vec<RunRow>;
        get_run(run_id: &str => String) -> Option<RunRow>;
        get_run_state(run_id: &str => String) -> Option<RunStateRow>;
        list_documents(path_prefix: &str => String) -> Vec<DocumentRow>;
        get_session(id: &str => String) -> Option<SessionRow>;
        open_sessions() -> Vec<SessionRow>;
        live_claim(run_id: &str => String, stage: &str => String, now: &str => String) -> Option<ClaimRow>;
        expired_claim(run_id: &str => String, stage: &str => String, now: &str => String) -> Option<ClaimRow>;
        live_claims(now: &str => String) -> Vec<ClaimRow>;
        get_product_pin(product_id: &str => String) -> Option<ProductPinRow>;
        telemetry_events(run_id: &str => String) -> Vec<TelemetryEventRow>;
        telemetry_run_ids(limit: usize => usize) -> Vec<String>;
        run_notes(run_id: &str => String, stage: Option<&str> => Option<String>, limit: usize => usize) -> Vec<RunNoteRow>;
        activity(run_id: Option<&str> => Option<String>, issue_key: Option<&str> => Option<String>, limit: usize => usize) -> Vec<ActivityRow>;
        get_meta(key: &str => String) -> Option<i64>;
        get_document(id: &str => String) -> Option<DocumentRow>;
        run_snapshot() -> RunSnapshot;
    }
    write {
        /// Allocate the next number of `counter` (starting at 1).
        next_counter(counter: Counter => Counter) -> u32;
        put_issue(issue: &IssueRow => IssueRow) -> ();
        put_topic(topic: &Topic => Topic) -> ();
        put_issue_dependencies(dependencies: &IssueDependencies => IssueDependencies) -> ();
        insert_issue_task(link: &IssueTaskLink => IssueTaskLink) -> ();
        delete_issue_tasks(issue_key: &str => String, role: &str => String) -> ();
        insert_run(run: &RunRow => RunRow, state: &RunStateRow => RunStateRow) -> ();
        put_run_state(run_id: &str => String, state: &RunStateRow => RunStateRow) -> ();
        insert_session(s: &SessionRow => SessionRow) -> ();
        end_session(id: &str => String, now: &str => String) -> ();
        heartbeat(id: &str => String, now: &str => String, lease_until: &str => String) -> ();
        insert_claim(c: &ClaimRow => ClaimRow) -> ();
        set_claim_expiry(claim_id: &str => String, expires_at: &str => String) -> ();
        release_claims(run_id: &str => String, stage: &str => String, now: &str => String) -> ();
        record_activity(at: &str => String, actor: &str => String, issue_key: Option<&str> => Option<String>, run_id: Option<&str> => Option<String>, stage: Option<&str> => Option<String>, action: &str => String, payload: Option<&str> => Option<String>) -> ();
        set_run_base_sha(run_id: &str => String, sha: &str => String) -> ();
        insert_run_note(n: &RunNoteRow => RunNoteRow) -> ();
        put_product_pin(pin: &ProductPinRow => ProductPinRow) -> ();
        insert_telemetry_event(e: &TelemetryEventRow => TelemetryEventRow) -> ();
        set_meta(key: &str => String, value: i64 => i64) -> ();
        insert_document(doc: &DocumentRow => DocumentRow) -> ();
    }
}

/// Version of the state-db contract: changes whenever the schema text or the
/// op list changes, so client and host must come from the same storage code
/// (ADR-042 Decision 4, CollabI17).
pub fn schema_version() -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for part in std::iter::once(crate::sqlite::SCHEMA).chain(OP_NAMES.iter().copied()) {
        for b in part.bytes().chain(std::iter::once(0)) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{h:016x}")
}
