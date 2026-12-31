//! Team-mode connection config on this machine (ADR-042 Decision 8), shared
//! by every crate that touches the state db (cli-ux, telemetry).
//!
//! - `<state_dir>/team.json` — the host URL; its presence turns team mode on.
//! - `$POPSICLE_HOME/team-tokens.json` — tokens by host URL (0600);
//!   `POPSICLE_TEAM_TOKEN` takes precedence.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::RemoteStore;
use crate::WorkspaceError;

pub const TEAM_FILE: &str = "team.json";
const TOKENS_FILE: &str = "team-tokens.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamConfig {
    pub url: String,
    pub connected_at: String,
}

pub fn load_config(state_dir: &Path) -> Option<TeamConfig> {
    fs::read_to_string(state_dir.join(TEAM_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

pub fn save_config(state_dir: &Path, cfg: &TeamConfig) -> Result<(), WorkspaceError> {
    let json = serde_json::to_string_pretty(cfg).map_err(io_err)?;
    write_private(&state_dir.join(TEAM_FILE), &json)
}

fn io_err(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

/// Write `content` readable by the owner only.
pub fn write_private(path: &Path, content: &str) -> Result<(), WorkspaceError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    fs::write(path, content).map_err(io_err)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(io_err)?;
    }
    Ok(())
}

fn tokens_path() -> Result<PathBuf, WorkspaceError> {
    Ok(crate::workspace_dir::popsicle_home()?.join(TOKENS_FILE))
}

fn load_tokens() -> BTreeMap<String, String> {
    tokens_path()
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn norm_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

pub fn token_for(url: &str) -> Option<String> {
    std::env::var("POPSICLE_TEAM_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| load_tokens().get(&norm_url(url)).cloned())
}

pub fn save_token(url: &str, token: &str) -> Result<(), WorkspaceError> {
    let mut tokens = load_tokens();
    tokens.insert(norm_url(url), token.trim().to_string());
    let json = serde_json::to_string_pretty(&tokens).map_err(io_err)?;
    write_private(&tokens_path()?, &json)
}

/// This machine's name in the host's audit log.
pub fn host_label() -> String {
    std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "unknown-host".into())
}

/// Below a state directory: what the host answered (PDR-029). It can be
/// removed at any time.
pub const HELD_ANSWERS: &str = "cache/team";

/// The workspace id of a state directory (its directory name).
pub fn workspace_id_of(state_dir: &Path) -> String {
    state_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A client for the host (no network yet).
pub fn open(state_dir: &Path, cfg: &TeamConfig) -> Result<RemoteStore, WorkspaceError> {
    let token = token_for(&cfg.url).ok_or_else(|| {
        WorkspaceError::InvalidState(format!(
            "team-auth:{}:no token for this host; run `popsicle team connect {} --token <token>` or set POPSICLE_TEAM_TOKEN",
            cfg.url, cfg.url
        ))
    })?;
    let session = std::env::var("POPSICLE_SESSION")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(
        RemoteStore::new(&cfg.url, &workspace_id_of(state_dir), &token)
            .with_identity(&host_label(), session.as_deref())
            .with_held_answers(&state_dir.join(HELD_ANSWERS)),
    )
}

/// The team store of `state_dir`, when the workspace is in team mode.
pub fn team_store(state_dir: &Path) -> Result<Option<RemoteStore>, WorkspaceError> {
    load_config(state_dir)
        .map(|cfg| open(state_dir, &cfg))
        .transpose()
}

/// The state of one state directory: its local db, or its team host.
pub enum StateHandle {
    Local(crate::SqliteStateDb),
    Team(RemoteStore),
}

impl StateHandle {
    /// Open the state of `state_dir`: the team host when `team.json` exists,
    /// else the local `state.db` (`None` when neither exists yet).
    pub fn open(state_dir: &Path) -> Result<Option<Self>, WorkspaceError> {
        if let Some(remote) = team_store(state_dir)? {
            return Ok(Some(Self::Team(remote)));
        }
        let db = state_dir.join("state.db");
        if !db.is_file() {
            return Ok(None);
        }
        Ok(Some(Self::Local(crate::SqliteStateDb::open(&db)?)))
    }

    pub fn read<T>(
        &self,
        f: impl FnOnce(&dyn crate::StateRead) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        match self {
            Self::Local(db) => f(db),
            Self::Team(remote) => f(&remote.reader()),
        }
    }

    pub fn write<T>(
        &mut self,
        f: impl FnOnce(&dyn crate::StateWrite) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        match self {
            Self::Local(db) => db.write(|tx| f(tx)),
            Self::Team(remote) => remote.write(f),
        }
    }
}
