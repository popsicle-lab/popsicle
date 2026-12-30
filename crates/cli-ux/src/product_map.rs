//! The product map: product, capability, promise, rule, clause and what the
//! last acceptance found (PDR-024).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use storage::WorkspaceError;

use crate::intent_artifacts::ClauseState;

/// How a clause, a rule or a promise is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// No acceptance ever reported it: neither passed nor failed.
    NoEvidence,
    Holds,
    Violated,
    Unproven,
}

/// What the last acceptance that looked at a clause found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    pub state: ClauseState,
    pub run_id: String,
    pub commit: String,
    /// The worktree had changes the commit does not have.
    pub dirty: bool,
}

/// Where the checkout is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Head {
    pub commit: Option<String>,
    pub dirty: bool,
}

/// `(how to show it, whether the finding is about the current commit)`.
pub fn show(_found: Option<&Found>, _head: &Head) -> (Shown, bool) {
    (Shown::NoEvidence, true)
}

/// The verdict over several clauses; `None` over none.
pub fn summarize(_counts: &BTreeMap<Shown, u32>) -> Option<Shown> {
    None
}

/// Rules under promises and the rest, as `<file>#<rule>`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Placed {
    pub promised: Vec<String>,
    pub unclassified: Vec<String>,
}

pub fn place(_symbols: &Value) -> Result<Placed, WorkspaceError> {
    Err(WorkspaceError::InvalidState(
        "product-map:not there yet".into(),
    ))
}
