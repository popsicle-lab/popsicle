//! `popsicle cache`: what is stored on this machine, and removing what can be
//! made again (PDR-029).
//!
//! State, documents and evidence are records, not a cache: they are listed
//! with their size and never removed. Neither are worktrees, which may hold
//! work nobody committed; the command to remove one is given instead.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use storage::machines::Registry;
use storage::{SqliteStateDb, StateRead, WorkspaceError};

use crate::workspace::{ws_err, RootEntry};
use crate::{CliError, CommandResponse};

pub const USAGE: &str = "popsicle cache | cache clean [--dry-run]";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheAction {
    Show,
    Clean { dry_run: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Answers of the team host, and what earlier versions kept.
    Copies,
    /// A workspace without issues, runs, documents or a checkout.
    EmptyWorkspace,
    Pack,
    /// Where background checks run.
    Checkout,
    Records,
    Worktree,
}

/// Why something stays.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "by", rename_all = "snake_case")]
pub enum Kept {
    Record,
    /// Runs, projects or a job that use it.
    InUse(String),
    /// popsicle made it and no run writes there now. It is for a person to
    /// remove, with this command.
    ByHand(String),
    /// Someone else made it, so nothing is known about who works there.
    NotOurs,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub kind: Kind,
    /// Project, or name of the pack.
    pub what: String,
    pub path: PathBuf,
    pub bytes: u64,
    pub cleanable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kept: Option<Kept>,
}

/// Younger than this, something may still be in the making.
const SETTLED: Duration = Duration::from_secs(3600);

fn io(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

/// Bytes below `path`. Links are not followed.
fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    entries(path).iter().map(|p| size(p)).sum()
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut all: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    all.sort();
    all
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

struct State {
    dir: PathBuf,
    roots: Vec<RootEntry>,
}

impl State {
    fn label(&self) -> String {
        let main = self.roots.iter().find(|r| r.kind == "checkout");
        main.or(self.roots.first())
            .map_or_else(|| name(&self.dir), |r| r.name.clone())
    }

    /// Nothing was ever recorded in it and no checkout belongs to it.
    fn is_empty(&self) -> bool {
        // Of `runs`, made with the workspace: opening the db to look into it
        // changes the directory itself.
        let settled = || {
            let made = fs::metadata(self.dir.join("runs")).ok()?.modified().ok()?;
            Some(made.elapsed().ok()? > SETTLED)
        };
        let db = self.dir.join("state.db");
        // What cannot be read is not known to be empty.
        let no_rows = || -> Option<bool> {
            let db = SqliteStateDb::open(&db).ok()?;
            Some(db.list_issues().ok()?.is_empty() && db.list_runs().ok()?.is_empty())
        };
        let known = ["roots.json", "runs", "artifacts", "cache", "topics.lock"];
        let only_known = entries(&self.dir)
            .iter()
            .all(|p| known.contains(&&*name(p)) || name(p).starts_with("state.db"));
        only_known
            && settled() == Some(true)
            && !self.dir.join("state.db.before-team").exists()
            && self.roots.iter().all(|r| !Path::new(&r.path).exists())
            && ["runs", "artifacts"]
                .iter()
                .all(|d| size(&self.dir.join(d)) == 0 && entries(&self.dir.join(d)).is_empty())
            && (!db.exists() || no_rows() == Some(true))
    }

    /// Digests of packs a run is locked to or a project chose; `None` when
    /// one of these files cannot be read.
    fn pack_digests(&self) -> Option<Vec<String>> {
        let artifacts = self.dir.join("artifacts");
        let chosen = artifacts.join("_packs");
        let runs = entries(&artifacts).into_iter().map(|d| d.join("pack.json"));
        let files = runs
            .chain([chosen.join("default.json")])
            .chain(entries(&chosen.join("issues")))
            .chain(entries(&chosen.join("topics")))
            .filter(|p| p.is_file());
        let mut out = Vec::new();
        for file in files {
            let v: serde_json::Value = json(&file)?;
            let digest = v["pack"]["digest"].as_str().or(v["digest"].as_str());
            out.extend(digest.map(str::to_string));
        }
        Some(out)
    }
}

/// Everything popsicle stores below `home`, and its worktrees.
pub fn survey(home: &Path) -> Result<Vec<Item>, WorkspaceError> {
    let states: Vec<State> = entries(&home.join("workspaces"))
        .into_iter()
        .filter(|d| d.is_dir())
        .map(|dir| State {
            roots: json(&dir.join("roots.json")).unwrap_or_default(),
            dir,
        })
        .collect();
    let mut items = Vec::new();
    let mut add = |kind, what: String, path: PathBuf, kept: Option<Kept>| {
        items.push(Item {
            kind,
            what,
            bytes: 0,
            cleanable: kept.is_none(),
            path,
            kept,
        })
    };
    for state in &states {
        if state.is_empty() {
            add(Kind::EmptyWorkspace, state.label(), state.dir.clone(), None);
            continue;
        }
        let cache = state.dir.join("cache");
        if cache.is_dir() {
            add(Kind::Copies, state.label(), cache, None);
        }
        add(
            Kind::Records,
            state.label(),
            state.dir.clone(),
            Some(Kept::Record),
        );
    }
    packs(home, &states, &mut add);
    checkouts(home, &states, &mut add);
    worktrees(home, &states, &mut add)?;
    measure(&mut items);
    Ok(items)
}

type Add<'a> = dyn FnMut(Kind, String, PathBuf, Option<Kept>) + 'a;

fn packs(home: &Path, states: &[State], add: &mut Add) {
    let mut users: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut unreadable = None;
    for state in states {
        match state.pack_digests() {
            Some(all) => {
                for digest in all {
                    let of = users.entry(digest.chars().take(16).collect()).or_default();
                    if !of.contains(&state.label()) {
                        of.push(state.label());
                    }
                }
            }
            None => unreadable = Some(state.label()),
        }
    }
    for pack in entries(&home.join("packs")) {
        for content in entries(&pack).into_iter().filter(|p| p.is_dir()) {
            let digest = name(&content);
            let what = format!("{} {digest}", name(&pack));
            let kept = match (users.get(&digest), &unreadable) {
                _ if crate::packs::is_built_in(&digest) => Some("this popsicle".to_string()),
                (Some(of), _) => Some(of.join(", ")),
                (None, Some(of)) => Some(of.clone()),
                (None, None) => None,
            };
            add(Kind::Pack, what, content, kept.map(Kept::InUse));
        }
    }
}

fn checkouts(home: &Path, states: &[State], add: &mut Add) {
    for project in entries(&home.join("checkouts")) {
        let id = name(&project);
        let what = states
            .iter()
            .find(|s| name(&s.dir) == id)
            .map_or(id, State::label);
        for dir in entries(&project).into_iter().filter(|p| p.is_dir()) {
            let kept = match lock_of(&dir) {
                Some(_free) => None,
                None => Some(Kept::InUse("a background check".into())),
            };
            add(Kind::Checkout, what.clone(), dir, kept);
        }
    }
}

/// The lock of a checkout of the queue, when no job has it.
fn lock_of(checkout: &Path) -> Option<fs::File> {
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(checkout.with_extension("lock"))
        .ok()?;
    lock.try_lock().ok().map(|()| lock)
}

fn worktrees(home: &Path, states: &[State], add: &mut Add) -> Result<(), WorkspaceError> {
    let registry = Registry::open_existing(home)?;
    for state in states {
        for root in state.roots.iter().filter(|r| r.kind == "worktree") {
            let path = PathBuf::from(&root.path);
            if !path.is_dir() {
                continue;
            }
            let real = fs::canonicalize(&path).unwrap_or(path.clone());
            let ours = match &registry {
                Some(r) => r.worktree(&real.display().to_string())?,
                None => None,
            };
            let kept = match ours.map(|t| t.holder) {
                None => Kept::NotOurs,
                Some(Some(h)) => Kept::InUse(h.issue_key),
                Some(None) => Kept::ByHand(format!("git worktree remove '{}'", path.display())),
            };
            add(Kind::Worktree, state.label(), path, Some(kept));
        }
    }
    Ok(())
}

/// Sizes, several at a time: a worktree can hold a million files. A thing
/// inside another one counts there only.
fn measure(items: &mut [Item]) {
    let paths: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let sizes: Vec<(usize, u64)> = std::thread::scope(|s| {
        let all: Vec<_> = (0..8)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        match paths.get(n) {
                            Some(p) => out.push((n, size(p))),
                            None => return out,
                        }
                    }
                })
            })
            .collect();
        all.into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    for (n, bytes) in &sizes {
        items[*n].bytes = *bytes;
    }
    let inside: Vec<u64> = paths
        .iter()
        .map(|outer| {
            let inner = paths.iter().zip(items.iter());
            inner
                .filter(|(p, _)| *p != outer && p.starts_with(outer))
                .map(|(_, i)| i.bytes)
                .sum()
        })
        .collect();
    for (item, inside) in items.iter_mut().zip(inside) {
        item.bytes = item.bytes.saturating_sub(inside);
    }
}

/// Remove what can be made again and nobody uses; returns what that was.
pub fn clean(home: &Path, dry_run: bool) -> Result<Vec<Item>, WorkspaceError> {
    let mut removed = Vec::new();
    for item in survey(home)?.into_iter().filter(|i| i.cleanable) {
        // A job can have taken it since; it waits for this lock from here on.
        let _lock = match item.kind {
            Kind::Checkout => match lock_of(&item.path) {
                Some(lock) => Some(lock),
                None => continue,
            },
            _ => None,
        };
        if !dry_run {
            fs::remove_dir_all(&item.path)
                .map_err(|e| io(format!("{}: {e}", item.path.display())))?;
            if item.kind == Kind::Pack {
                let _ = fs::remove_file(item.path.with_extension("json"));
            }
        }
        removed.push(item);
    }
    Ok(removed)
}

/// `args[0]` is `cache`.
pub fn parse(args: &[String]) -> Result<CacheAction, CliError> {
    let args: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    match args[..] {
        [] => Ok(CacheAction::Show),
        ["clean"] => Ok(CacheAction::Clean { dry_run: false }),
        ["clean", "--dry-run"] => Ok(CacheAction::Clean { dry_run: true }),
        _ => Err(CliError::actionable(
            "invalid-args",
            args.join(" "),
            USAGE,
            "cache takes nothing, or `clean [--dry-run]`",
        )),
    }
}

pub fn execute(action: &CacheAction) -> Result<CommandResponse, CliError> {
    let home = crate::global_config::global_home().map_err(ws_err)?;
    let (key, items, next) = match action {
        CacheAction::Show => {
            let items = survey(&home).map_err(ws_err)?;
            let any = items.iter().any(|i| i.cleanable);
            let next = any.then(|| "popsicle cache clean --dry-run".to_string());
            ("items", items, next)
        }
        CacheAction::Clean { dry_run } => {
            let next = dry_run.then(|| "popsicle cache clean".to_string());
            let key = if *dry_run { "would_remove" } else { "removed" };
            (key, clean(&home, *dry_run).map_err(ws_err)?, next)
        }
    };
    let cleanable: u64 = items.iter().filter(|i| i.cleanable).map(|i| i.bytes).sum();
    let list = serde_json::to_string(&items).unwrap_or_default();
    Ok(CommandResponse {
        status: "ok",
        next_step: next,
        fields: BTreeMap::from([
            (key.to_string(), list),
            ("cleanable_bytes".into(), cleanable.to_string()),
        ]),
    })
}

fn readable(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut n = bytes as f64;
    let mut unit = 0;
    while n >= 1024.0 && unit < 3 {
        n /= 1024.0;
        unit += 1;
    }
    let digits = usize::from(unit > 0 && n < 10.0);
    format!("{n:.digits$} {}", UNITS[unit])
}

/// The terminal form of these responses.
pub fn text(response: &CommandResponse) -> Option<String> {
    let keys = ["items", "would_remove", "removed"];
    let (key, list) = keys
        .iter()
        .find_map(|k| Some((*k, response.fields.get(*k)?)))?;
    response.fields.get("cleanable_bytes")?;
    let items: Vec<serde_json::Value> = serde_json::from_str(list).ok()?;
    let mut out = String::new();
    for i in &items {
        let why = match (i["kept"]["code"].as_str(), i["kept"]["by"].as_str()) {
            (None, _) => "can be removed".to_string(),
            (Some("record"), _) => "records, never removed".into(),
            (_, Some(by)) if i["kept"]["code"] == "in_use" => format!("in use: {by}"),
            (_, Some(command)) => format!("no run writes there; yours to remove: {command}"),
            _ => "not made by popsicle".into(),
        };
        let _ = writeln!(
            out,
            "{:>8}  {:<16} {}  {}\n          {why}",
            readable(i["bytes"].as_u64().unwrap_or(0)),
            i["kind"].as_str().unwrap_or("-").replace('_', " "),
            i["what"].as_str().unwrap_or("-"),
            i["path"].as_str().unwrap_or("-"),
        );
    }
    let total = readable(response.fields["cleanable_bytes"].parse().unwrap_or(0));
    let _ = match key {
        "items" => writeln!(out, "{total} can be removed"),
        "removed" => writeln!(out, "removed {total}"),
        _ => writeln!(out, "would remove {total}"),
    };
    if let Some(next) = &response.next_step {
        let _ = writeln!(out, "next: {next}");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn age(path: &Path) {
        let then = std::time::SystemTime::now() - SETTLED * 2;
        fs::File::open(path).unwrap().set_modified(then).unwrap();
    }

    #[test]
    fn only_a_workspace_nothing_was_recorded_in_is_empty() {
        let home = crate::test_support::unique_temp_path("cache-empty");
        let make = |id: &str| {
            let dir = home.join("workspaces").join(id);
            fs::create_dir_all(dir.join("runs")).unwrap();
            SqliteStateDb::open(&dir.join("state.db")).unwrap();
            put(&dir.join("cache/modules/x"), "old");
            dir
        };
        let (bare, new, used, doc, team) = (
            make("bare"),
            make("new"),
            make("used"),
            make("doc"),
            make("team"),
        );
        let root = home.join("repo");
        fs::create_dir_all(&root).unwrap();
        let roots = serde_json::json!([{"path": root, "name": "repo", "kind": "checkout"}]);
        put(&used.join("roots.json"), &roots.to_string());
        put(&doc.join("artifacts/R/doc.md"), "text");
        put(&team.join("team.json"), "{}");
        for dir in [&bare, &used, &doc, &team] {
            age(&dir.join("runs"));
        }
        let removed = clean(&home, false).unwrap();
        let empty: Vec<_> = removed
            .iter()
            .filter(|i| i.kind == Kind::EmptyWorkspace)
            .map(|i| &i.path)
            .collect();
        assert_eq!(empty, [&bare]);
        assert!(!bare.exists());
        for dir in [&new, &used, &doc, &team] {
            assert!(dir.join("state.db").exists(), "{}", dir.display());
            assert!(!dir.join("cache").exists(), "{}", dir.display());
        }
        assert!(doc.join("artifacts/R/doc.md").exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_dry_run_says_the_same_and_removes_nothing() {
        let home = crate::test_support::unique_temp_path("cache-dry");
        let cache = home.join("workspaces/W/cache/team/1/a.json");
        put(&cache, "12345");
        put(&home.join("workspaces/W/artifacts/R/doc.md"), "1234567");
        let would = clean(&home, true).unwrap();
        assert!(cache.exists());
        assert_eq!(would.iter().map(|i| i.bytes).collect::<Vec<_>>(), [5]);
        let all = survey(&home).unwrap();
        let records = all.iter().find(|i| i.kind == Kind::Records).unwrap();
        assert_eq!(records.bytes, 7, "without what is counted on its own");
        assert_eq!(clean(&home, false).unwrap(), would);
        assert!(!cache.exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_pack_is_kept_while_anything_that_may_name_it_is_unreadable() {
        let home = crate::test_support::unique_temp_path("cache-pack");
        let pack = home.join("packs/demo/aaaaaaaaaaaaaaaa");
        put(&pack.join("module.yaml"), "x");
        let lock = home.join("workspaces/W/artifacts/R/pack.json");
        put(&lock, "{");
        assert!(clean(&home, false).unwrap().is_empty());
        put(&lock, r#"{"pack": {"digest": "bbbbbbbbbbbbbbbbbb"}}"#);
        assert_eq!(clean(&home, false).unwrap().len(), 1);
        assert!(!pack.exists());
        fs::remove_dir_all(home).unwrap();
    }
}
