//! # storage
//!
//! Stack-bottom persistence types shared by `artifact-system` and `skill-runtime`
//! (ADR-004: `DocumentRow` 下沉). In-shadow: row types + in-memory store only;
//! SQLite wiring lands with `cli-ux` / legacy cutover.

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
