//! Workspace persistence trait (ADR-009 Phase 1 TSV → Phase 2 SQLite).

use std::collections::BTreeMap;

use crate::DocumentRow;

/// Errors from workspace-backed stores.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum WorkspaceError {
    NotFound(String),
    InvalidState(String),
    Io(String),
}

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "not found: {id}"),
            Self::InvalidState(msg) => write!(f, "invalid state: {msg}"),
            Self::Io(msg) => write!(f, "io: {msg}"),
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// Issue row persisted in workspace storage.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IssueRow {
    pub key: String,
    pub issue_type: String,
    pub priority: String,
    pub status: String,
    pub title: String,
    /// User-facing product under `products/<product_id>/`.
    pub product_id: String,
    /// Internal spec-lock key (always `product_id` for new issues).
    pub spec_id: String,
    pub pipeline: Option<String>,
    pub description: String,
    /// Paths the issue expects to write (globs, `issue create --scope`, ADR-036).
    pub scope: Vec<String>,
}

/// Many-to-many association between an issue and product tasks (PROJ-43).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct IssueTaskLink {
    pub issue_key: String,
    /// `linked` | `proposed` | `discovered`
    pub role: String,
    pub task_id: Option<String>,
    pub proposed_title: Option<String>,
    pub journey_stage: Option<String>,
    pub source: String,
    pub sort_order: u32,
}

/// Result of starting a pipeline run.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunStartRow {
    pub run_id: String,
    pub spec_locked: bool,
    /// Task / write-scope overlaps with other active runs (ADR-036).
    pub warnings: Vec<String>,
}

/// Run index row persisted in workspace storage (issue ↔ pipeline run link).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunRow {
    pub run_id: String,
    pub issue_key: String,
    pub pipeline_name: String,
    pub spec_id: String,
    pub spec_locked: bool,
    /// Commit the run started from (`issue start`); empty outside git.
    pub base_sha: String,
    /// Branch the run works on (`issue start --worktree`).
    pub branch: Option<String>,
    /// Worktree the run works in (`issue start --worktree`).
    pub worktree_path: Option<String>,
    /// RFC 3339 UTC.
    pub created_at: String,
}

/// One entry of the activity feed (`GET /v1/activity`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ActivityRow {
    pub id: i64,
    pub at: String,
    pub actor: String,
    pub issue_key: Option<String>,
    pub run_id: Option<String>,
    pub stage: Option<String>,
    pub action: String,
    pub payload: Option<String>,
}

/// A progress note on a run (`popsicle run note`, ADR-037).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunNoteRow {
    pub id: i64,
    pub at: String,
    pub run_id: String,
    pub stage: Option<String>,
    pub session_id: Option<String>,
    pub body: String,
}

/// The last promoted commit of a product (ADR-036).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ProductPinRow {
    pub product_id: String,
    pub pinned_sha: String,
    pub updated_at: String,
    pub updated_by_run: Option<String>,
}

/// One telemetry span (ADR-034 Decision 6).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TelemetryEventRow {
    pub id: i64,
    pub at: String,
    pub session_id: Option<String>,
    pub run_id: String,
    pub span: String,
    /// JSON object of span attributes.
    pub payload: String,
}

/// An agent or terminal working on the workspace (ADR-035).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SessionRow {
    pub id: String,
    pub label: String,
    /// Local user (personal edition) or team member.
    pub owner: String,
    pub pid: i64,
    pub host: String,
    pub started_at: String,
    pub last_seen_at: String,
    pub ended_at: Option<String>,
}

/// A lease on one stage of a run held by a session (ADR-035).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ClaimRow {
    pub id: String,
    pub run_id: String,
    pub stage: String,
    pub session_id: String,
    pub claimed_at: String,
    pub expires_at: String,
    pub released_at: Option<String>,
}

/// Pipeline progress of a run (ADR-034: stage state lives in the state db).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RunStateRow {
    /// `run_pending` | `run_in_progress` | `run_completed`
    pub run_status: String,
    pub current_stage_index: i64,
    pub total_stages: i64,
    /// Commit at the last completed stage; empty before the first one.
    pub head_sha: String,
    pub stages: Vec<StageRow>,
}

/// One stage of a run, in pipeline order.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StageRow {
    pub name: String,
    pub status: String,
    pub requires_approval: bool,
    pub approved_at: i64,
    /// RFC 3339 UTC, set when the stage completes.
    pub completed_at: Option<String>,
    /// Commit at completion.
    pub head_sha: Option<String>,
    /// Documents the stage produced.
    pub doc_ids: Vec<String>,
}

/// Snapshot returned by `pipeline_status`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PipelineStatusRow {
    pub run_id: String,
    pub pipeline_name: String,
    pub run_status: String,
    pub current_stage: String,
    pub current_stage_index: i64,
    pub total_stages: i64,
    pub stages: Vec<BTreeMap<String, String>>,
}

/// Result of completing a pipeline stage.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StageCompleteRow {
    pub current_stage: String,
    pub downstream_ready: bool,
}

/// Document create result.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocCreateRow {
    pub doc_id: String,
    pub file_path: String,
    pub artifact_file_exists: bool,
    /// Project preferences surfaced in the CLI response when `inject_on_run` is
    /// enabled. Delivered here (not in artifact frontmatter) because the block
    /// is multi-line and may contain `---`, which would break the artifact's
    /// line-oriented YAML frontmatter.
    pub agent_context: String,
}

/// Result of `doc check` (PDR-001: the checklist replacement).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocCheckRow {
    pub doc_id: String,
    pub file_path: String,
    pub file_exists: bool,
    pub frontmatter_complete: bool,
    pub body_filled: bool,
    pub placeholder_count: u32,
    pub checkboxes_total: u32,
    pub checkboxes_checked: u32,
    /// Guards declared by the document's skill that the document fails.
    pub guard_failures: Vec<String>,
    pub passed: bool,
}

/// Phase 1 (TSV) and Phase 2 (SQLite) backends implement this trait.
pub trait WorkspaceStore {
    fn init(&mut self) -> Result<(), WorkspaceError>;

    #[allow(clippy::too_many_arguments)]
    fn create_issue(
        &mut self,
        issue_type: &str,
        title: &str,
        product_id: &str,
        pipeline: Option<&str>,
        priority: &str,
        description: &str,
        linked_task_ids: &[&str],
        proposed_tasks: &[(String, Option<String>)],
    ) -> Result<IssueRow, WorkspaceError>;

    fn list_issue_tasks(&self, issue_key: &str) -> Result<Vec<IssueTaskLink>, WorkspaceError>;

    /// Add or replace `linked` task associations on an existing issue.
    fn link_issue_tasks(
        &mut self,
        issue_key: &str,
        task_ids: &[&str],
        replace: bool,
        drop_proposed: bool,
    ) -> Result<Vec<IssueTaskLink>, WorkspaceError>;

    fn list_issues(&self) -> Result<Vec<IssueRow>, WorkspaceError>;

    fn get_issue(&self, key: &str) -> Result<IssueRow, WorkspaceError>;

    /// Close an issue. Fails while the issue still has an active (incomplete) run.
    /// Close an issue. Without a completed run, `no_run_reason` must say why.
    fn close_issue(
        &mut self,
        key: &str,
        no_run_reason: Option<&str>,
    ) -> Result<IssueRow, WorkspaceError>;

    fn start_issue(
        &mut self,
        key: &str,
        spec_id: &str,
        pipeline: &str,
    ) -> Result<RunStartRow, WorkspaceError>;

    fn create_doc(
        &mut self,
        skill: &str,
        title: &str,
        run_id: &str,
    ) -> Result<DocCreateRow, WorkspaceError>;

    fn list_docs(&self, run_id: Option<&str>) -> Result<Vec<DocumentRow>, WorkspaceError>;

    fn get_doc(&self, doc_id: &str) -> Result<DocumentRow, WorkspaceError>;

    /// Validate a document artifact: frontmatter, filled body, placeholders, checkboxes.
    fn check_doc(&self, doc_id: &str) -> Result<DocCheckRow, WorkspaceError>;

    fn pipeline_status(&self, run_id: &str) -> Result<PipelineStatusRow, WorkspaceError>;

    fn pipeline_next(&self, run_id: &str) -> Result<String, WorkspaceError>;

    fn complete_stage(
        &mut self,
        stage: &str,
        run_id: &str,
        confirm: bool,
    ) -> Result<StageCompleteRow, WorkspaceError>;
}
