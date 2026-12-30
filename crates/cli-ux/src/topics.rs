//! Topics: several issues delivered together (PDR-023).

use serde::{Deserialize, Serialize};
use storage::WorkspaceError;

use crate::workspace::{LocalWorkspace, Workspace, WorktreeSpec};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    pub id: String,
}

/// What a joint acceptance came to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Verification {
    pub topic: String,
    pub commit: String,
    /// The checks ran; otherwise the commit had a result already.
    pub executed: bool,
    pub passed: bool,
    /// Issues whose stage is completed with this evidence.
    pub completed: Vec<String>,
}

fn missing<T>() -> Result<T, WorkspaceError> {
    Err(WorkspaceError::InvalidState("topic:not there yet".into()))
}

pub fn create(
    _store: &mut LocalWorkspace,
    _title: &str,
    _description: &str,
    _issues: &[String],
) -> Result<Topic, WorkspaceError> {
    missing()
}

pub fn depend(
    _store: &mut LocalWorkspace,
    _key: &str,
    _on: &[String],
) -> Result<Vec<String>, WorkspaceError> {
    missing()
}

pub fn dependencies(_ws: &Workspace, _key: &str) -> Result<Vec<String>, WorkspaceError> {
    missing()
}

/// Start an issue where it belongs: a topic's members share its worktree.
pub fn start(
    _store: &mut LocalWorkspace,
    _key: &str,
    _pipeline: &str,
    _worktree: Option<&str>,
) -> Result<(storage::RunStartRow, Option<WorktreeSpec>), WorkspaceError> {
    missing()
}

/// Make `run_id` the one that writes in the store's worktree. While another
/// run does, only `explicit` hands it over.
pub fn take(
    _store: &mut LocalWorkspace,
    _run_id: &str,
    _explicit: bool,
) -> Result<(), WorkspaceError> {
    missing()
}

pub fn release(_store: &mut LocalWorkspace, _run_id: &str) -> Result<(), WorkspaceError> {
    missing()
}

pub fn add(
    _store: &mut LocalWorkspace,
    _id: &str,
    _issue: &str,
    _alone: bool,
) -> Result<Topic, WorkspaceError> {
    missing()
}

pub fn verify(
    _store: &mut LocalWorkspace,
    _id: &str,
    _wait: bool,
) -> Result<Verification, WorkspaceError> {
    missing()
}
