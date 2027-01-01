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
//! Records are merged instead where both sides changed different things
//! (PDR-029); what they were at the last sync is in `<state_dir>/merge-base`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use storage::remote::config::{self, TeamConfig};
use storage::remote::{is_synced_path, sha256_hex, FileMeta, RemoteStore};
use storage::{StateRead, WorkspaceError};

use crate::merge::{is_record, merge};
use crate::workspace::Workspace;
use crate::{CliError, CommandResponse};

const SYNC_FILE: &str = "sync.json";
/// Data version of the host at which everything was here.
const PULLED_FILE: &str = "sync.version";
const MERGE_BASE_DIR: &str = "merge-base";
/// Files fetched at the same time, and between two saves of what is done.
const FETCH_AT_A_TIME: usize = 16;
const FETCH_BATCH: usize = 256;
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

/// Remember what a record is like on the host, to merge from.
fn keep_base(ws: &Workspace, rel: &str, bytes: &[u8]) -> Result<(), WorkspaceError> {
    if !is_record(rel) {
        return Ok(());
    }
    write_file(&ws.state.join(MERGE_BASE_DIR).join(rel), bytes)
}

/// Join the local version of a record with `theirs`. `false`: it is a
/// conflict. The result counts as edited here, so it goes out next.
fn merged(
    ws: &Workspace,
    st: &mut SyncState,
    rel: &str,
    theirs: &[u8],
) -> Result<bool, WorkspaceError> {
    if !is_record(rel) {
        return Ok(false);
    }
    let base = match st.files.get(rel) {
        // Without the version both started from there is nothing to go by.
        Some(b) => match fs::read(ws.state.join(MERGE_BASE_DIR).join(rel)) {
            Ok(bytes) if sha256_hex(&bytes) == b.sha256 => bytes,
            _ => return Ok(false),
        },
        None => Vec::new(),
    };
    let abs = ws.state.join(rel);
    let done = crate::records::locked(ws, || {
        let mine = fs::read(&abs).map_err(io_err)?;
        match merge(rel, &base, &mine, theirs) {
            Ok(bytes) => write_file(&abs, &bytes).map(|()| true),
            Err(_) => Ok(false),
        }
    })?;
    if done {
        keep_base(ws, rel, theirs)?;
        let edited = Base {
            sha256: sha256_hex(theirs),
            ..Base::default()
        };
        st.files.insert(rel.to_string(), edited);
    }
    Ok(done)
}

/// Bring host changes into the local state directory.
pub fn pull(ws: &Workspace, remote: &RemoteStore) -> Result<(), WorkspaceError> {
    let version = remote.recent_info()?.data_version.to_string();
    let pulled = ws.state.join(PULLED_FILE);
    if fs::read_to_string(&pulled).is_ok_and(|v| v == version) {
        return Ok(());
    }
    with_sync_lock(ws, || {
        pull_locked(ws, remote)?;
        write_file(&pulled, version.as_bytes())
    })
}

/// What a file on the host means for this machine.
fn take_in(
    ws: &Workspace,
    remote: &RemoteStore,
    base: Option<&Base>,
    meta: &FileMeta,
) -> Result<Taken, WorkspaceError> {
    let abs = ws.state.join(&meta.path);
    if base.is_some_and(|b| b.sha256 == meta.sha256) {
        // The host still has our base (often our own upload): nothing new
        // there; local edits, if any, go out on the next push.
        return Ok(Taken::Known);
    }
    let local = fs::read(&abs).ok();
    let local_sha = local.as_deref().map(sha256_hex);
    if local_sha.as_ref() == Some(&meta.sha256) {
        keep_base(ws, &meta.path, &local.unwrap_or_default())?;
        return Ok(Taken::Here(base_of(&abs, meta.sha256.clone())));
    }
    let bytes = remote.get_file(&meta.path)?;
    if local_sha.is_none() || local_sha.as_ref() == base.map(|b| &b.sha256) {
        write_file(&abs, &bytes)?;
        keep_base(ws, &meta.path, &bytes)?;
        return Ok(Taken::Here(base_of(&abs, sha256_hex(&bytes))));
    }
    Ok(Taken::BothChanged(bytes))
}

enum Taken {
    Known,
    Here(Base),
    BothChanged(Vec<u8>),
}

/// [`take_in`] for each of `metas`, several at a time.
fn take_in_all(
    ws: &Workspace,
    remote: &RemoteStore,
    st: &SyncState,
    metas: &[FileMeta],
) -> Vec<Result<Taken, WorkspaceError>> {
    let one = |m: &FileMeta| take_in(ws, remote, st.files.get(&m.path), m);
    if metas.len() < 2 {
        return metas.iter().map(one).collect();
    }
    let share = metas.len().div_ceil(FETCH_AT_A_TIME);
    std::thread::scope(|s| {
        let all: Vec<_> = metas
            .chunks(share)
            .map(|part| s.spawn(move || part.iter().map(one).collect::<Vec<_>>()))
            .collect();
        all.into_iter()
            .flat_map(|h| h.join().expect("a fetching thread panicked"))
            .collect()
    })
}

fn pull_locked(ws: &Workspace, remote: &RemoteStore) -> Result<(), WorkspaceError> {
    let mut st = load_sync(ws);
    let metas = remote.list_files(st.cursor)?;
    for (n, batch) in metas.chunks(FETCH_BATCH).enumerate() {
        if metas.len() > FETCH_BATCH {
            eprintln!("team: {} of {} files checked", n * FETCH_BATCH, metas.len());
        }
        let mut failed = None;
        for (meta, taken) in batch.iter().zip(take_in_all(ws, remote, &st, batch)) {
            match taken {
                Ok(Taken::Known) => {}
                Ok(Taken::Here(base)) => {
                    st.files.insert(meta.path.clone(), base);
                }
                Ok(Taken::BothChanged(theirs)) => {
                    if !merged(ws, &mut st, &meta.path, &theirs)? {
                        write_file(&side_path(&ws.state.join(&meta.path), "theirs"), &theirs)?;
                        st.conflicts.insert(meta.path.clone());
                    }
                }
                Err(e) => failed = failed.or(Some(e)),
            }
            // The next pull lists from here: never past a file that is missing.
            if failed.is_none() {
                st.cursor = st.cursor.max(meta.seq);
            }
        }
        save_sync(ws, &st)?;
        if let Some(e) = failed {
            return Err(e);
        }
    }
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
    let mut changed = false;
    for (rel, abs) in local_files(ws) {
        if st.conflicts.contains(&rel) {
            continue;
        }
        if let (Some(b), Some((size, mtime))) = (st.files.get(&rel), stamp(&abs)) {
            if b.size == size && b.mtime_ns == mtime {
                // Synced before records had a base to merge from.
                if is_record(&rel) && !ws.state.join(MERGE_BASE_DIR).join(&rel).exists() {
                    keep_base(ws, &rel, &fs::read(&abs).map_err(io_err)?)?;
                }
                continue;
            }
        }
        changed = true;
        if let Err(e) = push_file(ws, remote, &mut st, &rel, &abs) {
            result = Err(e);
            break;
        }
    }
    if changed {
        save_sync(ws, &st)?;
    }
    result?;
    if st.conflicts.is_empty() {
        Ok(())
    } else {
        Err(conflict_error(&st.conflicts))
    }
}

/// Upload one changed file; a record someone else changed meanwhile is
/// merged first, which can happen again while it is on its way.
fn push_file(
    ws: &Workspace,
    remote: &RemoteStore,
    st: &mut SyncState,
    rel: &str,
    abs: &Path,
) -> Result<(), WorkspaceError> {
    for _ in 0..5 {
        // From before it is read: what is written meanwhile goes out next time.
        let as_of = stamp(abs).unwrap_or_default();
        let Ok(bytes) = fs::read(abs) else {
            return Ok(());
        };
        let sha = sha256_hex(&bytes);
        let base_with = |sha256: String| Base {
            sha256,
            size: as_of.0,
            mtime_ns: as_of.1,
        };
        let base = st.files.get(rel).map(|b| b.sha256.clone());
        if base.as_ref() == Some(&sha) {
            st.files.insert(rel.to_string(), base_with(sha));
            return keep_base(ws, rel, &bytes);
        }
        match remote.put_file(rel, bytes.clone(), base.as_deref()) {
            Ok(meta) => {
                st.files.insert(rel.to_string(), base_with(meta.sha256));
                return keep_base(ws, rel, &bytes);
            }
            Err(WorkspaceError::InvalidState(m)) if m.starts_with("sync-conflict:") => {
                let theirs = remote.get_file(rel)?;
                if !merged(ws, st, rel, &theirs)? {
                    write_file(&side_path(abs, "theirs"), &theirs)?;
                    st.conflicts.insert(rel.to_string());
                    return Ok(());
                }
            }
            Err(e) => return Err(e),
        }
    }
    Err(WorkspaceError::InvalidState(format!(
        "team-busy:{rel} keeps changing on the host; run the command again"
    )))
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
    keep_base(ws, &rel, &fs::read(&abs).map_err(io_err)?)?;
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
    let _ = fs::remove_file(ws.state.join(PULLED_FILE));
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
