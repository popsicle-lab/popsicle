//! Results of a check that a GitHub workflow ran (PDR-025).

use std::path::Path;

use serde::{Deserialize, Serialize};
use storage::WorkspaceError;

use crate::gate::{CheckRecord, GateContext};
use crate::github::Host;

/// `checks.<name>.external`: the one workflow whose results count.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalSource {
    /// Path of the workflow file in the repository.
    pub workflow: String,
    /// Artifact with what `popsicle check run` wrote; `{check}` and
    /// `{product}` are filled in.
    #[serde(default = "default_artifact")]
    pub artifact: String,
    /// `popsicle check delegate` may start the workflow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dispatch: bool,
    /// Never run the check here; without an external result, wait.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

fn default_artifact() -> String {
    "popsicle-{check}-{product}".into()
}

/// Where an external result comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub repository: String,
    pub workflow: String,
    pub run_id: u64,
    pub attempt: u64,
    pub url: String,
    pub event: String,
    pub queued_secs: i64,
    pub run_secs: i64,
    pub fetch_secs: i64,
}

fn missing<T>() -> Result<T, WorkspaceError> {
    Err(WorkspaceError::InvalidState(
        "external:not there yet".into(),
    ))
}

/// `popsicle check run`: run the check in this checkout and write the result,
/// its reports and a list of the files to `out`.
pub fn run_check(
    _root: &Path,
    _name: &str,
    _product: &str,
    _base_sha: &str,
    _out: &Path,
) -> Result<CheckRecord, WorkspaceError> {
    missing()
}

/// One run of the workflow and whether it can be taken.
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub run_id: u64,
    pub url: String,
    pub pending: bool,
    /// Why it does not count; `None`: it does.
    pub refused: Option<String>,
    pub record: Option<CheckRecord>,
}

/// The workflow's runs for the commit `ctx` is at, newest first; the first
/// one that counts is taken into the run's evidence.
pub fn collect(
    _host: &dyn Host,
    _ctx: &GateContext,
    _name: &str,
) -> Result<Vec<Candidate>, WorkspaceError> {
    missing()
}

/// Start the workflow for the commit `ctx` is at.
pub fn delegate(_host: &dyn Host, _ctx: &GateContext, _name: &str) -> Result<(), WorkspaceError> {
    missing()
}
