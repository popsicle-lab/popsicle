//! # storage
//!
//! Persistence: the SQLite state db (row-level transactions, ADR-033), workspace
//! state-directory resolution (ADR-034), the machine registry (ADR-044), and row types shared with
//! `artifact-system` / `skill-runtime`.

mod document_row;
pub mod machines;
mod memory_store;
pub mod ops;
pub mod queue;
pub mod remote;
pub mod resources;
mod sqlite;
pub mod ssh_machines;
pub mod time;
pub mod topics;
mod workspace;
pub mod workspace_dir;
pub mod worktrees;

#[cfg(test)]
mod test_dirs;

pub use document_row::DocumentRow;
pub use memory_store::{MemoryDocumentStore, StoreError};
pub use ops::{schema_version, Remote, RunSnapshot, StateRead, StateWrite, StoreOp};
pub use sqlite::{Counter, SqliteStateDb, WriteTx};
pub use workspace::{
    ActivityRow, ClaimRow, DocCheckRow, DocCreateRow, IssueRow, IssueTaskLink, PipelineStatusRow,
    ProductPinRow, RunNoteRow, RunRow, RunStartRow, RunStateRow, SessionRow, StageCompleteRow,
    StageRow, TelemetryEventRow, WorkspaceError, WorkspaceStore,
};
