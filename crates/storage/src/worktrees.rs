//! Who may write in a worktree popsicle made (PDR-023): one run at a time.
//! Kept in the machine registry, because a directory is on one machine; taking
//! and handing over are one transaction. Reading is nobody's business here.

use serde::Serialize;

use crate::machines::Registry;
use crate::WorkspaceError;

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

impl Registry {
    pub fn worktree(&self, _path: &str) -> Result<Option<Worktree>, WorkspaceError> {
        Ok(None)
    }
}
