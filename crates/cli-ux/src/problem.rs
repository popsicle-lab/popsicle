//! `popsicle problem`: a failed check as material for whoever maintains the
//! tool, without what is nobody else's business (PDR-027).

use std::path::Path;

use storage::WorkspaceError;

/// What must not leave this machine, besides what looks like a secret.
#[derive(Debug, Clone, Default)]
pub struct Private {
    /// Values with what is written instead of them.
    pub values: Vec<(String, String)>,
}

/// Write `texts` (file name, content) to `out`, redacted. Returns how many
/// places were replaced.
pub fn write(
    _private: &Private,
    _texts: &[(&str, String)],
    _out: &Path,
) -> Result<usize, WorkspaceError> {
    Err(WorkspaceError::InvalidState("problem:not there yet".into()))
}
