//! # storage
//!
//! Persistence: the SQLite state db (row-level transactions, ADR-033), workspace
//! state-directory resolution (ADR-034), and row types shared with
//! `artifact-system` / `skill-runtime`.

mod document_row;
mod memory_store;
mod sqlite;
pub mod time;
mod workspace;
pub mod workspace_dir;

pub use document_row::DocumentRow;
pub use memory_store::{MemoryDocumentStore, StoreError};
pub use sqlite::{Counter, SqliteStateDb, StateRead, WriteTx};
pub use workspace::{
    ActivityRow, ClaimRow, DocCheckRow, DocCreateRow, IssueRow, IssueTaskLink, PipelineStatusRow,
    ProductPinRow, RunNoteRow, RunRow, RunStartRow, RunStateRow, SessionRow, StageCompleteRow,
    StageRow, TelemetryEventRow, WorkspaceError, WorkspaceStore,
};
