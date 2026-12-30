//! `popsicle next`: what to do now, whom to wait for, or that nothing is left
//! (PDR-023).

use serde::Serialize;
use storage::WorkspaceError;

use crate::workspace::LocalWorkspace;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub issue: Option<String>,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Next {
    Do(Offer),
    Wait,
    None,
}

pub fn next(
    _store: &LocalWorkspace,
    _topic: Option<&str>,
    _product: Option<&str>,
) -> Result<Next, WorkspaceError> {
    Err(WorkspaceError::InvalidState("topic:not there yet".into()))
}
