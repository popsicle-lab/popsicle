//! Records kept as files in the workspace state, which a team synchronizes:
//! questions and events.

use std::path::Path;

use serde::Serialize;
use storage::WorkspaceError;

use crate::workspace::Workspace;

fn io(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

pub(crate) fn read<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>, WorkspaceError> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| io(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
    }
}

pub(crate) fn write(path: &Path, value: &impl Serialize) -> Result<(), WorkspaceError> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(io)?;
    // `.tmp` files are not synchronized.
    let tmp = parent.join(format!(".{}.tmp", ulid::Ulid::generate()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(value).map_err(io)?).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

/// One change at a time to these files on this machine.
pub(crate) fn locked<T>(
    ws: &Workspace,
    f: impl FnOnce() -> Result<T, WorkspaceError>,
) -> Result<T, WorkspaceError> {
    std::fs::create_dir_all(&ws.state).map_err(io)?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(ws.state.join("topics.lock"))
        .map_err(io)?;
    lock.lock().map_err(io)?;
    f()
}
