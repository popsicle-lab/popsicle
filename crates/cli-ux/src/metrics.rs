//! `popsicle metrics`: where the time goes and what comes of it (PDR-027).

use serde::Serialize;

use crate::gate::CheckRecord;

/// A share, always with what it is a share of.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Rate {
    pub numerator: u32,
    pub denominator: u32,
}

impl Rate {
    /// `None` when there is nothing it could be a share of.
    pub fn value(&self) -> Option<f64> {
        None
    }
}

/// One run with the checks recorded for it.
#[derive(Debug, Clone, Default)]
pub struct RunFacts {
    pub run_id: String,
    pub issue: String,
    pub issue_type: String,
    pub product: String,
    pub pipeline: String,
    /// Pack and version; `None`: from before runs were locked to one, or a
    /// pack that can change under its version.
    pub pack: Option<String>,
    pub created_at: i64,
    /// When its last stage completed.
    pub completed_at: Option<i64>,
    pub checks: Vec<CheckRecord>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub executions: u32,
    pub reused: u32,
}

pub fn tally(_runs: &[RunFacts]) -> Tally {
    Tally::default()
}

pub fn first_pass(_runs: &[RunFacts]) -> Rate {
    Rate::default()
}

/// Failures that were followed by a pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Retries {
    /// It took another commit.
    pub rework: u32,
    /// The same commit passed without a change.
    pub unstable: u32,
    /// With uncommitted changes nobody can tell.
    pub unclear: u32,
}

pub fn retries(_runs: &[RunFacts]) -> Retries {
    Retries::default()
}

/// What completed runs of one pipeline and issue type under one pack look like.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Difference {
    pub first_pass: Option<f64>,
}

/// The difference between two sets of runs, or why there is none to tell.
pub fn compare(_before: &[RunFacts], _after: &[RunFacts]) -> Result<Difference, String> {
    Err("not there yet".into())
}
