//! `popsicle cache`: what is stored on this machine, and removing what can be
//! made again (PDR-029).

use std::path::{Path, PathBuf};

use serde::Serialize;
use storage::WorkspaceError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub path: PathBuf,
    pub bytes: u64,
    pub cleanable: bool,
}

pub fn survey(_home: &Path) -> Result<Vec<Item>, WorkspaceError> {
    Ok(Vec::new())
}

/// Remove what can be made again and nobody uses; returns what that was.
pub fn clean(home: &Path, _dry_run: bool) -> Result<Vec<Item>, WorkspaceError> {
    survey(home)
}
