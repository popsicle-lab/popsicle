//! Questions a person has to answer, and what was decided (PDR-026).

use serde::{Deserialize, Serialize};
use storage::WorkspaceError;

use crate::workspace::LocalWorkspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Asked,
    Shelved,
    Decided,
}

/// A question with what is known around it.
#[derive(Debug, Clone, Default)]
pub struct Question {
    pub question: String,
    pub context: String,
    pub options: Vec<String>,
    pub issues: Vec<String>,
    pub not_blocking: bool,
    pub supersedes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub id: String,
    pub standing: Standing,
    /// Which option, from 1.
    pub choice: Option<u32>,
    /// The session that asked also answered.
    pub self_answered: bool,
}

fn missing<T>() -> Result<T, WorkspaceError> {
    Err(WorkspaceError::InvalidState(
        "decision:not there yet".into(),
    ))
}

pub fn ask(
    _store: &LocalWorkspace,
    _question: &Question,
    _session: Option<&str>,
) -> Result<Decision, WorkspaceError> {
    missing()
}

pub fn answer(
    _store: &LocalWorkspace,
    _id: &str,
    _option: u32,
    _by: &str,
    _reason: &str,
    _session: Option<&str>,
) -> Result<Decision, WorkspaceError> {
    missing()
}

/// `until`: when to ask again, in words; `until_issue`: when it is closed.
pub fn shelve(
    _store: &LocalWorkspace,
    _id: &str,
    _reason: &str,
    _until: &str,
    _until_issue: Option<&str>,
) -> Result<Decision, WorkspaceError> {
    missing()
}
