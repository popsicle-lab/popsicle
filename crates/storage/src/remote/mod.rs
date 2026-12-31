//! Team mode (ADR-042): the engine runs on the client, the state db and the
//! state files live on a host. This module holds the wire types, the host
//! core ([`Host`]: transaction leases, op execution, file store) and the HTTP
//! client ([`RemoteStore`]).
//!
//! Endpoints (all under `/v1/store/{workspace_id}`):
//!
//! | Method | Path | Body → Reply |
//! |---|---|---|
//! | GET | `/info` | → [`Info`] |
//! | POST | `` (create) | → [`Info`] |
//! | POST | `/read` | [`crate::StoreOp`] → result |
//! | POST | `/tx` | → `{"tx": id}` |
//! | POST | `/tx/{tx}` | [`crate::StoreOp`] → result |
//! | POST | `/tx/{tx}/commit`, `/tx/{tx}/rollback` | → `{}` |
//! | GET | `/files?since=<seq>` | → `[FileMeta]` |
//! | GET | `/files/<path>` | → bytes (`ETag: <sha256>`) |
//! | PUT | `/files/<path>` | bytes, `If-Match: <sha256>\|none` → [`FileMeta`]; 409 [`ErrorBody`] on a stale base |
//!
//! Errors are [`ErrorBody`] with a matching HTTP status.

mod client;
pub mod config;
pub mod held;
mod host;

pub use client::{share_answers, ReadChannel, RemoteStore, TxChannel};
pub use host::{Host, HostError, IfMatch};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::WorkspaceError;

/// `GET /info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    pub workspace_id: String,
    /// [`crate::schema_version`] of the host's storage code.
    pub schema_version: String,
    /// Changes whenever a transaction commits or a file is written.
    pub data_version: u64,
    /// Host implementation and version, e.g. `popsicle-team 0.1.0`.
    pub server: String,
}

/// One synced state file (`artifacts/**`, `runs/*.evidence.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMeta {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    /// Monotonic per workspace; `GET /files?since=<seq>` returns newer ones.
    pub seq: u64,
    pub updated_at: String,
    pub updated_by: String,
}

/// Error reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// `not_found` | `invalid_state` | `io` | `busy` | `conflict` | `auth` | `bad_request`
    pub kind: String,
    pub message: String,
}

impl ErrorBody {
    pub fn http_status(&self) -> u16 {
        match self.kind.as_str() {
            "not_found" => 404,
            "busy" | "conflict" => 409,
            "auth" => 401,
            "bad_request" => 400,
            "invalid_state" => 422,
            _ => 500,
        }
    }

    pub fn from_workspace(e: &WorkspaceError) -> Self {
        let (kind, message) = match e {
            WorkspaceError::NotFound(m) => ("not_found", m),
            WorkspaceError::InvalidState(m) => ("invalid_state", m),
            WorkspaceError::Io(m) => ("io", m),
        };
        Self {
            kind: kind.into(),
            message: message.clone(),
        }
    }

    pub fn into_workspace(self) -> WorkspaceError {
        match self.kind.as_str() {
            "not_found" => WorkspaceError::NotFound(self.message),
            "invalid_state" => WorkspaceError::InvalidState(self.message),
            "busy" => WorkspaceError::InvalidState(format!("team-busy:{}", self.message)),
            "conflict" => WorkspaceError::InvalidState(format!("sync-conflict:{}", self.message)),
            "auth" => WorkspaceError::InvalidState(format!(
                "team-auth:{}:check the token (`popsicle team connect <url> --token <t>` or POPSICLE_TEAM_TOKEN)",
                self.message
            )),
            _ => WorkspaceError::Io(self.message),
        }
    }
}

/// Lowercase hex sha256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `path` (relative, `/`-separated) is a synced state file.
pub fn is_synced_path(path: &str) -> bool {
    let safe = !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && path
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..");
    safe && (path.starts_with("artifacts/")
        || (path.starts_with("runs/")
            && path.ends_with(".evidence.json")
            && path.matches('/').count() == 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synced_paths_are_artifacts_and_evidence_only() {
        assert!(is_synced_path("artifacts/01R/doc-1.prd.md"));
        assert!(is_synced_path("artifacts/01R/evidence/check.log"));
        assert!(is_synced_path("runs/01R.evidence.json"));
        for bad in [
            "state.db",
            "runs/x/y.evidence.json",
            "runs/a.json",
            "artifacts/../state.db",
            "/artifacts/x",
            "artifacts//x",
            "cache/modules/x",
            "",
        ] {
            assert!(!is_synced_path(bad), "{bad}");
        }
    }
}
