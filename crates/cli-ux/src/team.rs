//! Team mode on this machine (ADR-042): connection config, tokens, and the
//! state-file sync between `<state_dir>/{artifacts,runs}` and the host.
//!
//! - `<state_dir>/team.json`, `$POPSICLE_HOME/team-tokens.json` — see
//!   [`storage::remote::config`].
//! - `<state_dir>/sync.json` — pull cursor, the sha each file was last synced
//!   at (its base), and unresolved conflicts.
//!
//! Every command pulls before it runs and pushes after (CollabI18: a file
//! changed on both sides is never overwritten; the host's copy is saved as
//! `<path>.theirs` and the conflict blocks commands until `team resolve`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use storage::remote::config::{self, TeamConfig};
use storage::remote::{is_synced_path, sha256_hex, RemoteStore};
use storage::{StateRead, WorkspaceError};

use crate::workspace::Workspace;
use crate::{CliError, CommandResponse};

const SYNC_FILE: &str = "sync.json";
/// The personal-edition db a checkout had before `team connect`.
pub const PRE_TEAM_DB: &str = "state.db.before-team";

/// `popsicle team …`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamAction {
    Connect { url: String, token: Option<String> },
    Status,
    Sync,
    Resolve { path: String, keep_mine: bool },
    Disconnect,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Base {
    sha256: String,
    size: u64,
    mtime_ns: u128,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SyncState {
    cursor: u64,
    files: BTreeMap<String, Base>,
    conflicts: BTreeSet<String>,
}

pub fn load_config(state: &Path) -> Option<TeamConfig> {
    config::load_config(state)
}

fn io_err(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

fn workspace_id(ws: &Workspace) -> String {
    config::workspace_id_of(&ws.state)
}

/// A client for the workspace's host (no network yet).
pub fn open_remote(ws: &Workspace, cfg: &TeamConfig) -> Result<RemoteStore, WorkspaceError> {
    config::open(&ws.state, cfg)
}

fn load_sync(ws: &Workspace) -> SyncState {
    fs::read_to_string(ws.state.join(SYNC_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// A temp path next to `path`, unique per process and call.
fn tmp_path(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    PathBuf::from(format!(
        "{}.{}-{}.tmp",
        path.display(),
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ))
}

/// Serialize sync of one state directory across threads and processes
/// (`sync.json` is read-modify-write; parallel UI requests and agents
/// would otherwise lose each other's bases).
fn with_sync_lock<T>(
    ws: &Workspace,
    f: impl FnOnce() -> Result<T, WorkspaceError>,
) -> Result<T, WorkspaceError> {
    fs::create_dir_all(&ws.state).map_err(io_err)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(ws.state.join("sync.lock"))
        .map_err(io_err)?;
    lock.lock().map_err(io_err)?;
    let out = f();
    let _ = lock.unlock();
    out
}

fn save_sync(ws: &Workspace, st: &SyncState) -> Result<(), WorkspaceError> {
    let json = serde_json::to_string(st).map_err(io_err)?;
    let path = ws.state.join(SYNC_FILE);
    let tmp = tmp_path(&path);
    fs::write(&tmp, json).map_err(io_err)?;
    fs::rename(&tmp, &path).map_err(io_err)
}

fn stamp(path: &Path) -> Option<(u64, u128)> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((meta.len(), mtime))
}

fn base_of(path: &Path, sha256: String) -> Base {
    let (size, mtime_ns) = stamp(path).unwrap_or_default();
    Base {
        sha256,
        size,
        mtime_ns,
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), WorkspaceError> {
    fs::create_dir_all(path.parent().expect("state file has a parent")).map_err(io_err)?;
    let tmp = tmp_path(path);
    fs::write(&tmp, bytes).map_err(io_err)?;
    fs::rename(&tmp, path).map_err(io_err)
}

fn side_path(path: &Path, side: &str) -> PathBuf {
    PathBuf::from(format!("{}.{side}", path.display()))
}

/// Synced files present locally, as (relative path, absolute path).
fn local_files(ws: &Workspace) -> Vec<(String, PathBuf)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let mut abs = Vec::new();
    walk(&ws.state.join("artifacts"), &mut abs);
    walk(&ws.state.join("runs"), &mut abs);
    abs.into_iter()
        .filter_map(|p| {
            let rel = p
                .strip_prefix(&ws.state)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            let side = [".theirs", ".mine", ".tmp"]
                .iter()
                .any(|s| rel.ends_with(s));
            (!side && is_synced_path(&rel)).then_some((rel, p))
        })
        .collect()
}

fn conflict_error(conflicts: &BTreeSet<String>) -> WorkspaceError {
    let list: Vec<&str> = conflicts.iter().map(String::as_str).collect();
    WorkspaceError::InvalidState(format!(
        "sync-conflict:{}:changed on this machine and on the host; compare each with its `.theirs` copy in the state directory, then `popsicle team resolve <path> --keep mine|theirs`",
        list.join(",")
    ))
}

/// Bring host changes into the local state directory.
pub fn pull(ws: &Workspace, remote: &RemoteStore) -> Result<(), WorkspaceError> {
    with_sync_lock(ws, || pull_locked(ws, remote))
}

fn pull_locked(ws: &Workspace, remote: &RemoteStore) -> Result<(), WorkspaceError> {
    let mut st = load_sync(ws);
    for meta in remote.list_files(st.cursor)? {
        st.cursor = st.cursor.max(meta.seq);
        let abs = ws.state.join(&meta.path);
        let base = st.files.get(&meta.path).map(|b| b.sha256.clone());
        if base.as_deref() == Some(meta.sha256.as_str()) {
            // The host still has our base (often our own upload): nothing new
            // there; local edits, if any, go out on the next push.
            continue;
        }
        let local = fs::read(&abs).ok().map(|b| sha256_hex(&b));
        if local.as_deref() == Some(meta.sha256.as_str()) {
            st.files
                .insert(meta.path.clone(), base_of(&abs, meta.sha256.clone()));
            continue;
        }
        let bytes = remote.get_file(&meta.path)?;
        if local.is_none() || local == base {
            write_file(&abs, &bytes)?;
            st.files
                .insert(meta.path.clone(), base_of(&abs, meta.sha256));
        } else {
            write_file(&side_path(&abs, "theirs"), &bytes)?;
            st.conflicts.insert(meta.path);
        }
    }
    save_sync(ws, &st)?;
    if st.conflicts.is_empty() {
        Ok(())
    } else {
        Err(conflict_error(&st.conflicts))
    }
}

/// Upload local changes since their base (a stale base is a conflict).
pub fn push(ws: &Workspace, remote: &RemoteStore) -> Result<(), WorkspaceError> {
    with_sync_lock(ws, || push_locked(ws, remote))
}

fn push_locked(ws: &Workspace, remote: &RemoteStore) -> Result<(), WorkspaceError> {
    let mut st = load_sync(ws);
    let mut result = Ok(());
    for (rel, abs) in local_files(ws) {
        if st.conflicts.contains(&rel) {
            continue;
        }
        let base = st.files.get(&rel).cloned();
        let now = stamp(&abs);
        if let (Some(b), Some((size, mtime))) = (&base, now) {
            if b.size == size && b.mtime_ns == mtime {
                continue;
            }
        }
        let Ok(bytes) = fs::read(&abs) else { continue };
        let sha = sha256_hex(&bytes);
        if base.as_ref().is_some_and(|b| b.sha256 == sha) {
            st.files.insert(rel, base_of(&abs, sha));
            continue;
        }
        match remote.put_file(&rel, bytes, base.as_ref().map(|b| b.sha256.as_str())) {
            Ok(meta) => {
                st.files.insert(rel, base_of(&abs, meta.sha256));
            }
            Err(WorkspaceError::InvalidState(m)) if m.starts_with("sync-conflict:") => {
                if let Ok(theirs) = remote.get_file(&rel) {
                    write_file(&side_path(&abs, "theirs"), &theirs)?;
                }
                st.conflicts.insert(rel);
            }
            Err(e) => {
                result = Err(e);
                break;
            }
        }
    }
    save_sync(ws, &st)?;
    result?;
    if st.conflicts.is_empty() {
        Ok(())
    } else {
        Err(conflict_error(&st.conflicts))
    }
}

fn resolve(
    ws: &Workspace,
    remote: &RemoteStore,
    path: &str,
    keep_mine: bool,
) -> Result<String, WorkspaceError> {
    with_sync_lock(ws, || resolve_locked(ws, remote, path, keep_mine))
}

fn resolve_locked(
    ws: &Workspace,
    remote: &RemoteStore,
    path: &str,
    keep_mine: bool,
) -> Result<String, WorkspaceError> {
    let mut st = load_sync(ws);
    let rel = path
        .strip_prefix(&format!("{}/", ws.state.display()))
        .unwrap_or(path)
        .to_string();
    if !st.conflicts.contains(&rel) {
        return Err(WorkspaceError::NotFound(format!(
            "conflict {rel} (current: {})",
            st.conflicts.iter().cloned().collect::<Vec<_>>().join(", ")
        )));
    }
    let abs = ws.state.join(&rel);
    let theirs = remote.get_file(&rel)?;
    let theirs_sha = sha256_hex(&theirs);
    let kept = if keep_mine {
        let mine = fs::read(&abs).map_err(io_err)?;
        let meta = remote.put_file(&rel, mine, Some(&theirs_sha))?;
        st.files.insert(rel.clone(), base_of(&abs, meta.sha256));
        "mine"
    } else {
        if abs.exists() {
            fs::copy(&abs, side_path(&abs, "mine")).map_err(io_err)?;
        }
        write_file(&abs, &theirs)?;
        st.files.insert(rel.clone(), base_of(&abs, theirs_sha));
        "theirs"
    };
    let _ = fs::remove_file(side_path(&abs, "theirs"));
    st.conflicts.remove(&rel);
    save_sync(ws, &st)?;
    Ok(kept.into())
}

fn local_state_counts(ws: &Workspace) -> (usize, usize) {
    let path = ws.db_path();
    if !path.is_file() {
        return (0, 0);
    }
    storage::SqliteStateDb::open(&path)
        .map(|db| {
            (
                db.list_issues().map(|v| v.len()).unwrap_or(0),
                db.list_runs().map(|v| v.len()).unwrap_or(0),
            )
        })
        .unwrap_or((0, 0))
}

fn connect(
    ws: &Workspace,
    url: &str,
    token: Option<&str>,
) -> Result<CommandResponse, WorkspaceError> {
    let url = config::norm_url(url);
    if let Some(t) = token {
        config::save_token(&url, t)?;
    }
    let cfg = TeamConfig {
        url: url.clone(),
        connected_at: storage::time::now_rfc3339(),
    };
    let remote = open_remote(ws, &cfg)?;
    let (issues, runs) = local_state_counts(ws);
    let info = match remote.ensure_schema() {
        Ok(info) => info,
        Err(WorkspaceError::NotFound(_)) if issues + runs > 0 => {
            return Err(WorkspaceError::InvalidState(format!(
                "team-import-required:{}:this machine has local state ({issues} issues, {runs} runs) that the host does not; import it on the host first (`popsicle-team import --workspace {} --from {}`), then rerun `popsicle team connect {url}`",
                workspace_id(ws),
                workspace_id(ws),
                ws.state.display()
            )));
        }
        Err(WorkspaceError::NotFound(_)) => {
            remote.create()?;
            remote.ensure_schema()?
        }
        Err(e) => return Err(e),
    };
    let mut moved = String::new();
    if ws.db_path().is_file() {
        let target = ws.state.join(PRE_TEAM_DB);
        if !target.exists() {
            for suffix in ["", "-wal", "-shm"] {
                let from = PathBuf::from(format!("{}{suffix}", ws.db_path().display()));
                if from.exists() {
                    fs::rename(&from, format!("{}{suffix}", target.display())).map_err(io_err)?;
                }
            }
            moved = target.display().to_string();
        } else {
            fs::remove_file(ws.db_path()).map_err(io_err)?;
        }
    }
    config::save_config(&ws.state, &cfg)?;
    let pulled = pull(ws, &remote);
    let mut fields = BTreeMap::from([
        ("mode".into(), "team".into()),
        ("url".into(), url),
        ("workspace_id".into(), workspace_id(ws)),
        ("server".into(), info.server),
        ("schema_version".into(), info.schema_version),
    ]);
    if !moved.is_empty() {
        fields.insert("local_db_moved_to".into(), moved);
    }
    pulled?;
    push(ws, &remote)?;
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle team status".into()),
        fields,
    })
}

fn status(ws: &Workspace) -> Result<CommandResponse, WorkspaceError> {
    let Some(cfg) = load_config(&ws.state) else {
        return Ok(CommandResponse {
            status: "ok",
            next_step: Some("popsicle team connect <url> --token <token>".into()),
            fields: BTreeMap::from([
                ("mode".into(), "personal".into()),
                ("workspace_id".into(), workspace_id(ws)),
            ]),
        });
    };
    let st = load_sync(ws);
    let mut fields = BTreeMap::from([
        ("mode".into(), "team".into()),
        ("url".into(), cfg.url.clone()),
        ("workspace_id".into(), workspace_id(ws)),
        ("connected_at".into(), cfg.connected_at.clone()),
        ("synced_files".into(), st.files.len().to_string()),
        (
            "conflicts".into(),
            serde_json::to_string(&st.conflicts).unwrap_or_default(),
        ),
    ]);
    let remote = open_remote(ws, &cfg)?;
    let started = Instant::now();
    match remote.info() {
        Ok(info) => {
            fields.insert("reachable".into(), "true".into());
            fields.insert(
                "latency_ms".into(),
                started.elapsed().as_millis().to_string(),
            );
            fields.insert("server".into(), info.server);
            fields.insert(
                "schema_matches".into(),
                (info.schema_version == storage::schema_version()).to_string(),
            );
            fields.insert("data_version".into(), info.data_version.to_string());
            Ok(CommandResponse {
                status: "ok",
                next_step: Some("popsicle issue list".into()),
                fields,
            })
        }
        Err(e) => {
            fields.insert("reachable".into(), "false".into());
            fields.insert("error".into(), e.to_string());
            Ok(CommandResponse {
                status: "failed",
                next_step: Some(unreachable_next(&cfg.url)),
                fields,
            })
        }
    }
}

/// How to get a host back (ADR-042 Decision 6).
pub fn unreachable_next(url: &str) -> String {
    let port = url
        .rsplit(':')
        .next()
        .and_then(|p| p.trim_end_matches('/').parse::<u16>().ok())
        .unwrap_or(4200);
    format!(
        "open the SSH tunnel to the team host (`ssh -N -L {port}:127.0.0.1:{port} <dev-host>`), then `popsicle team status`"
    )
}

fn disconnect(ws: &Workspace) -> Result<CommandResponse, WorkspaceError> {
    let had = ws.state.join(config::TEAM_FILE).exists();
    let _ = fs::remove_file(ws.state.join(config::TEAM_FILE));
    let _ = fs::remove_file(ws.state.join(SYNC_FILE));
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle team status".into()),
        fields: BTreeMap::from([
            ("mode".into(), "personal".into()),
            ("was_connected".into(), had.to_string()),
            (
                "note".into(),
                format!(
                    "this checkout now uses a local state db again (empty unless {} is restored by hand); the host keeps the shared state",
                    PRE_TEAM_DB
                ),
            ),
        ]),
    })
}

fn sync(ws: &Workspace) -> Result<CommandResponse, WorkspaceError> {
    let cfg = load_config(&ws.state).ok_or_else(|| {
        WorkspaceError::InvalidState(
            "team-off:this workspace is not in team mode; run `popsicle team connect <url>`".into(),
        )
    })?;
    let remote = open_remote(ws, &cfg)?;
    remote.ensure_schema()?;
    pull(ws, &remote)?;
    push(ws, &remote)?;
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle team status".into()),
        fields: BTreeMap::from([("synced_files".into(), load_sync(ws).files.len().to_string())]),
    })
}

/// Run a `team` subcommand. These act on this machine's config, so they run
/// without opening the (possibly unreachable) team backend first.
pub fn execute(action: &TeamAction, project: Option<&str>) -> Result<CommandResponse, CliError> {
    let resolved = crate::global_config::resolve_workspace_root(project).map_err(err)?;
    let ws = Workspace::at(resolved.root).map_err(err)?;
    fs::create_dir_all(&ws.state).map_err(|e| err(io_err(e)))?;
    let result = match action {
        TeamAction::Connect { url, token } => connect(&ws, url, token.as_deref()),
        TeamAction::Status => status(&ws),
        TeamAction::Sync => sync(&ws),
        TeamAction::Disconnect => disconnect(&ws),
        TeamAction::Resolve { path, keep_mine } => {
            let cfg = load_config(&ws.state)
                .ok_or_else(|| WorkspaceError::InvalidState("team-off:not in team mode".into()));
            cfg.and_then(|cfg| open_remote(&ws, &cfg))
                .and_then(|remote| resolve(&ws, &remote, path, *keep_mine))
                .map(|kept| CommandResponse {
                    status: "ok",
                    next_step: Some("popsicle team sync".into()),
                    fields: BTreeMap::from([("path".into(), path.clone()), ("kept".into(), kept)]),
                })
        }
    };
    result.map_err(err)
}

fn err(e: WorkspaceError) -> CliError {
    crate::workspace::ws_err(e)
}
