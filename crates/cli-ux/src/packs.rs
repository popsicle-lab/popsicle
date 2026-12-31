//! Packs: skills and pipelines, installed once per `$POPSICLE_HOME` (PDR-021).
//!
//! A pack is a directory with `module.yaml`, `pipelines/` and `skills/`. Each
//! content is kept under its digest and never changed; a run is locked to one
//! of them when it starts. popsicle knows no pack, skill or file type by name:
//! what a stage needs is what its pipeline and skills declare. The pack inside
//! the binary is only the one used when nothing else is chosen.
//!
//! Choices and locks live in the workspace's state directory, so a team shares
//! them; in team mode the content travels with them.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use skill_runtime::PipelineDef;
use storage::remote::sha256_hex;
use storage::time::unix_now;
use storage::WorkspaceError;

use crate::intent_coder_bundle::{extract_embedded_intent_coder, EMBEDDED_INTENT_CODER};
use crate::workspace::{artifacts_rel, Workspace};
use crate::{CliError, CommandResponse};

pub const USAGE: &str = "popsicle pack list | install <directory|git-url> [--ref <r>] | install --built-in | use <pack>[@<version|digest>] [--issue <KEY> | --topic <id>] | use --built-in [--issue <KEY> | --topic <id>] | update <pack> | remove <pack>@<version|digest>";

/// A pack kept in the repository itself (popsicle's own checkout).
const LIVE_REL: &str = "intent-coder";
const MANIFEST: &str = "module.yaml";
/// Below `artifacts/`, which is what a team synchronizes.
const SHARED_REL: &str = "artifacts/_packs";
const LOCK_FILE: &str = "pack.json";

/// Where a pack was installed from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// A directory or git URL.
    pub location: String,
    /// The git ref asked for, and the commit it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
}

/// One pack content. Without a digest it is the repository's own `intent-coder/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

/// What a run was started with (`artifacts/<run>/pack.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunLock {
    pub pack: Lock,
    /// The pipeline as it was, so that the run keeps its stages and gates.
    pub pipeline: String,
    /// It comes from the pack, not from the repository's `.popsicle/pipelines/`.
    pub pipeline_in_pack: bool,
}

/// A pack that can be used: present and unaltered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    pub dir: PathBuf,
    pub lock: Lock,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// Lowest versions it works with, of `popsicle` and `intent`.
    #[serde(default)]
    pub requires: BTreeMap<String, String>,
    /// Issue type → pipeline.
    #[serde(default)]
    pub default_pipelines: BTreeMap<String, String>,
    /// The skill to read before choosing a pipeline.
    #[serde(default)]
    pub start_with: Option<String>,
}

/// An installed content and when it came (`<digest>.json` beside it).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Installed {
    #[serde(flatten)]
    lock: Lock,
    installed_at: i64,
}

fn io(e: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

fn problem(what: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::InvalidState(format!("pack:{what}"))
}

impl Lock {
    /// `name@version (digest)`.
    pub fn label(&self) -> String {
        let id = self
            .digest
            .as_deref()
            .map_or("in this repository", |d| &d[..d.len().min(12)]);
        format!("{}@{} ({id})", self.name, self.version)
    }

    fn reinstall_command(&self) -> String {
        match &self.source {
            None => "popsicle pack install --built-in".into(),
            Some(s) => {
                let at = s.commit.as_ref().or(s.reference.as_ref());
                let at = at.map_or(String::new(), |r| format!(" --ref {r}"));
                format!("popsicle pack install {}{at}", s.location)
            }
        }
    }
}

impl Pack {
    pub fn is_live(&self) -> bool {
        self.lock.digest.is_none()
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.dir.join("skills")
    }

    pub fn pipelines_dir(&self) -> PathBuf {
        self.dir.join("pipelines")
    }

    pub fn manifest(&self) -> Result<Manifest, WorkspaceError> {
        read_manifest(&self.dir)
    }

    pub fn skill(&self, name: &str) -> Result<skill_runtime::LoadedSkill, WorkspaceError> {
        let missing = || {
            problem(format!(
                "{} has no skill `{name}`; use a pack that has it (`popsicle pack list`)",
                self.lock.label()
            ))
        };
        if !is_plain_name(name) {
            return Err(missing());
        }
        let path = self.skills_dir().join(name).join("skill.yaml");
        if !path.is_file() {
            return Err(missing());
        }
        skill_runtime::load_skill(&path)
            .map_err(|e| problem(format!("{}: skill `{name}`: {e}", self.lock.label())))
    }

    /// Every skill `pipeline` names has to be there: what a missing one
    /// declares would otherwise not be checked.
    pub fn require_skills_of(&self, pipeline: &PipelineDef) -> Result<(), WorkspaceError> {
        for name in pipeline.stages.iter().flat_map(|s| s.instruction_skills()) {
            self.skill(name)?;
        }
        Ok(())
    }

    /// `requires`: a name popsicle cannot check is not met.
    pub fn require_dependencies(&self, root: &Path) -> Result<(), WorkspaceError> {
        for (what, wanted) in self.manifest()?.requires {
            let have = match what.as_str() {
                "popsicle" => Some(env!("CARGO_PKG_VERSION").to_string()),
                "intent" => crate::intent_cli::require_intent(root)
                    .ok()
                    .and_then(|bin| crate::intent_cli::intent_version(&bin))
                    .map(|(_, (a, b, c))| format!("{a}.{b}.{c}")),
                _ => None,
            };
            let version = crate::intent_cli::parse_version;
            let met = have
                .as_deref()
                .and_then(version)
                .zip(version(&wanted))
                .is_some_and(|(have, wanted)| have >= wanted);
            if !met {
                return Err(problem(format!(
                    "{} needs {what} {wanted} or newer, found {}",
                    self.lock.label(),
                    have.as_deref().unwrap_or("none")
                )));
            }
        }
        Ok(())
    }
}

/// One path component that stays where it is put.
pub(crate) fn is_plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn read_manifest(dir: &Path) -> Result<Manifest, WorkspaceError> {
    let path = dir.join(MANIFEST);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| problem(format!("{} is not a pack: {MANIFEST}: {e}", dir.display())))?;
    let manifest: Manifest =
        serde_yaml::from_str(&text).map_err(|e| problem(format!("{}: {e}", path.display())))?;
    if !is_plain_name(&manifest.name) || manifest.version.trim().is_empty() {
        return Err(problem(format!(
            "{}: `name` has to be a plain name and `version` must not be empty",
            path.display()
        )));
    }
    Ok(manifest)
}

// ---- content ----

/// Files below `dir` as sorted relative paths. Links are refused: what they
/// point at is not part of the content.
fn files_of(dir: &Path) -> Result<Vec<String>, WorkspaceError> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), WorkspaceError> {
        for entry in std::fs::read_dir(dir).map_err(io)? {
            let entry = entry.map_err(io)?;
            let (path, kind) = (entry.path(), entry.file_type().map_err(io)?);
            if matches!(entry.file_name().to_str(), Some(".git" | ".DS_Store")) {
                continue;
            }
            if kind.is_symlink() {
                return Err(problem(format!(
                    "{} is a link; a pack holds plain files",
                    path.display()
                )));
            }
            if kind.is_dir() {
                walk(base, &path, out)?;
            } else {
                let rel = path.strip_prefix(base).unwrap_or(&path);
                out.push(
                    rel.to_str()
                        .ok_or_else(|| problem(format!("{}: unreadable name", path.display())))?
                        .replace('\\', "/"),
                );
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort();
    Ok(out)
}

/// SHA-256 over every file's path, length and bytes.
fn digest_of(files: impl IntoIterator<Item = (String, Vec<u8>)>) -> String {
    let mut all = Vec::new();
    for (path, bytes) in files {
        all.extend_from_slice(format!("{path}\0{}\0", bytes.len()).as_bytes());
        all.extend_from_slice(&bytes);
    }
    sha256_hex(&all)
}

fn digest_dir(dir: &Path) -> Result<String, WorkspaceError> {
    let files = files_of(dir)?
        .into_iter()
        .map(|rel| {
            let bytes = std::fs::read(dir.join(&rel)).map_err(io)?;
            Ok((rel, bytes))
        })
        .collect::<Result<Vec<_>, WorkspaceError>>()?;
    Ok(digest_of(files))
}

fn copy_files(from: &Path, to: &Path) -> Result<(), WorkspaceError> {
    for rel in files_of(from)? {
        let target = to.join(&rel);
        std::fs::create_dir_all(target.parent().unwrap_or(to)).map_err(io)?;
        std::fs::copy(from.join(&rel), target).map_err(io)?;
    }
    Ok(())
}

// ---- the store ----

fn store() -> Result<PathBuf, WorkspaceError> {
    Ok(storage::workspace_dir::popsicle_home()?.join("packs"))
}

/// Directory name of a content. Locks may come from another machine, so
/// nothing in them becomes a path unchecked.
fn slot(lock: &Lock) -> Result<PathBuf, WorkspaceError> {
    let digest = lock.digest.as_deref().unwrap_or_default();
    let valid = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_plain_name(&lock.name) || !valid {
        return Err(problem("unreadable pack lock"));
    }
    Ok(Path::new(&lock.name).join(&digest[..16]))
}

/// A directory of our own next to its target, removed unless it was moved.
struct Staging(PathBuf);

impl Staging {
    fn new(parent: &Path) -> Result<Self, WorkspaceError> {
        let dir = parent.join(format!(".new-{}", ulid::Ulid::generate()));
        std::fs::create_dir_all(&dir).map_err(io)?;
        Ok(Self(dir))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Put the content staged in `staging` at `target`, replacing one that does
/// not have `digest`. Losing a race to the same content is fine.
fn settle(staging: Staging, target: &Path, digest: &str) -> Result<(), WorkspaceError> {
    if target.is_dir() {
        if digest_dir(target).is_ok_and(|d| d == digest) {
            return Ok(());
        }
        std::fs::remove_dir_all(target).map_err(io)?;
    }
    match std::fs::rename(&staging.0, target) {
        Err(_) if digest_dir(target).is_ok_and(|d| d == digest) => Ok(()),
        other => other.map_err(io),
    }
}

/// Check that `dir` works as a pack and take it into the store.
fn add_to_store(staging: Staging, source: Option<Source>) -> Result<Lock, WorkspaceError> {
    let manifest = read_manifest(&staging.0)?;
    let digest = digest_dir(&staging.0)?;
    let lock = Lock {
        name: manifest.name,
        version: manifest.version,
        digest: Some(digest.clone()),
        source,
    };
    let candidate = Pack {
        dir: staging.0.clone(),
        lock: lock.clone(),
    };
    for path in yaml_files(&candidate.pipelines_dir()) {
        let pipeline = PipelineDef::load(&path)
            .and_then(|p| p.validate().map(|()| p))
            .map_err(|e| problem(format!("{}: {e}", lock.label())))?;
        candidate.require_skills_of(&pipeline)?;
    }
    let base = store()?;
    let target = base.join(slot(&lock)?);
    std::fs::create_dir_all(target.parent().unwrap_or(&base)).map_err(io)?;
    settle(staging, &target, &digest)?;
    let record = Installed {
        lock: lock.clone(),
        installed_at: unix_now(),
    };
    write_json(&target.with_extension("json"), &record)?;
    Ok(lock)
}

fn yaml_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".pipeline.yaml"))
        .collect();
    out.sort();
    out
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), WorkspaceError> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(io)?;
    // `.tmp` files are not synchronized.
    let tmp = parent.join(format!(".{}.tmp", ulid::Ulid::generate()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(value).map_err(io)?).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>, WorkspaceError> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| problem(format!("{}: {e}", path.display()))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(e)),
    }
}

fn installed() -> Result<Vec<Installed>, WorkspaceError> {
    let mut out: Vec<Installed> = Vec::new();
    for pack in std::fs::read_dir(store()?).into_iter().flatten().flatten() {
        for file in std::fs::read_dir(pack.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = file.path();
            if path.extension().is_some_and(|e| e == "json") {
                out.extend(read_json::<Installed>(&path)?);
            }
        }
    }
    out.sort_by(|a, b| {
        (&a.lock.name, a.installed_at, &a.lock.digest).cmp(&(
            &b.lock.name,
            b.installed_at,
            &b.lock.digest,
        ))
    });
    Ok(out)
}

// ---- the pack in the binary ----

fn embedded_lock() -> &'static Lock {
    static LOCK: OnceLock<Lock> = OnceLock::new();
    LOCK.get_or_init(|| {
        fn walk(dir: &include_dir::Dir<'_>, out: &mut BTreeMap<String, Vec<u8>>) {
            for f in dir.files() {
                let path = f.path().to_string_lossy().replace('\\', "/");
                if f.path().file_name().is_some_and(|n| n != ".DS_Store") {
                    out.insert(path, f.contents().to_vec());
                }
            }
            for d in dir.dirs() {
                walk(d, out);
            }
        }
        let mut files = BTreeMap::new();
        walk(&EMBEDDED_INTENT_CODER, &mut files);
        let manifest: Manifest = files
            .get(MANIFEST)
            .and_then(|b| serde_yaml::from_slice(b).ok())
            .unwrap_or_default();
        Lock {
            name: manifest.name,
            version: manifest.version,
            digest: Some(digest_of(files)),
            source: None,
        }
    })
}

/// The pack in this binary, taken into the store when it is not there.
/// `repair` also replaces an altered copy.
pub fn built_in(repair: bool) -> Result<Pack, WorkspaceError> {
    let lock = embedded_lock();
    let base = store()?;
    let target = base.join(slot(lock)?);
    if repair || !target.is_dir() {
        std::fs::create_dir_all(&base).map_err(io)?;
        let staging = Staging::new(&base)?;
        extract_embedded_intent_coder(&staging.0)?;
        add_to_store(staging, None)?;
    }
    verified(lock)
}

// ---- opening ----

/// The content of `lock` from the store, if it is what the lock says.
fn verified(lock: &Lock) -> Result<Pack, WorkspaceError> {
    let dir = store()?.join(slot(lock)?);
    if digest_dir(&dir)? != lock.digest.as_deref().unwrap_or_default() {
        return Err(problem(format!(
            "{} was changed after it was installed ({}); restore it with `{}`",
            lock.label(),
            dir.display(),
            lock.reinstall_command()
        )));
    }
    Ok(Pack {
        dir,
        lock: lock.clone(),
    })
}

fn live(root: &Path) -> Result<Option<Pack>, WorkspaceError> {
    let dir = root.join(LIVE_REL);
    if !dir.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let manifest = read_manifest(&dir)?;
    Ok(Some(Pack {
        dir,
        lock: Lock {
            name: manifest.name,
            version: manifest.version,
            digest: None,
            source: None,
        },
    }))
}

fn is_team(ws: &Workspace) -> bool {
    crate::team::load_config(&ws.state).is_some()
}

/// Where a team's copy of a content is, in the synchronized state.
fn shared_dir(ws: &Workspace, lock: &Lock) -> Result<PathBuf, WorkspaceError> {
    Ok(ws.state.join(SHARED_REL).join("content").join(slot(lock)?))
}

fn open(ws: &Workspace, lock: &Lock) -> Result<Pack, WorkspaceError> {
    if lock.digest.is_none() {
        return live(&ws.root)?.ok_or_else(|| {
            problem(format!(
                "the run uses {}, which is not here; work in a checkout that has `{LIVE_REL}/{MANIFEST}`",
                lock.label()
            ))
        });
    }
    let shared = shared_dir(ws, lock)?;
    if !store()?.join(slot(lock)?).is_dir() {
        if lock.digest == embedded_lock().digest {
            built_in(false)?;
        } else if shared.is_dir() {
            let base = store()?;
            std::fs::create_dir_all(&base).map_err(io)?;
            let staging = Staging::new(&base)?;
            copy_files(&shared, &staging.0)?;
            if digest_dir(&staging.0)? != lock.digest.as_deref().unwrap_or_default() {
                return Err(problem(format!(
                    "the team's copy of {} is incomplete or was changed; install it with `{}`",
                    lock.label(),
                    lock.reinstall_command()
                )));
            }
            add_to_store(staging, lock.source.clone())?;
        } else {
            return Err(problem(format!(
                "{} is not installed; install it with `{}`",
                lock.label(),
                lock.reinstall_command()
            )));
        }
    }
    let pack = verified(lock)?;
    if is_team(ws) && !shared.join(MANIFEST).is_file() {
        // The manifest goes last: with it, the copy counts as complete.
        for rel in files_of(&pack.dir)?.iter().filter(|f| *f != MANIFEST) {
            let target = shared.join(rel);
            std::fs::create_dir_all(target.parent().unwrap_or(&shared)).map_err(io)?;
            std::fs::copy(pack.dir.join(rel), target).map_err(io)?;
        }
        std::fs::create_dir_all(&shared).map_err(io)?;
        std::fs::copy(pack.dir.join(MANIFEST), shared.join(MANIFEST)).map_err(io)?;
    }
    Ok(pack)
}

fn choice_path(ws: &Workspace, issue: Option<&str>) -> PathBuf {
    let base = ws.state.join(SHARED_REL);
    match issue {
        Some(key) => base.join("issues").join(format!("{key}.json")),
        None => base.join("default.json"),
    }
}

fn topic_choice_path(ws: &Workspace, topic: &str) -> PathBuf {
    ws.state
        .join(SHARED_REL)
        .join("topics")
        .join(format!("{topic}.json"))
}

/// The pack new runs of `issue` get: the repository's own, the issue's, its
/// topic's, the project's, the one in the binary.
pub fn selected(ws: &Workspace, issue: Option<&str>) -> Result<Pack, WorkspaceError> {
    if let Some(pack) = live(&ws.root)? {
        return Ok(pack);
    }
    if let Some(key) = issue {
        if let Some(lock) = read_json::<Lock>(&choice_path(ws, Some(key)))? {
            return open(ws, &lock);
        }
    }
    if let Some(topic) = issue
        .map(|key| crate::topics::of_issue(ws, key))
        .transpose()?
        .flatten()
    {
        if let Some(lock) = read_json::<Lock>(&topic_choice_path(ws, &topic.id))? {
            return open(ws, &lock);
        }
    }
    match read_json::<Lock>(&choice_path(ws, None))? {
        Some(lock) => open(ws, &lock),
        None => built_in(false),
    }
}

fn run_lock_path(ws: &Workspace, run_id: &str) -> PathBuf {
    ws.state.join(artifacts_rel(run_id)).join(LOCK_FILE)
}

/// What the run was locked to; `None` for runs from before there were locks.
pub fn run_lock(ws: &Workspace, run_id: &str) -> Result<Option<RunLock>, WorkspaceError> {
    read_json(&run_lock_path(ws, run_id))
}

pub fn lock_run(ws: &Workspace, run_id: &str, lock: &RunLock) -> Result<(), WorkspaceError> {
    write_json(&run_lock_path(ws, run_id), lock)
}

/// The pack a run uses. It is never another one than the run was started with.
pub fn of_run(ws: &Workspace, run_id: &str) -> Result<Pack, WorkspaceError> {
    let Some(lock) = run_lock(ws, run_id)? else {
        return selected(ws, None);
    };
    let pack = open(ws, &lock.pack)?;
    if lock.pipeline_in_pack && !pack.is_live() {
        let known = yaml_files(&pack.pipelines_dir())
            .iter()
            .any(|p| std::fs::read_to_string(p).is_ok_and(|text| text == lock.pipeline));
        if !known {
            return Err(problem(format!(
                "the pipeline recorded for run {run_id} is not the one in {}; its {LOCK_FILE} was changed",
                lock.pack.label()
            )));
        }
    }
    Ok(pack)
}

// ---- commands ----

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackAction {
    List,
    Install {
        /// `None`: the pack in this binary.
        source: Option<String>,
        reference: Option<String>,
    },
    Use {
        /// `None`: the pack in this binary.
        pack: Option<String>,
        issue: Option<String>,
        topic: Option<String>,
    },
    Update {
        name: String,
    },
    Remove {
        pack: String,
    },
}

pub fn parse(args: &[String]) -> Result<PackAction, CliError> {
    let invalid = |object: &str, message: &str| {
        CliError::actionable("invalid-args", object, USAGE, message.to_string())
    };
    let sub = args.get(1).map(String::as_str).unwrap_or_default();
    let flags: &[&str] = match sub {
        "install" => &["--ref"],
        "use" => &["--issue", "--topic"],
        _ => &[],
    };
    let (mut names, mut values, mut built_in) = (Vec::new(), BTreeMap::new(), false);
    let mut rest = args.iter().skip(2);
    while let Some(arg) = rest.next() {
        if arg == "--built-in" && matches!(sub, "install" | "use") {
            built_in = true;
        } else if flags.contains(&arg.as_str()) {
            let value = rest
                .next()
                .filter(|v| !v.starts_with("--"))
                .ok_or_else(|| invalid(arg, "a value is needed"))?;
            values.insert(arg.as_str(), value.clone());
        } else if arg.starts_with("--") {
            return Err(invalid(arg, "unknown flag"));
        } else {
            names.push(arg.clone());
        }
    }
    let wanted = usize::from(sub != "list" && !built_in);
    if names.len() != wanted {
        return Err(invalid(
            "pack",
            "name exactly one pack or source (or --built-in)",
        ));
    }
    let name = names.pop();
    Ok(match sub {
        "list" => PackAction::List,
        "install" => PackAction::Install {
            source: name,
            reference: values.remove("--ref"),
        },
        "use" => PackAction::Use {
            pack: name,
            issue: values.remove("--issue"),
            topic: values.remove("--topic"),
        },
        "update" => PackAction::Update {
            name: name.unwrap_or_default(),
        },
        "remove" => PackAction::Remove {
            pack: name.unwrap_or_default(),
        },
        _ => return Err(invalid("pack", "unknown pack subcommand")),
    })
}

/// The installed contents `spec` (`name`, `name@version`, `name@digest`) means.
fn matching(spec: &str) -> Result<Vec<Installed>, WorkspaceError> {
    let (name, at) = match spec.split_once('@') {
        Some((n, at)) => (n, Some(at)),
        None => (spec, None),
    };
    Ok(installed()?
        .into_iter()
        .filter(|i| i.lock.name == name)
        .filter(|i| {
            at.is_none_or(|at| {
                i.lock.version == at
                    || (at.len() >= 6
                        && i.lock.digest.as_deref().is_some_and(|d| d.starts_with(at)))
            })
        })
        .collect())
}

/// Exactly one installed content; without a version, the one installed last.
fn find(spec: &str) -> Result<Lock, WorkspaceError> {
    let mut found = matching(spec)?;
    if found.len() > 1 && spec.contains('@') {
        let ids: Vec<String> = found.iter().map(|i| i.lock.label()).collect();
        return Err(problem(format!(
            "{spec} is ambiguous: {}; name it as <pack>@<digest>",
            ids.join(", ")
        )));
    }
    found.pop().map(|i| i.lock).ok_or_else(|| {
        problem(format!(
            "{spec} is not installed; see `popsicle pack list`, or `popsicle pack install <directory|git-url>`"
        ))
    })
}

fn git(dir: &Path, args: &[&str]) -> Result<String, WorkspaceError> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(io)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(problem(format!(
            "git {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// `https://user:token@host/x` → `https://host/x`: the source is recorded and
/// shared, credentials are not.
fn without_credentials(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) if scheme.starts_with("http") => {
            let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
            let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
            format!("{scheme}://{host}/{path}")
        }
        _ => url.to_string(),
    }
}

fn install(location: &str, reference: Option<&str>) -> Result<Lock, WorkspaceError> {
    let base = store()?;
    std::fs::create_dir_all(&base).map_err(io)?;
    let staging = Staging::new(&base)?;
    let path = Path::new(location);
    if path.is_dir() {
        if reference.is_some() {
            return Err(problem("--ref is for git sources, not for a directory"));
        }
        let path = path.canonicalize().map_err(io)?;
        copy_files(&path, &staging.0)?;
        let source = Source {
            location: path.display().to_string(),
            reference: None,
            commit: None,
        };
        return add_to_store(staging, Some(source));
    }
    if !location.contains("://") && !location.contains(':') {
        return Err(problem(format!(
            "{location} is neither a directory nor a git URL"
        )));
    }
    let clone = Staging::new(&base)?;
    git(&clone.0, &["clone", "--quiet", "--", location, "."])?;
    if let Some(r) = reference {
        // `origin/<branch>` first: a clone has no local branch but the default.
        let remote = format!("origin/{r}^{{commit}}");
        let plain = format!("{r}^{{commit}}");
        let commit = git(&clone.0, &["rev-parse", "--verify", "--quiet", &remote])
            .or_else(|_| git(&clone.0, &["rev-parse", "--verify", "--quiet", &plain]))
            .map_err(|_| problem(format!("{} has no `{r}`", without_credentials(location))))?;
        git(&clone.0, &["checkout", "--quiet", "--detach", &commit])?;
    }
    let commit = git(&clone.0, &["rev-parse", "HEAD"])?;
    copy_files(&clone.0, &staging.0)?;
    let source = Source {
        location: without_credentials(location),
        reference: reference.map(str::to_string),
        commit: Some(commit),
    };
    add_to_store(staging, Some(source))
}

/// Who needs which content: `(digest, who)` over every workspace of this
/// machine. A run whose state cannot be read counts as open.
fn uses() -> Result<Vec<(String, String)>, WorkspaceError> {
    let mut out = Vec::new();
    let base = storage::workspace_dir::popsicle_home()?.join("workspaces");
    for entry in crate::workspace::discover_workspaces()? {
        let state = base.join(&entry.workspace_id);
        let root = entry
            .roots
            .first()
            .map_or(PathBuf::new(), |r| r.path.clone().into());
        let ws = Workspace { root, state };
        let mut note = |path: &Path, who: String| {
            if let Ok(Some(lock)) = read_json::<Lock>(path) {
                out.extend(lock.digest.map(|d| (d, format!("{} {who}", entry.name))));
            }
        };
        note(&choice_path(&ws, None), "default".into());
        let issues = std::fs::read_dir(ws.state.join(SHARED_REL).join("issues"));
        for file in issues.into_iter().flatten().flatten() {
            let path = file.path();
            let key = path.file_stem().unwrap_or_default().to_string_lossy();
            note(&path, format!("issue {key}"));
        }
        let mut db = None;
        for dir in std::fs::read_dir(ws.state.join("artifacts"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let run = dir.file_name().to_string_lossy().into_owned();
            let Some(digest) = run_lock(&ws, &run)
                .ok()
                .flatten()
                .and_then(|l| l.pack.digest)
            else {
                continue;
            };
            let db = db.get_or_insert_with(|| crate::workspace::RunStates::open(&ws));
            if db.is_open(&run) {
                out.push((digest, format!("{} run {run}", entry.name)));
            }
        }
    }
    Ok(out)
}

fn response(fields: BTreeMap<String, String>, next: &str) -> CommandResponse {
    CommandResponse {
        status: "ok",
        next_step: Some(next.into()),
        fields,
    }
}

fn lock_json(lock: &Lock) -> Value {
    json!({
        "name": lock.name,
        "version": lock.version,
        "digest": lock.digest,
        "source": lock.source.as_ref().map_or("built-in", |s| s.location.as_str()),
        "commit": lock.source.as_ref().and_then(|s| s.commit.clone()),
    })
}

/// `pack` as it appears in work orders and issue details.
pub fn describe(lock: &Lock) -> Value {
    let mut v = json!({
        "name": lock.name,
        "version": lock.version,
        "digest": lock.digest,
    });
    if lock.digest.is_none() {
        v["live"] = true.into();
    }
    v
}

fn list(ws: Option<&Workspace>) -> Result<CommandResponse, WorkspaceError> {
    built_in(false)?;
    let uses = uses()?;
    let current = ws.map(|ws| selected(ws, None));
    let packs: Vec<Value> = installed()?
        .iter()
        .map(|i| {
            let mut v = lock_json(&i.lock);
            let users: Vec<&String> = uses
                .iter()
                .filter(|(d, _)| Some(d) == i.lock.digest.as_ref())
                .map(|(_, who)| who)
                .collect();
            v["used_by"] = json!(users);
            v["installed_at"] = storage::time::rfc3339(i.installed_at).into();
            v["selected"] =
                matches!(&current, Some(Ok(p)) if p.lock.digest == i.lock.digest).into();
            v["intact"] = verified(&i.lock).is_ok().into();
            v
        })
        .collect();
    let mut fields = BTreeMap::from([("packs".into(), Value::from(packs).to_string())]);
    match current {
        Some(Ok(p)) => {
            fields.insert("selected".into(), describe(&p.lock).to_string());
        }
        Some(Err(e)) => {
            fields.insert("selected_error".into(), e.to_string());
        }
        None => {}
    }
    Ok(response(fields, "popsicle pack use <pack>[@<version>]"))
}

/// Run a `pack` command. `ws` is the current workspace, if there is one.
pub fn run(action: &PackAction, ws: Option<&Workspace>) -> Result<CommandResponse, WorkspaceError> {
    let installed_response = |lock: &Lock| {
        response(
            BTreeMap::from([("pack".into(), lock_json(lock).to_string())]),
            &format!(
                "popsicle pack use {}@{}  # for new runs of this project",
                lock.name,
                &lock.digest.as_deref().unwrap_or_default()[..12]
            ),
        )
    };
    match action {
        PackAction::List => list(ws),
        PackAction::Install { source, reference } => match source {
            Some(location) => Ok(installed_response(&install(
                location,
                reference.as_deref(),
            )?)),
            None => Ok(installed_response(&built_in(true)?.lock)),
        },
        PackAction::Update { name } => {
            let before = find(name)?;
            let source = before.source.clone().ok_or_else(|| {
                problem(format!(
                    "{name} comes with popsicle; it is updated by upgrading popsicle"
                ))
            })?;
            let after = install(&source.location, source.reference.as_deref())?;
            let mut r = installed_response(&after);
            r.fields.insert(
                "changed".into(),
                (before.digest != after.digest).to_string(),
            );
            Ok(r)
        }
        PackAction::Use { pack, issue, topic } => {
            let ws = ws.ok_or_else(|| problem("run it inside a popsicle workspace"))?;
            if live(&ws.root)?.is_some() {
                return Err(problem(format!(
                    "this repository has its own `{LIVE_REL}/`, which is always used"
                )));
            }
            let path = match topic {
                Some(id) => topic_choice_path(ws, &crate::topics::get(ws, id)?.id),
                None => choice_path(ws, issue.as_deref()),
            };
            let chosen = match pack {
                Some(spec) => {
                    let chosen = open(ws, &find(spec)?)?;
                    chosen.require_dependencies(&ws.root)?;
                    write_json(&path, &chosen.lock)?;
                    chosen
                }
                // For the project this is having no choice; an issue may want
                // it although the project has another.
                None if issue.is_some() || topic.is_some() => {
                    let chosen = built_in(false)?;
                    write_json(&path, &chosen.lock)?;
                    chosen
                }
                None => {
                    if is_team(ws) {
                        // Removals are not synchronized; a choice is.
                        write_json(&path, &built_in(false)?.lock)?;
                    } else if path.exists() {
                        std::fs::remove_file(&path).map_err(io)?;
                    }
                    built_in(false)?
                }
            };
            let mut fields = BTreeMap::from([("pack".into(), describe(&chosen.lock).to_string())]);
            fields.insert(
                "applies_to".into(),
                topic
                    .as_ref()
                    .or(issue.as_ref())
                    .map_or("new runs of this project".into(), |k| {
                        format!("new runs of {k}")
                    }),
            );
            Ok(response(fields, "popsicle guide pipelines"))
        }
        PackAction::Remove { pack } => {
            if !pack.contains('@') {
                return Err(problem(
                    "name the version to remove: <pack>@<version|digest>",
                ));
            }
            let lock = find(pack)?;
            let users: Vec<String> = uses()?
                .into_iter()
                .filter(|(d, _)| Some(d) == lock.digest.as_ref())
                .map(|(_, who)| who)
                .collect();
            if !users.is_empty() {
                return Err(problem(format!(
                    "{} is in use by {}; finish those runs or choose another pack first",
                    lock.label(),
                    users.join(", ")
                )));
            }
            let dir = store()?.join(slot(&lock)?);
            std::fs::remove_file(dir.with_extension("json")).map_err(io)?;
            std::fs::remove_dir_all(&dir).map_err(io)?;
            Ok(response(
                BTreeMap::from([("removed".into(), lock.label())]),
                "popsicle pack list",
            ))
        }
    }
}

/// Whether `digest`, cut to the name of a directory in the store, is the pack
/// in this binary.
pub(crate) fn is_built_in(digest: &str) -> bool {
    let own = embedded_lock().digest.as_deref();
    !digest.is_empty() && own.is_some_and(|d| d.starts_with(digest))
}

/// The terminal form of `pack list`.
pub fn text(response: &CommandResponse) -> Option<String> {
    let packs: Value = serde_json::from_str(response.fields.get("packs")?).ok()?;
    let mut out = String::new();
    for p in packs.as_array()? {
        let s = |k: &str| p[k].as_str().unwrap_or("-");
        let digest = s("digest");
        let _ = writeln!(
            out,
            "{} {}@{}  {}  {}{}",
            if p["selected"] == true { "*" } else { " " },
            s("name"),
            s("version"),
            &digest[..digest.len().min(12)],
            s("source"),
            if p["intact"] == true { "" } else { "  CHANGED" },
        );
        for who in p["used_by"].as_array().into_iter().flatten() {
            let _ = writeln!(out, "      used by {}", who.as_str().unwrap_or("-"));
        }
    }
    if let Some(e) = response.fields.get("selected_error") {
        let _ = writeln!(out, "the selected pack cannot be used: {e}");
    }
    Some(out)
}

// ---- reading ----

/// Longest instructions given in one piece.
pub const TEXT_LIMIT: usize = 16_000;

/// How to do a stage with one skill: its guide, then what it says per state.
pub fn instructions(pack: &Pack, skill: &str) -> Result<String, WorkspaceError> {
    let loaded = pack.skill(skill)?;
    let mut text = match std::fs::read_to_string(loaded.source_dir.join("guide.md")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            format!("# {skill}\n\n{}\n", loaded.description.trim())
        }
        Err(e) => return Err(io(e)),
    };
    for (state, prompt) in &loaded.prompts {
        // Its own headings go below the one of the state.
        let _ = write!(
            text,
            "\n## Step: {state}\n\n{}\n",
            demoted(prompt.trim_end())
        );
    }
    Ok(text)
}

/// Lines with whether each is a heading outside code blocks, and its level.
fn headings(text: &str) -> impl Iterator<Item = (&str, usize)> {
    let mut fence: Option<&str> = None;
    text.lines().map(move |line| {
        let t = line.trim_start();
        let mark = ["```", "~~~"].into_iter().find(|m| t.starts_with(m));
        match (fence, mark) {
            (None, Some(m)) => {
                fence = Some(m);
                return (line, 0);
            }
            (Some(open), Some(m)) if open == m => {
                fence = None;
                return (line, 0);
            }
            (Some(_), _) => return (line, 0),
            _ => {}
        }
        let level = line.bytes().take_while(|b| *b == b'#').count();
        let is_heading = level > 0 && line[level..].starts_with(' ');
        (line, if is_heading { level } else { 0 })
    })
}

fn demoted(text: &str) -> String {
    headings(text)
        .map(|(line, level)| match level {
            0 => line.to_string(),
            _ => format!("#{line}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `(title, text)` of every `## ` section; what comes before the first is
/// titled by the document's `# ` heading.
pub fn sections(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![(String::new(), String::new())];
    for (line, level) in headings(text) {
        if level == 2 {
            out.push((line[2..].trim().to_string(), String::new()));
        } else if level == 1 && out[0].0.is_empty() {
            out[0].0 = line[1..].trim().to_string();
        }
        let last = out.last_mut().expect("never empty");
        last.1.push_str(line);
        last.1.push('\n');
    }
    out.retain(|(_, text)| !text.trim().is_empty());
    out
}

/// `text` whole, or its beginning when it is too long: the lead, the first
/// section, and never more than the limit.
pub fn first_part(text: &str) -> (String, bool) {
    if text.chars().count() <= TEXT_LIMIT {
        return (text.to_string(), true);
    }
    let head: String = sections(text).into_iter().take(2).map(|(_, t)| t).collect();
    (head.chars().take(TEXT_LIMIT).collect(), false)
}

/// Files `pipeline read --doc` gives for a skill: its own, and its method.
pub fn documents(pack: &Pack, skill: &str) -> Result<Vec<String>, WorkspaceError> {
    let loaded = pack.skill(skill)?;
    let mut out: Vec<String> = files_of(&loaded.source_dir)?
        .into_iter()
        .filter(|f| f != "guide.md")
        .collect();
    out.extend(loaded.method_upstream.map(|m| format!("/{m}")));
    Ok(out)
}

/// A document of the skill; with a leading `/` relative to the pack.
pub fn document(pack: &Pack, skill: &str, doc: &str) -> Result<String, WorkspaceError> {
    let base = match doc.strip_prefix('/') {
        Some(_) => pack.dir.clone(),
        None => pack.skill(skill)?.source_dir,
    };
    let rel = Path::new(doc.trim_start_matches('/'));
    let inside = rel
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    let not_found = || {
        let known = documents(pack, skill).unwrap_or_default();
        problem(format!(
            "{} has no document `{doc}` for {skill}; it has: {}",
            pack.lock.label(),
            known.join(", ")
        ))
    };
    if !inside {
        return Err(not_found());
    }
    std::fs::read_to_string(base.join(rel)).map_err(|_| not_found())
}

/// One `## ` section by title, or by a part of it when only one has that.
pub fn section(text: &str, title: &str) -> Result<String, WorkspaceError> {
    let all = sections(text);
    let wanted = title.trim().trim_start_matches('#').trim().to_lowercase();
    let exact = all.iter().find(|(t, _)| t.to_lowercase() == wanted);
    let part: Vec<_> = all
        .iter()
        .filter(|(t, _)| !wanted.is_empty() && t.to_lowercase().contains(&wanted))
        .collect();
    match (exact, part.as_slice()) {
        (Some((_, text)), _) | (None, [(_, text)]) => Ok(text.clone()),
        _ => {
            let titles: Vec<&str> = all.iter().map(|(t, _)| t.as_str()).collect();
            Err(problem(format!(
                "no single section `{title}`; sections: {}",
                titles.join(" | ")
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_instructions_are_given_in_parts() {
        let long = "x".repeat(TEXT_LIMIT);
        let text = format!("# T\n\nlead\n\n## One\n\n```sh\n## not a heading\n```\n\n### Sub\n\n## Two\n\n{long}\n");
        let titles: Vec<String> = sections(&text).into_iter().map(|(t, _)| t).collect();
        assert_eq!(titles, ["T", "One", "Two"]);
        let (first, whole) = first_part(&text);
        assert!(!whole && first.contains("lead") && first.contains("### Sub"));
        assert!(!first.contains("## Two"));
        assert!(section(&text, "two").unwrap().contains(&long));
        assert!(section(&text, "o").is_err(), "One and Two both match");
        let all: String = sections(&text).into_iter().map(|(_, t)| t).collect();
        assert_eq!(all, text, "nothing is lost between the sections");
        assert_eq!(first_part("# T\n"), ("# T\n".to_string(), true));
    }

    #[test]
    fn credentials_are_not_recorded() {
        assert_eq!(
            without_credentials("https://me:secret@example.com/p.git"),
            "https://example.com/p.git"
        );
        assert_eq!(
            without_credentials("git@example.com:p.git"),
            "git@example.com:p.git"
        );
    }

    #[test]
    fn a_lock_from_elsewhere_cannot_point_out_of_the_store() {
        let lock = |name: &str, digest: &str| Lock {
            name: name.into(),
            version: "1".into(),
            digest: Some(digest.into()),
            source: None,
        };
        let digest = "a".repeat(64);
        assert!(slot(&lock("p", &digest)).is_ok());
        assert!(slot(&lock("../p", &digest)).is_err());
        assert!(slot(&lock("p", &format!("../..{}", &digest[5..]))).is_err());
        assert!(slot(&lock("p", "abc")).is_err());
    }

    #[test]
    fn parses_and_refuses_what_it_does_not_understand() {
        let args = |l: &str| l.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(
            parse(&args("pack use p@1 --issue A-1")).unwrap(),
            PackAction::Use {
                pack: Some("p@1".into()),
                issue: Some("A-1".into()),
                topic: None,
            }
        );
        assert_eq!(
            parse(&args("pack install --built-in")).unwrap(),
            PackAction::Install {
                source: None,
                reference: None
            }
        );
        for bad in [
            "pack",
            "pack install",
            "pack install a b",
            "pack use p --ref x",
            "pack remove",
            "pack list x",
            "pack use p --issue",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad}");
        }
    }
}
