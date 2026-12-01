//! Where a checkout's popsicle state lives (ADR-034).
//!
//! The repository keeps only configuration (`.popsicle/project.yaml`, which
//! carries `workspace_id`). Everything else — state db, gate evidence, stage
//! documents, module cache, telemetry — lives in
//! `$POPSICLE_HOME/workspaces/<workspace_id>/`, so every checkout and worktree
//! of one repository shares one state directory. Resolution never calls git.

use std::path::{Path, PathBuf};

use crate::WorkspaceError;

/// `.popsicle/project.yaml` relative to a checkout root.
pub const PROJECT_CONFIG_REL: &str = ".popsicle/project.yaml";

/// `$POPSICLE_HOME`, defaulting to `~/.popsicle`.
pub fn popsicle_home() -> Result<PathBuf, WorkspaceError> {
    if let Some(home) = std::env::var_os("POPSICLE_HOME").filter(|h| !h.is_empty()) {
        return Ok(PathBuf::from(home));
    }
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".popsicle"))
        .ok_or_else(|| WorkspaceError::InvalidState("HOME not set".into()))
}

/// Whether `root` is a popsicle checkout (has `.popsicle/project.yaml`).
pub fn is_checkout_root(root: &Path) -> bool {
    root.join(PROJECT_CONFIG_REL).is_file()
}

/// The `workspace_id` recorded in `root/.popsicle/project.yaml`.
pub fn read_workspace_id(root: &Path) -> Result<String, WorkspaceError> {
    let path = root.join(PROJECT_CONFIG_REL);
    let missing = || {
        WorkspaceError::InvalidState(format!(
            "no-workspace-id:{}:run `popsicle init` to create .popsicle/project.yaml with a workspace_id",
            root.display()
        ))
    };
    let content = std::fs::read_to_string(&path).map_err(|_| missing())?;
    content
        .lines()
        .find_map(|line| line.strip_prefix("workspace_id:"))
        .map(|v| v.trim().trim_matches(|c| c == '"' || c == '\'').to_string())
        .filter(|id| is_valid_workspace_id(id))
        .ok_or_else(missing)
}

/// Ids are used as a directory name: letters, digits, `-` and `_` only.
pub fn is_valid_workspace_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `$POPSICLE_HOME/workspaces/<workspace_id>/` for an id.
pub fn state_dir_for_id(workspace_id: &str) -> Result<PathBuf, WorkspaceError> {
    Ok(popsicle_home()?.join("workspaces").join(workspace_id))
}

/// The state directory of the checkout at `root`.
pub fn state_dir(root: &Path) -> Result<PathBuf, WorkspaceError> {
    state_dir_for_id(&read_workspace_id(root)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkout(yaml: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "storage-wsdir-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join(".popsicle")).unwrap();
        std::fs::write(dir.join(PROJECT_CONFIG_REL), yaml).unwrap();
        dir
    }

    #[test]
    fn reads_top_level_workspace_id() {
        let root = checkout("version: 1\nworkspace_id: 01JABCDEF\nagent:\n  language: en\n");
        assert_eq!(read_workspace_id(&root).unwrap(), "01JABCDEF");
        let quoted = checkout("workspace_id: \"01JQ\"\n");
        assert_eq!(read_workspace_id(&quoted).unwrap(), "01JQ");
    }

    #[test]
    fn missing_or_unsafe_id_is_an_error_pointing_at_init() {
        for yaml in ["version: 1\n", "workspace_id: ''\n", "workspace_id: ../x\n"] {
            let err = read_workspace_id(&checkout(yaml)).unwrap_err().to_string();
            assert!(err.contains("popsicle init"), "{yaml}: {err}");
        }
    }
}
