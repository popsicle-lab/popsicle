//! `popsicle mainline`: is the default branch healthy, since when not, and
//! which pull request can go next (PDR-025). It only looks and advises.

use std::collections::BTreeMap;

use serde::Serialize;

/// What is known about one check on one commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Passed,
    Failed,
    /// Canceled, skipped or still running: neither.
    Unknown,
}

/// A commit the default branch went through, by merging or directly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub commit: String,
    pub title: String,
    pub at: String,
    pub pull_request: Option<u64>,
    pub checks: BTreeMap<String, State>,
}

/// One check on the default branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Health {
    pub check: String,
    pub state: State,
    pub last_good: Option<String>,
    pub first_bad: Option<String>,
    /// Steps after the last good one, up to the first bad one.
    pub between: Vec<Step>,
    /// The step that broke it, when it can only have been that one.
    pub blamed: Option<String>,
}

/// `steps` newest first.
pub fn health(_steps: &[Step]) -> Vec<Health> {
    Vec::new()
}

/// An open pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Open {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub branch: String,
    pub head: String,
    pub issues: Vec<String>,
    pub draft: bool,
    /// `None`: not known (yet).
    pub mergeable: Option<bool>,
    pub behind_by: Option<u64>,
    pub checks: BTreeMap<String, State>,
    /// What it has to wait for: `#12`, or an issue without a pull request.
    pub waits_for: Vec<String>,
}

/// Why it should not be merged now; empty: it can be.
pub fn obstacles(_pr: &Open) -> Vec<String> {
    vec!["not there yet".into()]
}
