//! Local workspace store: SQLite at `.popsicle/state.db` (ADR-013, ADR-031,
//! ADR-032). Legacy TSV is import-only on open / `admin migrate`; legacy
//! `.popsicle/popsicle.db` is not read (purge via `admin purge-legacy-workspace`).
//! Opening a workspace auto-lifts `.popsicle/self-host/` when present.
//! Pipeline session working files stay as per-run JSON under `.popsicle/runs/`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use artifact_system::Document;
use skill_runtime::domain::{PipelineRunStatus, StageStatus};
use skill_runtime::loader::PipelineDef;
use skill_runtime::pipeline_session::PipelineSession;
use skill_runtime::{Issue, IssueType};
use storage::{
    DocCheckRow, DocCreateRow, DocumentRow, IssueRow, IssueTaskLink, PipelineStatusRow, RunRow,
    RunStartRow, SqliteStateDb, StageCompleteRow, StateSnapshot, WorkspaceError, WorkspaceStore,
};

use crate::global_config::{
    global_config_path, resolve_init_root, resolve_workspace_root, ResolvedWorkspace,
    WorkspaceSource,
};
use crate::intent_coder_resolve::{list_pipeline_template_names, resolve_pipeline};
use crate::pipeline_taxonomy::{
    canonical_pipeline_name, is_migration_bootstrap, is_migration_slice_delivery,
};
use crate::project_config::{
    ensure_project_config, load_project_config, project_config_path, stage_needs_explicit_confirm,
    sync_agents_md,
};

const POPSICLE_DIR: &str = ".popsicle";
const LEGACY_SELF_HOST_DIR: &str = ".popsicle/self-host";
const STATE_FILE: &str = "state.tsv";
const LEGACY_DB_REL: &str = ".popsicle/popsicle.db";
const DB_FILE: &str = "state.db";
const RUNS_DIR: &str = "runs";
const PIPELINES_DIR: &str = ".popsicle/pipelines";
const INTENT_CODER_MODULE_REL: &str = ".popsicle/modules/intent-coder";

/// Names of all pipelines bundled into the binary (from embedded intent-coder).
pub fn bundled_pipeline_names() -> Vec<String> {
    crate::intent_coder_resolve::bundled_pipeline_names()
}

/// Pipeline template names available in a workspace.
pub fn list_installed_pipeline_names(workspace: &Workspace) -> Vec<String> {
    list_pipeline_template_names(&workspace.root)
}

/// Resolved workspace root (directory containing `.popsicle/`).
#[derive(Debug, Clone)]
pub struct Workspace {
    pub root: PathBuf,
}

impl Workspace {
    pub fn discover() -> Result<Self, WorkspaceError> {
        resolve_workspace_root(None).map(|r| Self { root: r.root })
    }

    pub fn discover_with(cli_project: Option<&str>) -> Result<ResolvedWorkspace, WorkspaceError> {
        resolve_workspace_root(cli_project)
    }

    /// Discover an existing workspace, or fall back to the current directory
    /// so `popsicle init` can bootstrap a brand-new project.
    pub fn discover_or_current_dir() -> Result<Self, WorkspaceError> {
        match resolve_workspace_root(None) {
            Ok(r) => Ok(Self { root: r.root }),
            Err(_) => {
                let cwd = std::env::current_dir().map_err(|e| io_err(e.to_string()))?;
                Ok(Self { root: cwd })
            }
        }
    }

    pub fn at(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn popsicle_dir(&self) -> PathBuf {
        self.root.join(POPSICLE_DIR)
    }

    /// Pre-ADR-032 nested layout; kept for one-time relocation only.
    pub fn legacy_self_host_dir(&self) -> PathBuf {
        self.root.join(LEGACY_SELF_HOST_DIR)
    }

    pub fn state_path(&self) -> PathBuf {
        self.popsicle_dir().join(STATE_FILE)
    }

    pub fn db_path(&self) -> PathBuf {
        self.popsicle_dir().join(DB_FILE)
    }

    pub fn legacy_db_path(&self) -> PathBuf {
        self.root.join(LEGACY_DB_REL)
    }

    pub fn runs_dir(&self) -> PathBuf {
        self.popsicle_dir().join(RUNS_DIR)
    }

    pub fn artifacts_dir(&self, run_id: &str) -> PathBuf {
        self.root.join(".popsicle/artifacts").join(run_id)
    }

    pub fn expected_binary(&self) -> PathBuf {
        self.root.join("target/debug/popsicle")
    }

    pub fn pipelines_dir(&self) -> PathBuf {
        self.root.join(PIPELINES_DIR)
    }

    pub fn ensure_layout(&self) -> Result<(), WorkspaceError> {
        fs::create_dir_all(self.popsicle_dir()).map_err(io_err)?;
        fs::create_dir_all(self.runs_dir()).map_err(io_err)?;
        Ok(())
    }

    /// Write bundled pipeline definitions into `.popsicle/pipelines/`, skipping
    /// any pipeline the workspace already defines. Returns the names installed.
    pub fn intent_coder_source(&self) -> PathBuf {
        self.root.join("intent-coder")
    }

    pub fn intent_coder_module_dir(&self) -> PathBuf {
        self.root.join(INTENT_CODER_MODULE_REL)
    }
}

/// Where the module payload came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentCoderSource {
    /// Live `intent-coder/` at workspace root (dogfood / dev checkout).
    WorkspaceRoot,
    /// Compile-time bundle inside the `popsicle` binary (DMG / `cargo install`).
    Embedded,
}

impl IntentCoderSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::WorkspaceRoot => "workspace_root",
            Self::Embedded => "embedded",
        }
    }
}

/// Result of syncing intent-coder into `.popsicle/modules/intent-coder/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntentCoderInstallResult {
    pub installed: bool,
    pub version: Option<String>,
    pub dest: String,
    pub source: Option<IntentCoderSource>,
    pub skipped_reason: Option<String>,
}

fn read_module_version(dir: &Path) -> Option<String> {
    let content = fs::read_to_string(dir.join("module.yaml")).ok()?;
    content
        .lines()
        .find(|line| line.starts_with("version:"))
        .and_then(|line| line.split('"').nth(1).map(str::to_string))
}

fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<(), WorkspaceError> {
    fs::create_dir_all(dest).map_err(io_err)?;
    for entry in fs::read_dir(src).map_err(io_err)? {
        let entry = entry.map_err(|e| io_err(e.to_string()))?;
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        let from = entry.path();
        let to = dest.join(&name);
        let ft = entry.file_type().map_err(|e| io_err(e.to_string()))?;
        if ft.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if ft.is_file() {
            fs::copy(&from, &to).map_err(io_err)?;
        }
    }
    Ok(())
}

/// Install intent-coder into `.popsicle/modules/intent-coder/`.
///
/// Prefers workspace-root `intent-coder/` when present; otherwise extracts the
/// compile-time bundle (ADR-017) so DMG/`cargo install` projects still work.
pub fn install_intent_coder_module(
    workspace: &Workspace,
    force: bool,
) -> Result<IntentCoderInstallResult, WorkspaceError> {
    let src = workspace.intent_coder_source();
    let dest = workspace.intent_coder_module_dir();
    let source = if src.join("module.yaml").is_file() {
        IntentCoderSource::WorkspaceRoot
    } else {
        IntentCoderSource::Embedded
    };

    if dest.exists() && !force {
        let dest_ver = read_module_version(&dest);
        let src_ver = match source {
            IntentCoderSource::WorkspaceRoot => read_module_version(&src),
            IntentCoderSource::Embedded => crate::intent_coder_bundle::embedded_module_version(),
        };
        if src_ver == dest_ver && dest.join("skills").is_dir() {
            return Ok(IntentCoderInstallResult {
                installed: false,
                version: dest_ver,
                dest: dest.display().to_string(),
                source: Some(source),
                skipped_reason: Some(
                    "already installed (same version; run admin sync-intent-coder to refresh)"
                        .into(),
                ),
            });
        }
    }

    if dest.exists() {
        fs::remove_dir_all(&dest).map_err(io_err)?;
    }

    match source {
        IntentCoderSource::WorkspaceRoot => copy_dir_recursive(&src, &dest)?,
        IntentCoderSource::Embedded => {
            crate::intent_coder_bundle::extract_embedded_intent_coder(&dest)?
        }
    }

    let version = read_module_version(&dest);
    Ok(IntentCoderInstallResult {
        installed: true,
        version,
        dest: dest.display().to_string(),
        source: Some(source),
        skipped_reason: None,
    })
}

pub fn intent_coder_module_version(workspace: &Workspace) -> Option<String> {
    let dest = workspace.intent_coder_module_dir();
    if dest.join("module.yaml").is_file() {
        read_module_version(&dest)
    } else {
        None
    }
}

struct StoreState {
    next_issue_num: u32,
    next_run_num: u32,
    next_doc_num: u32,
    issues: BTreeMap<String, IssueRow>,
    issue_tasks: Vec<IssueTaskLink>,
    runs: BTreeMap<String, RunRow>,
    documents: BTreeMap<String, DocumentRow>,
}

impl StoreState {
    fn to_snapshot(&self) -> StateSnapshot {
        StateSnapshot {
            next_issue_num: self.next_issue_num,
            next_run_num: self.next_run_num,
            next_doc_num: self.next_doc_num,
            issues: self.issues.values().cloned().collect(),
            issue_tasks: self.issue_tasks.clone(),
            runs: self.runs.values().cloned().collect(),
            documents: self.documents.values().cloned().collect(),
        }
    }

    fn from_snapshot(snap: StateSnapshot) -> Self {
        Self {
            next_issue_num: snap.next_issue_num,
            next_run_num: snap.next_run_num,
            next_doc_num: snap.next_doc_num,
            issues: snap
                .issues
                .into_iter()
                .map(|i| (i.key.clone(), i))
                .collect(),
            issue_tasks: snap.issue_tasks,
            runs: snap
                .runs
                .into_iter()
                .map(|r| (r.run_id.clone(), r))
                .collect(),
            documents: snap
                .documents
                .into_iter()
                .map(|d| (d.id.clone(), d))
                .collect(),
        }
    }
}

/// On-disk format backing indexed state (ADR-031: SQLite only).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateBackend {
    Sqlite,
}

impl StateBackend {
    pub fn describe(&self, workspace: &Workspace) -> String {
        let _ = self;
        format!("sqlite ({})", rel_display(workspace, &workspace.db_path()))
    }
}

fn rel_display(workspace: &Workspace, path: &std::path::Path) -> String {
    path.strip_prefix(&workspace.root)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

impl Default for StoreState {
    fn default() -> Self {
        Self {
            next_issue_num: 1,
            next_run_num: 1,
            next_doc_num: 1,
            issues: BTreeMap::new(),
            issue_tasks: Vec::new(),
            runs: BTreeMap::new(),
            documents: BTreeMap::new(),
        }
    }
}

/// Local workspace store (ADR-009): SQLite Phase 2 backend with TSV Phase 1
/// read compatibility. Implements [`WorkspaceStore`].
pub struct LocalWorkspace {
    pub workspace: Workspace,
    pub workspace_source: WorkspaceSource,
    backend: StateBackend,
    state: StoreState,
}

impl LocalWorkspace {
    /// Guards the skill declares that `content` does not satisfy. Guards
    /// needing run state (`upstream_approved`) are covered by the stage order
    /// itself and skipped here.
    fn guard_failures(&self, skill: &str, content: &str) -> Vec<String> {
        let path = crate::intent_coder_resolve::intent_coder_skills_dir(&self.workspace.root)
            .join(skill)
            .join("skill.yaml");
        let Ok(loaded) = skill_runtime::load_skill(&path) else {
            return Vec::new();
        };
        let Ok(doc) = artifact_system::Document::from_file_content(content) else {
            return vec!["document has no parseable frontmatter".into()];
        };
        let mut out = Vec::new();
        for guard in &loaded.guards {
            let parts: Vec<&str> = guard
                .split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty() && *p != "upstream_approved")
                .collect();
            if parts.is_empty() {
                continue;
            }
            match artifact_system::check_guard(&parts.join(";"), &doc, None) {
                Ok(r) if r.passed => {}
                Ok(r) => out.push(format!("{guard}: {}", r.message)),
                Err(e) => out.push(format!("{guard}: {e:?}")),
            }
        }
        out
    }

    /// The body of the skill's first declared template, ready to fill:
    /// template frontmatter and H1 dropped, `{name}` placeholders turned into
    /// `[TBD: name]` so an unfilled document fails `doc check`.
    fn template_body(&self, skill: &str) -> String {
        let dir =
            crate::intent_coder_resolve::intent_coder_skills_dir(&self.workspace.root).join(skill);
        let Some(template) = skill_runtime::load_skill(&dir.join("skill.yaml"))
            .ok()
            .and_then(|l| l.artifacts.into_iter().find_map(|a| a.template))
        else {
            return String::new();
        };
        let Ok(text) = fs::read_to_string(dir.join(template)) else {
            return String::new();
        };
        let body = match text
            .strip_prefix("---\n")
            .and_then(|r| r.split_once("\n---\n"))
        {
            Some((_, body)) => body.to_string(),
            None => text,
        };
        let mut out = String::from("\n");
        for line in body.lines().filter(|l| !l.starts_with("# ")) {
            out.push_str(&mark_placeholders(line));
            out.push('\n');
        }
        out
    }

    /// The current stage's work package for `pipeline next`.
    pub fn stage_work_package(
        &self,
        run_id: &str,
    ) -> Result<BTreeMap<String, String>, WorkspaceError> {
        let session = load_session(&self.workspace, run_id)?;
        let snap = session.snapshot();
        let idx = snap.current_stage_index as usize;
        let mut out = BTreeMap::new();
        let Some(def) = session.pipeline.stages.get(idx) else {
            return Ok(out);
        };
        let root = &self.workspace.root;
        let rel = |p: &Path| {
            p.strip_prefix(root)
                .unwrap_or(p)
                .to_string_lossy()
                .replace('\\', "/")
        };
        out.insert("stage".into(), def.name.clone());
        out.insert(
            "stage_description".into(),
            def.description.trim().to_string(),
        );
        let skills_dir = crate::intent_coder_resolve::intent_coder_skills_dir(root);
        let mut skills = Vec::new();
        for skill in def.skill_names() {
            let dir = skills_dir.join(skill);
            let loaded = skill_runtime::load_skill(&dir.join("skill.yaml")).ok();
            let guide = dir.join("guide.md");
            let docs: Vec<String> = self
                .state
                .documents
                .values()
                .filter(|d| {
                    d.doc_type == skill
                        && d.file_path
                            .starts_with(&format!(".popsicle/artifacts/{run_id}/"))
                })
                .map(|d| d.id.clone())
                .collect();
            skills.push(serde_json::json!({
                "name": skill,
                "skill_yaml": rel(&dir.join("skill.yaml")),
                "guide": guide.is_file().then(|| rel(&guide)),
                "templates": loaded.as_ref().map(|l| l.artifacts.iter().filter_map(|a| {
                    a.template.as_ref().map(|t| serde_json::json!({
                        "artifact": a.artifact_type,
                        "path": rel(&dir.join(t)),
                    }))
                }).collect::<Vec<_>>()).unwrap_or_default(),
                "guards": loaded.as_ref().map(|l| l.guards.clone()).unwrap_or_default(),
                "documents": docs,
            }));
        }
        out.insert(
            "skills".into(),
            serde_json::to_string(&skills).unwrap_or_default(),
        );

        // Documents produced by earlier stages of this run.
        let earlier: Vec<&str> = session.pipeline.stages[..idx]
            .iter()
            .flat_map(|s| s.skill_names())
            .collect();
        let upstream: Vec<serde_json::Value> = self
            .state
            .documents
            .values()
            .filter(|d| {
                earlier.contains(&d.doc_type.as_str())
                    && d.file_path
                        .starts_with(&format!(".popsicle/artifacts/{run_id}/"))
            })
            .map(|d| serde_json::json!({"id": d.id, "skill": d.doc_type, "path": d.file_path}))
            .collect();
        out.insert(
            "upstream_documents".into(),
            serde_json::to_string(&upstream).unwrap_or_default(),
        );

        let config = load_project_config(root).unwrap_or_default();
        let gates: Vec<serde_json::Value> = def
            .gate
            .iter()
            .map(|g| match g {
                skill_runtime::GateSpec::Check(name) => match config.checks.get(name) {
                    Some(b) if b.skip.is_some() => serde_json::json!({"check": name, "skip": b.skip}),
                    Some(b) => serde_json::json!({"check": name, "run": b.run, "evidence": b.evidence}),
                    None => serde_json::json!({"check": name, "unbound": true}),
                },
                skill_runtime::GateSpec::Assert(a) => {
                    serde_json::json!({"assert": format!("{}#{} {} {:?}", a.file, a.field, a.op, a.value)})
                }
                skill_runtime::GateSpec::ManifestRecomputes(m) => {
                    serde_json::json!({"manifest_recomputes": format!("{}#{}", m.file, m.field)})
                }
            })
            .collect();
        out.insert(
            "gates".into(),
            serde_json::to_string(&gates).unwrap_or_default(),
        );
        Ok(out)
    }

    /// A stage with a skill completes only when this run has a document of
    /// that skill and every such document passes `doc check`.
    fn require_stage_documents(
        &self,
        session: &PipelineSession,
        idx: usize,
        run_id: &str,
        stage: &str,
    ) -> Result<(), WorkspaceError> {
        let Some(def) = session.pipeline.stages.get(idx) else {
            return Ok(());
        };
        let prefix = format!(".popsicle/artifacts/{run_id}/");
        for skill in def.skill_names() {
            let docs: Vec<String> = self
                .state
                .documents
                .values()
                .filter(|d| d.doc_type == skill && d.file_path.starts_with(&prefix))
                .map(|d| d.id.clone())
                .collect();
            if docs.is_empty() {
                return Err(WorkspaceError::InvalidState(format!(
                    "doc-required:{stage}:{skill}:create and fill the stage document first — `popsicle doc create {skill} --title \"…\" --run {run_id}`, then `popsicle doc check <doc_id>`"
                )));
            }
            for id in docs {
                let check = self.check_doc(&id)?;
                if !check.passed {
                    let why = if check.guard_failures.is_empty() {
                        "frontmatter/body/placeholders".to_string()
                    } else {
                        check.guard_failures.join("; ")
                    };
                    return Err(WorkspaceError::InvalidState(format!(
                        "doc-check:{stage}:{id}:`popsicle doc check {id}` fails ({why})"
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn open() -> Result<Self, WorkspaceError> {
        let resolved = resolve_workspace_root(None)?;
        Self::open_resolved(resolved)
    }

    pub fn open_with(cli_project: Option<&str>) -> Result<Self, WorkspaceError> {
        let resolved = resolve_workspace_root(cli_project)?;
        Self::open_resolved(resolved)
    }

    pub fn open_resolved(resolved: ResolvedWorkspace) -> Result<Self, WorkspaceError> {
        Self::open_at_workspace_with_source(Workspace::at(resolved.root), resolved.source)
    }

    pub fn open_at(root: PathBuf) -> Result<Self, WorkspaceError> {
        Self::open_at_workspace_with_source(Workspace::at(root), WorkspaceSource::CwdWalk)
    }

    fn open_at_workspace_with_source(
        workspace: Workspace,
        workspace_source: WorkspaceSource,
    ) -> Result<Self, WorkspaceError> {
        relocate_legacy_self_host_if_needed(&workspace)?;
        cleanup_stale_legacy_self_host_subdir(&workspace, false)?;
        import_legacy_tsv_if_needed(&workspace)?;
        let mut state = load_state_sqlite(&workspace)?;
        let normalized = normalize_issue_rows(&workspace, &mut state);
        normalize_issue_tasks(&mut state);
        let store = Self {
            workspace,
            workspace_source,
            backend: StateBackend::Sqlite,
            state,
        };
        if normalized {
            store.save()?;
        }
        Ok(store)
    }

    pub fn backend(&self) -> StateBackend {
        self.backend
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn load_run_session(&self, run_id: &str) -> Result<PipelineSession, WorkspaceError> {
        load_session(&self.workspace, run_id)
    }

    pub fn pipeline_name_for_run(&self, run_id: &str) -> Result<String, WorkspaceError> {
        self.state
            .runs
            .get(run_id)
            .map(|r| r.pipeline_name.clone())
            .ok_or_else(|| WorkspaceError::NotFound(run_id.into()))
    }

    pub fn issue_key_for_run(&self, run_id: &str) -> Option<String> {
        self.state.runs.get(run_id).map(|r| r.issue_key.clone())
    }

    /// Import legacy TSV into SQLite. Idempotent when `state.db` already exists.
    pub fn migrate_to_sqlite(&mut self) -> Result<bool, WorkspaceError> {
        relocate_legacy_self_host_if_needed(&self.workspace)?;
        if self.workspace.db_path().is_file() {
            let tsv = self.workspace.state_path();
            if tsv.is_file() {
                fs::rename(&tsv, tsv.with_extension("tsv.migrated")).map_err(io_err)?;
                return Ok(true);
            }
            return Ok(false);
        }
        if !self.workspace.state_path().is_file() {
            let legacy_tsv = self.workspace.legacy_self_host_dir().join(STATE_FILE);
            if !legacy_tsv.is_file() {
                return Ok(false);
            }
        }
        self.state = load_state_tsv(&self.workspace)?;
        self.backend = StateBackend::Sqlite;
        self.save()?;
        let tsv = self.workspace.state_path();
        if tsv.is_file() {
            fs::rename(&tsv, tsv.with_extension("tsv.migrated")).map_err(io_err)?;
        }
        Ok(true)
    }

    fn save(&self) -> Result<(), WorkspaceError> {
        self.workspace.ensure_layout()?;
        let mut db = SqliteStateDb::open(&self.workspace.db_path())?;
        db.save(&self.state.to_snapshot())
    }

    pub fn active_run_id(&self, issue_key: &str) -> Result<Option<String>, WorkspaceError> {
        for run in self.state.runs.values() {
            if run.issue_key != issue_key {
                continue;
            }
            let session = load_session(&self.workspace, &run.run_id)?;
            if session.run.status != PipelineRunStatus::RunCompleted {
                return Ok(Some(run.run_id.clone()));
            }
        }
        Ok(None)
    }

    pub fn run_ids_for_issue(&self, issue_key: &str) -> Vec<String> {
        self.state
            .runs
            .values()
            .filter(|run| run.issue_key == issue_key)
            .map(|run| run.run_id.clone())
            .collect()
    }
}

impl WorkspaceStore for LocalWorkspace {
    fn init(&mut self) -> Result<(), WorkspaceError> {
        self.workspace.ensure_layout()?;
        self.save()
    }

    fn create_issue(
        &mut self,
        issue_type: &str,
        title: &str,
        product_id: &str,
        pipeline: Option<&str>,
        priority: &str,
        description: &str,
        epic_task_id: Option<&str>,
        linked_task_ids: &[&str],
        proposed_tasks: &[(String, Option<String>)],
    ) -> Result<IssueRow, WorkspaceError> {
        parse_issue_type(issue_type)?;
        crate::pipeline_gate::validate_slice_delivery_create(pipeline, proposed_tasks)?;
        crate::pipeline_gate::validate_bugfix_create(issue_type, pipeline, title, description)?;
        // `migration-bootstrap` creates the products in its `init` stage, so
        // the product dir doesn't exist yet. Accept the planned name (or an
        // empty product) verbatim instead of requiring it to already resolve
        // under `products/` (feedback #3).
        let product_id = if pipeline.is_some_and(is_migration_bootstrap) {
            product_id.trim().to_string()
        } else {
            crate::workspace_readers::resolve_product_id(&self.workspace.root, product_id)?
        };
        let key = format!("PROJ-{}", self.state.next_issue_num);
        self.state.next_issue_num += 1;

        let mut linked: Vec<String> = linked_task_ids
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        if linked.is_empty() {
            if let Some(epic) = epic_task_id.map(str::trim).filter(|s| !s.is_empty()) {
                linked.push(epic.to_string());
            }
        }
        linked.sort();
        linked.dedup();
        for task_id in &linked {
            crate::workspace_readers::read_task(&self.workspace.root, task_id, Some(&product_id))
                .map_err(|e| {
                    WorkspaceError::InvalidState(format!(
                        "unknown-task:{task_id}:--tasks must name existing tasks under products/{product_id}/ ({e})"
                    ))
                })?;
        }

        let legacy_epic = linked.first().cloned().or_else(|| {
            epic_task_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });

        let row = IssueRow {
            key: key.clone(),
            issue_type: issue_type.into(),
            priority: priority.into(),
            status: "open".into(),
            title: title.into(),
            product_id: product_id.clone(),
            spec_id: product_id,
            pipeline: pipeline.map(canonical_pipeline_name).map(str::to_string),
            description: description.into(),
            epic_task_id: legacy_epic,
        };
        self.state.issues.insert(key.clone(), row.clone());

        let mut sort_order = 0u32;
        for task_id in &linked {
            self.state.issue_tasks.push(IssueTaskLink {
                issue_key: key.clone(),
                role: "linked".into(),
                task_id: Some(task_id.clone()),
                proposed_title: None,
                journey_stage: None,
                source: "issue-create".into(),
                sort_order,
            });
            sort_order += 1;
        }
        for (proposed_title, journey_stage) in proposed_tasks {
            let title = proposed_title.trim();
            if title.is_empty() {
                continue;
            }
            self.state.issue_tasks.push(IssueTaskLink {
                issue_key: key.clone(),
                role: "proposed".into(),
                task_id: None,
                proposed_title: Some(title.to_string()),
                journey_stage: journey_stage
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                source: "issue-author".into(),
                sort_order,
            });
            sort_order += 1;
        }

        self.save()?;
        Ok(row)
    }

    fn list_issue_tasks(&self, issue_key: &str) -> Result<Vec<IssueTaskLink>, WorkspaceError> {
        let _ = self.get_issue(issue_key)?;
        let mut links: Vec<_> = self
            .state
            .issue_tasks
            .iter()
            .filter(|l| l.issue_key == issue_key)
            .cloned()
            .collect();
        links.sort_by_key(|l| l.sort_order);
        Ok(links)
    }

    fn link_issue_tasks(
        &mut self,
        issue_key: &str,
        task_ids: &[&str],
        replace: bool,
        drop_proposed: bool,
    ) -> Result<Vec<IssueTaskLink>, WorkspaceError> {
        let issue = self.get_issue(issue_key)?;
        let product_id = issue.product_id.clone();
        let mut normalized: Vec<String> = task_ids
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        normalized.sort();
        normalized.dedup();
        if normalized.is_empty() {
            return Err(WorkspaceError::InvalidState(
                "issue-link:no-tasks:pass --tasks T1,T2".into(),
            ));
        }
        for tid in &normalized {
            crate::workspace_readers::read_task(&self.workspace.root, tid, Some(&product_id))?;
        }
        if drop_proposed {
            self.state
                .issue_tasks
                .retain(|l| !(l.issue_key == issue_key && l.role == "proposed"));
        }
        if replace {
            self.state
                .issue_tasks
                .retain(|l| !(l.issue_key == issue_key && l.role == "linked"));
        }
        let mut sort_order = self
            .state
            .issue_tasks
            .iter()
            .filter(|l| l.issue_key == issue_key)
            .map(|l| l.sort_order)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        for tid in &normalized {
            let exists = self.state.issue_tasks.iter().any(|l| {
                l.issue_key == issue_key
                    && l.role == "linked"
                    && l.task_id.as_deref() == Some(tid.as_str())
            });
            if exists {
                continue;
            }
            self.state.issue_tasks.push(IssueTaskLink {
                issue_key: issue_key.to_string(),
                role: "linked".into(),
                task_id: Some(tid.clone()),
                proposed_title: None,
                journey_stage: None,
                source: "issue-link".into(),
                sort_order,
            });
            sort_order += 1;
        }
        let first_linked = self
            .state
            .issue_tasks
            .iter()
            .filter(|l| l.issue_key == issue_key && l.role == "linked")
            .min_by_key(|l| l.sort_order)
            .and_then(|l| l.task_id.clone());
        if let Some(row) = self.state.issues.get_mut(issue_key) {
            row.epic_task_id = first_linked;
        }
        self.save()?;
        self.list_issue_tasks(issue_key)
    }

    fn list_issues(&self) -> Result<Vec<IssueRow>, WorkspaceError> {
        Ok(self.state.issues.values().cloned().collect())
    }

    fn get_issue(&self, key: &str) -> Result<IssueRow, WorkspaceError> {
        self.state
            .issues
            .get(key)
            .cloned()
            .ok_or_else(|| WorkspaceError::NotFound(key.into()))
    }

    fn close_issue(
        &mut self,
        key: &str,
        no_run_reason: Option<&str>,
    ) -> Result<IssueRow, WorkspaceError> {
        let _ = self.get_issue(key)?;
        if let Some(active) = self.active_run_id(key)? {
            return Err(WorkspaceError::InvalidState(format!(
                "active-run:{active}:complete all stages of the active run before closing"
            )));
        }
        let completed = self
            .state
            .runs
            .values()
            .filter(|r| r.issue_key == key)
            .any(|r| {
                load_session(&self.workspace, &r.run_id)
                    .map(|s| s.snapshot().run_status == PipelineRunStatus::RunCompleted)
                    .unwrap_or(false)
            });
        let reason = no_run_reason.map(str::trim).filter(|r| !r.is_empty());
        if !completed && reason.is_none() {
            return Err(WorkspaceError::InvalidState(format!(
                "no-completed-run:{key}:this issue has no completed run; if it is closed without one (duplicate, won't do, done elsewhere), say why: `popsicle issue close {key} --no-run \"<reason>\"`"
            )));
        }
        let row = self
            .state
            .issues
            .get_mut(key)
            .ok_or_else(|| WorkspaceError::NotFound(key.into()))?;
        row.status = "done".into();
        if let Some(r) = reason.filter(|_| !completed) {
            row.description = format!(
                "{}\n\n关闭说明（无已完成的 run）：{r}",
                row.description.trim_end()
            );
        }
        let row = row.clone();
        self.save()?;
        Ok(row)
    }

    fn start_issue(
        &mut self,
        key: &str,
        spec_id: &str,
        pipeline: &str,
    ) -> Result<RunStartRow, WorkspaceError> {
        let issue = self.get_issue(key)?;
        if let Some(active) = self.active_run_id(key)? {
            return Err(WorkspaceError::InvalidState(format!(
                "active-run:{active}:complete or cancel the active run before starting another"
            )));
        }
        let lock_key = issue.product_id.clone();
        if !spec_id.is_empty() && spec_id != lock_key {
            return Err(WorkspaceError::InvalidState(format!(
                "product-lock:{}:{}:omit --spec/--product or pass the issue product",
                lock_key, spec_id
            )));
        }
        let resolved_spec = lock_key;
        let issue_domain = issue_row_to_domain(&issue);
        let pipeline_name = canonical_pipeline_name(if pipeline.is_empty() {
            issue_domain
                .resolved_pipeline()
                .ok_or_else(|| WorkspaceError::InvalidState("no resolvable pipeline".into()))?
        } else {
            pipeline
        })
        .to_string();
        if is_migration_slice_delivery(&pipeline_name)
            || crate::pipeline_taxonomy::is_feature_delivery(&pipeline_name)
        {
            let links = self.list_issue_tasks(key)?;
            crate::pipeline_gate::validate_slice_delivery_start(
                &self.workspace.root,
                &issue.product_id,
                &issue.description,
                &links,
            )?;
        }
        let pipeline_def = load_pipeline_def(&self.workspace, &pipeline_name)?;
        let run_id = alloc_run_id(&mut self.state.next_run_num);
        let span_sink = crate::telemetry_bridge::session_span_sink(&self.workspace.root, key);
        let mut session =
            PipelineSession::new_pending(&run_id, pipeline_def).with_span_sink(span_sink);
        session
            .start()
            .map_err(|e| WorkspaceError::InvalidState(format!("pipeline start failed: {e:?}")))?;
        save_session(&self.workspace, &session)?;
        let (base_sha, _) = crate::gate::head_commit(&self.workspace.root);
        save_evidence(
            &self.workspace,
            &RunEvidence {
                run_id: run_id.clone(),
                base_sha: base_sha.unwrap_or_default(),
                checks: Vec::new(),
            },
        )?;
        self.state.runs.insert(
            run_id.clone(),
            RunRow {
                run_id: run_id.clone(),
                issue_key: key.to_string(),
                pipeline_name,
                spec_id: resolved_spec.clone(),
                spec_locked: true,
            },
        );
        if let Some(row) = self.state.issues.get_mut(key) {
            row.status = "in_progress".into();
            row.spec_id = resolved_spec;
        }
        self.save()?;
        Ok(RunStartRow {
            run_id,
            spec_locked: true,
        })
    }

    fn create_doc(
        &mut self,
        skill: &str,
        title: &str,
        run_id: &str,
    ) -> Result<DocCreateRow, WorkspaceError> {
        if !self.state.runs.contains_key(run_id) {
            return Err(WorkspaceError::NotFound(format!("run {run_id}")));
        }
        let doc_id = format!("doc-{}", self.state.next_doc_num);
        self.state.next_doc_num += 1;
        let mut doc = Document::new(&doc_id, skill, title);
        doc.extra_frontmatter
            .insert("pipeline_run_id".into(), run_id.to_string());
        // Project preferences are returned in the CLI response (see the
        // `agent_context` field), NOT written into the artifact. The block is
        // multi-line and can contain `---` (from PROJECT_CONTEXT.md); injecting
        // it into the line-oriented YAML frontmatter prematurely closes the
        // frontmatter and makes `doc check` report frontmatter_complete:false.
        let agent_context = crate::project_config::agent_prompt_context(&self.workspace.root);
        doc.body = format!("# {title}\n{}", self.template_body(skill));
        let rel_path = format!(".popsicle/artifacts/{run_id}/{doc_id}.{skill}.md");
        let abs_path = self.workspace.root.join(&rel_path);
        if let Some(parent) = abs_path.parent() {
            fs::create_dir_all(parent).map_err(io_err)?;
        }
        fs::write(&abs_path, doc.to_file_content()).map_err(io_err)?;
        let row = DocumentRow::from_document(&doc, rel_path.clone());
        self.state.documents.insert(doc_id.clone(), row);
        self.save()?;
        crate::telemetry_bridge::orchestration_span(
            &self.workspace.root,
            run_id,
            self.state.runs.get(run_id),
            "popsicle.doc.create",
            &[("popsicle.doc_id", &doc_id), ("popsicle.skill", skill)],
        );
        Ok(DocCreateRow {
            doc_id,
            file_path: rel_path,
            artifact_file_exists: abs_path.is_file(),
            agent_context,
        })
    }

    fn list_docs(&self, run_id: Option<&str>) -> Result<Vec<DocumentRow>, WorkspaceError> {
        Ok(self
            .state
            .documents
            .values()
            .filter(|d| {
                run_id.is_none_or(|rid| {
                    d.file_path
                        .starts_with(&format!(".popsicle/artifacts/{rid}/"))
                })
            })
            .cloned()
            .collect())
    }

    fn get_doc(&self, doc_id: &str) -> Result<DocumentRow, WorkspaceError> {
        self.state
            .documents
            .get(doc_id)
            .cloned()
            .ok_or_else(|| WorkspaceError::NotFound(doc_id.into()))
    }

    fn check_doc(&self, doc_id: &str) -> Result<DocCheckRow, WorkspaceError> {
        let row = self.get_doc(doc_id)?;
        let abs_path = self.workspace.root.join(&row.file_path);
        let file_exists = abs_path.is_file();
        let content = if file_exists {
            fs::read_to_string(&abs_path).map_err(io_err)?
        } else {
            String::new()
        };

        // Frontmatter: a leading `---` block carrying at least id/doc_type/title.
        let mut frontmatter_complete = false;
        let mut body = content.as_str();
        if let Some(rest) = content.strip_prefix("---") {
            if let Some(end) = rest.find("\n---") {
                let frontmatter = &rest[..end];
                frontmatter_complete = ["id:", "doc_type:", "title:"]
                    .iter()
                    .all(|key| frontmatter.lines().any(|l| l.trim_start().starts_with(key)));
                body = rest[end + 4..].trim_start_matches('\n');
            }
        }

        // Body counts as filled when it has prose beyond the `# title` heading.
        let body_filled = body
            .lines()
            .filter(|l| !l.trim().is_empty())
            .any(|l| !l.trim_start().starts_with('#'));

        let placeholder_count =
            (count_occurrences(body, "[TBD") + count_occurrences(body, "{{")) as u32;
        let checkboxes_checked =
            (count_occurrences(body, "- [x]") + count_occurrences(body, "- [X]")) as u32;
        let checkboxes_total = checkboxes_checked + count_occurrences(body, "- [ ]") as u32;

        let guard_failures = if file_exists {
            self.guard_failures(&row.doc_type, &content)
        } else {
            Vec::new()
        };
        let passed = file_exists
            && frontmatter_complete
            && body_filled
            && placeholder_count == 0
            && guard_failures.is_empty();
        let result = DocCheckRow {
            guard_failures,
            doc_id: row.id.clone(),
            file_path: row.file_path.clone(),
            file_exists,
            frontmatter_complete,
            body_filled,
            placeholder_count,
            checkboxes_total,
            checkboxes_checked,
            passed,
        };
        if let Some(run_id) = crate::telemetry_bridge::run_id_from_artifact_path(&row.file_path) {
            let run_row = self.state.runs.get(&run_id);
            crate::telemetry_bridge::doc_check_span(&self.workspace.root, run_row, &result);
        }
        Ok(result)
    }

    fn pipeline_status(&self, run_id: &str) -> Result<PipelineStatusRow, WorkspaceError> {
        let session = load_session(&self.workspace, run_id)?;
        let snap = session.snapshot();
        let current_stage = snap.current_stage_name().unwrap_or("done").to_string();
        let stages = snap
            .stages
            .iter()
            .map(|s| {
                BTreeMap::from([
                    ("name".into(), s.name.clone()),
                    ("status".into(), stage_status_to_str(s.status).into()),
                ])
            })
            .collect();
        Ok(PipelineStatusRow {
            run_id: snap.run_id,
            pipeline_name: snap.pipeline_name,
            run_status: run_status_to_str(snap.run_status).into(),
            current_stage,
            current_stage_index: snap.current_stage_index,
            total_stages: snap.total_stages,
            stages,
        })
    }

    fn pipeline_next(&self, run_id: &str) -> Result<String, WorkspaceError> {
        let session = load_session(&self.workspace, run_id)?;
        let snap = session.snapshot();
        if snap.run_status == PipelineRunStatus::RunCompleted {
            return Ok("all stages completed".into());
        }
        let stage = snap.current_stage_name().unwrap_or("unknown");
        let idx = snap.current_stage_index as usize;
        let current = snap
            .stages
            .get(idx)
            .ok_or_else(|| WorkspaceError::InvalidState("stage index out of range".into()))?;
        let stage_def = session.pipeline.stages.get(idx);
        let gate_count = stage_def.map(|s| s.gate.len()).unwrap_or(0);
        let is_gate_only = stage_def
            .map(|s| s.skill_names().is_empty() && !s.gate.is_empty())
            .unwrap_or(false);
        // Gates run in every approval_mode (auto cannot bypass) — surface them.
        let gate_hint = if gate_count > 0 {
            format!("（完成前引擎将执行 {gate_count} 项机验 gate，任何 approval_mode 都不可绕过）")
        } else {
            String::new()
        };
        if current.status == StageStatus::StageInProgress {
            if is_gate_only {
                return Ok(format!(
                    "run gate: `popsicle pipeline stage complete {stage} --run {run_id}`（本 stage 仅机验 gate，无 artifact）{gate_hint}"
                ));
            }
            let approval_mode = load_project_config(&self.workspace.root)
                .map(|c| c.workflow.approval_mode)
                .unwrap_or_default();
            if current.requires_approval
                && current.approved_at == 0
                && stage_needs_explicit_confirm(approval_mode, stage, true)
            {
                return Ok(format!(
                    "approve then `popsicle pipeline stage complete {stage} --run {run_id} --confirm`{gate_hint}"
                ));
            }
            return Ok(format!(
                "popsicle pipeline stage complete {stage} --run {run_id}{gate_hint}"
            ));
        }
        Ok(format!("popsicle pipeline status --run {run_id}"))
    }

    fn complete_stage(
        &mut self,
        stage: &str,
        run_id: &str,
        confirm: bool,
    ) -> Result<StageCompleteRow, WorkspaceError> {
        let mut session = load_session(&self.workspace, run_id)?;
        let snap = session.snapshot();
        let current_name = snap.current_stage_name().unwrap_or("");
        if current_name != stage {
            return Err(WorkspaceError::InvalidState(format!(
                "current stage is `{current_name}`, not `{stage}`"
            )));
        }
        let idx = session.run.current_stage_index as usize;
        // Machine gate axis: evaluated for EVERY approval_mode BEFORE the human
        // approval axis; `auto` cannot bypass it. Fail-closed.
        let product = self
            .state
            .runs
            .get(run_id)
            .map(|r| r.issue_key.clone())
            .and_then(|key| self.state.issues.get(&key).map(|i| i.product_id.clone()))
            .unwrap_or_default();
        self.require_stage_documents(&session, idx, run_id, stage)?;
        let gates = session
            .pipeline
            .stages
            .get(idx)
            .map(|s| s.gate.clone())
            .unwrap_or_default();
        if !gates.is_empty() {
            let config = load_project_config(&self.workspace.root).unwrap_or_default();
            let mut evidence = load_evidence(&self.workspace, run_id);
            let ctx = crate::gate::GateContext {
                root: &self.workspace.root,
                product: &product,
                run_id,
                stage,
                base_sha: &evidence.base_sha.clone(),
                checks: &config.checks,
            };
            let reports = crate::gate::evaluate_stage_gates(&ctx, &gates);
            evidence
                .checks
                .extend(reports.iter().filter_map(|r| r.record.clone()));
            save_evidence(&self.workspace, &evidence)?;
            if let Some(failed) = reports.iter().find(|r| !r.passed) {
                return Err(WorkspaceError::InvalidState(format!(
                    "gate:{stage}:{} — {}",
                    failed.name, failed.detail
                )));
            }
        }
        let requires_approval = session
            .stages
            .get(idx)
            .map(|s| s.requires_approval)
            .unwrap_or(false);
        let approval_mode = load_project_config(&self.workspace.root)
            .map(|c| c.workflow.approval_mode)
            .unwrap_or_default();
        let needs_confirm = stage_needs_explicit_confirm(approval_mode, stage, requires_approval);
        if needs_confirm && !confirm {
            return Err(WorkspaceError::InvalidState(format!(
                "lock:{stage}:rerun `popsicle pipeline stage complete {stage} --run {run_id} --confirm`"
            )));
        }
        if requires_approval {
            session
                .approve_current(1)
                .map_err(|e| WorkspaceError::InvalidState(format!("approve failed: {e:?}")))?;
        }
        let issue_key = self
            .state
            .runs
            .get(run_id)
            .map(|r| r.issue_key.as_str())
            .unwrap_or("");
        session.set_span_sink(crate::telemetry_bridge::session_span_sink(
            &self.workspace.root,
            issue_key,
        ));
        session
            .complete_current()
            .map_err(|e| WorkspaceError::InvalidState(format!("complete failed: {e:?}")))?;
        save_session(&self.workspace, &session)?;
        let snap = session.snapshot();
        Ok(StageCompleteRow {
            current_stage: snap.current_stage_name().unwrap_or("done").into(),
            downstream_ready: snap.run_status != PipelineRunStatus::RunCompleted,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryProvenance {
    pub executable_path: String,
    pub workspace_root: String,
    pub workspace_source: String,
    pub global_config_path: String,
    pub registered_projects: usize,
    pub package: String,
    pub build_source: String,
    pub expected_workspace_binary: String,
    /// The workspace builds its own `target/debug/popsicle` (popsicle-new dev repo).
    pub dev_workspace: bool,
    pub current_workspace_binary_match: bool,
    pub used_parent_binary: bool,
    pub used_system_binary: bool,
    pub used_local_bin: bool,
}

impl BinaryProvenance {
    /// In a dev workspace the running binary must be the workspace's own build.
    /// In a regular project (installed binary) any provenance is acceptable.
    pub fn is_trusted(&self) -> bool {
        !self.dev_workspace || self.current_workspace_binary_match
    }
}

pub fn binary_provenance() -> Result<BinaryProvenance, WorkspaceError> {
    let resolved = resolve_workspace_root(None)?;
    binary_provenance_for(&Workspace::at(resolved.root), resolved.source)
}

pub fn binary_provenance_for(
    workspace: &Workspace,
    source: WorkspaceSource,
) -> Result<BinaryProvenance, WorkspaceError> {
    let exe = std::env::current_exe().map_err(|e| io_err(e.to_string()))?;
    let expected = workspace.expected_binary();
    let exe_canon = fs::canonicalize(&exe).unwrap_or(exe.clone());
    let dev_workspace = expected.exists();
    let expected_canon = fs::canonicalize(&expected).unwrap_or(expected.clone());
    let home = std::env::var("HOME").ok().map(PathBuf::from);
    let used_system = home
        .as_ref()
        .map(|h| h.join(".cargo/bin/popsicle"))
        .and_then(|p| fs::canonicalize(p).ok())
        .is_some_and(|sys| sys == exe_canon);
    let used_local_bin = home
        .as_ref()
        .map(|h| h.join(".local/bin/popsicle"))
        .and_then(|p| fs::canonicalize(p).ok())
        .is_some_and(|local| local == exe_canon);
    let used_parent = workspace
        .root
        .parent()
        .map(|p| p.join("target/debug/popsicle"))
        .and_then(|p| fs::canonicalize(p).ok())
        .is_some_and(|parent| parent == exe_canon && parent != expected_canon);
    let global_cfg = global_config_path()?;
    let registered_projects = crate::global_config::load_global_config()
        .map(|c| c.projects.len())
        .unwrap_or(0);
    Ok(BinaryProvenance {
        executable_path: exe_canon.display().to_string(),
        workspace_root: workspace.root.display().to_string(),
        workspace_source: source.as_str().to_string(),
        global_config_path: global_cfg.display().to_string(),
        registered_projects,
        package: "cli-ux".into(),
        build_source: "popsicle-new/crates/cli-ux".into(),
        expected_workspace_binary: expected_canon.display().to_string(),
        dev_workspace,
        current_workspace_binary_match: exe_canon == expected_canon,
        used_parent_binary: used_parent,
        used_system_binary: used_system,
        used_local_bin,
    })
}

/// Parsed subset of `intent-coder/tools/<name>/tool.yaml` for `popsicle tool run`.
#[derive(Debug, Default)]
struct ToolSpec {
    required_args: Vec<String>,
    defaults: BTreeMap<String, String>,
    command: String,
}

fn resolve_tool_yaml(workspace: &Workspace, tool: &str) -> Result<PathBuf, WorkspaceError> {
    [
        workspace
            .root
            .join(format!("intent-coder/tools/{tool}/tool.yaml")),
        workspace.root.join(format!(
            ".popsicle/modules/intent-coder/tools/{tool}/tool.yaml"
        )),
        workspace
            .root
            .join(format!(".popsicle/tools/{tool}/tool.yaml")),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or_else(|| WorkspaceError::NotFound(format!("{tool} tool.yaml")))
}

fn parse_tool_spec(content: &str) -> Result<ToolSpec, WorkspaceError> {
    let command = content
        .split("command: |")
        .nth(1)
        .ok_or_else(|| WorkspaceError::InvalidState("tool.yaml missing command".into()))?
        .trim()
        .to_string();
    let mut spec = ToolSpec {
        command,
        ..ToolSpec::default()
    };
    let args_section = content
        .split("args:")
        .nth(1)
        .and_then(|s| s.split("command:").next())
        .unwrap_or("");
    let mut current_arg: Option<String> = None;
    for line in args_section.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix("- name:") {
            current_arg = Some(name.trim().to_string());
            continue;
        }
        let Some(arg) = current_arg.as_ref() else {
            continue;
        };
        if trimmed.starts_with("required:") && trimmed.contains("true") {
            spec.required_args.push(arg.clone());
        }
        if let Some(rest) = trimmed.strip_prefix("default:") {
            let value = rest.trim().trim_matches('"').trim_matches('\'').to_string();
            spec.defaults.insert(arg.clone(), value);
        }
    }
    Ok(spec)
}

fn render_tool_command(spec: &ToolSpec, args: &BTreeMap<String, String>) -> String {
    let mut rendered = spec.command.clone();
    for (name, default) in &spec.defaults {
        let value = args.get(name).cloned().unwrap_or_else(|| default.clone());
        rendered = rendered.replace(&format!("{{{{{name}}}}}"), &value);
    }
    for (name, value) in args {
        rendered = rendered.replace(&format!("{{{{{name}}}}}"), value);
    }
    // Any leftover placeholders → empty (optional args omitted from CLI).
    while let Some(start) = rendered.find("{{") {
        let Some(end) = rendered[start..].find("}}") else {
            break;
        };
        rendered.replace_range(start..start + end + 2, "");
    }
    rendered
}

/// Run a bundled workspace tool by name (`intent-validate`, `mermaid-diagram`, …).
pub fn run_tool(
    workspace: &Workspace,
    tool: &str,
    args: &BTreeMap<String, String>,
) -> Result<i32, WorkspaceError> {
    let tool_yaml = resolve_tool_yaml(workspace, tool)?;
    let content = fs::read_to_string(&tool_yaml).map_err(io_err)?;
    let spec = parse_tool_spec(&content)?;
    for required in &spec.required_args {
        if !args.contains_key(required) && !spec.defaults.contains_key(required) {
            return Err(WorkspaceError::InvalidState(format!(
                "tool {tool} requires {required}="
            )));
        }
    }
    let rendered = render_tool_command(&spec, args);
    let status = ProcessCommand::new("sh")
        .arg("-c")
        .arg(&rendered)
        .current_dir(&workspace.root)
        .status()
        .map_err(|e| io_err(e.to_string()))?;
    Ok(status.code().unwrap_or(1))
}

pub fn run_intent_validate(
    workspace: &Workspace,
    path: &str,
    format: &str,
) -> Result<i32, WorkspaceError> {
    run_intent_validate_opts(workspace, path, format, false, false)
}

/// The intent-lang CLI flag that pulls `@asis` intents into Z3 (feedback #20).
fn asis_flag(include_asis: bool) -> String {
    if include_asis {
        "--include-asis".to_string()
    } else {
        String::new()
    }
}

/// `merge=true` (feedback #14): instead of per-file `intent check` (which emits
/// `W0010: realized_by references unknown declaration` for cross-file links),
/// concatenate each product's `intents/*.intent` into one temp program and check
/// it once — whole-program scope, no cross-file noise. Falls back to the normal
/// per-file/dir behavior when the path implies no product `intents/` dir.
///
/// `include_asis=true` (feedback #20): pass `--include-asis` so `@asis` (legacy
/// as-is) intents participate in Z3 instead of being `asis-skipped` — the
/// migration case where "what legacy actually does" is exactly what to lock down.
pub fn run_intent_validate_opts(
    workspace: &Workspace,
    path: &str,
    format: &str,
    merge: bool,
    include_asis: bool,
) -> Result<i32, WorkspaceError> {
    let code = if merge {
        run_intent_validate_merged(workspace, path, format, include_asis)?
    } else {
        let mut args = BTreeMap::new();
        args.insert("path".into(), path.to_string());
        args.insert("format".into(), format.to_string());
        args.insert("include_asis".into(), asis_flag(include_asis));
        run_tool(workspace, "intent-validate", &args)?
    };
    if code != 0 {
        return Ok(code);
    }
    let findings = crate::intent_goal_trace::check_products_goal_trace(&workspace.root, path)
        .map_err(WorkspaceError::InvalidState)?;
    if findings.is_empty() {
        return Ok(0);
    }
    if format == "json" {
        crate::intent_goal_trace::print_goal_trace_json(&findings);
    } else {
        crate::intent_goal_trace::print_goal_trace_text(&findings);
    }
    Ok(1)
}

/// Merged whole-program `intent check` per product (feedback #14). Returns the
/// worst exit code across products; falls back to a plain per-file/dir check when
/// the path implies no product `intents/` dir (e.g. a single `.intent` file).
fn run_intent_validate_merged(
    workspace: &Workspace,
    path: &str,
    format: &str,
    include_asis: bool,
) -> Result<i32, WorkspaceError> {
    let products = crate::intent_goal_trace::product_intent_dirs(&workspace.root, path)
        .map_err(WorkspaceError::InvalidState)?;
    if products.is_empty() {
        let mut args = BTreeMap::new();
        args.insert("path".into(), path.to_string());
        args.insert("format".into(), format.to_string());
        args.insert("include_asis".into(), asis_flag(include_asis));
        return run_tool(workspace, "intent-validate", &args);
    }
    let mut worst = 0;
    for (product, intents_dir) in products {
        let merged = crate::intent_goal_trace::merge_product_intents(&intents_dir)
            .map_err(WorkspaceError::InvalidState)?;
        if merged.trim().is_empty() {
            continue;
        }
        let tmp = std::env::temp_dir().join(format!(
            "popsicle-merged-{}-{}-{}.intent",
            product,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::write(&tmp, &merged).map_err(io_err)?;
        let mut args = BTreeMap::new();
        args.insert("path".into(), tmp.to_string_lossy().into_owned());
        args.insert("format".into(), format.to_string());
        args.insert("include_asis".into(), asis_flag(include_asis));
        let code = run_tool(workspace, "intent-validate", &args);
        let _ = fs::remove_file(&tmp);
        if code? != 0 {
            worst = 1;
        }
    }
    Ok(worst)
}

/// One-time import when a workspace still has Phase 1 `state.tsv` but no `state.db`.
fn import_legacy_tsv_if_needed(workspace: &Workspace) -> Result<(), WorkspaceError> {
    if workspace.db_path().is_file() {
        return Ok(());
    }
    let tsv = if workspace.state_path().is_file() {
        workspace.state_path()
    } else {
        let legacy_tsv = workspace.legacy_self_host_dir().join(STATE_FILE);
        if legacy_tsv.is_file() {
            legacy_tsv
        } else {
            return Ok(());
        }
    };
    workspace.ensure_layout()?;
    let state = load_state_tsv_from(&tsv)?;
    let mut db = SqliteStateDb::open(&workspace.db_path())?;
    db.save(&state.to_snapshot())?;
    if tsv == workspace.state_path() {
        fs::rename(&tsv, tsv.with_extension("tsv.migrated")).map_err(io_err)?;
    } else {
        fs::rename(&tsv, workspace.state_path().with_extension("tsv.migrated")).map_err(io_err)?;
    }
    Ok(())
}

fn relocate_legacy_self_host_if_needed(workspace: &Workspace) -> Result<bool, WorkspaceError> {
    let legacy_dir = workspace.legacy_self_host_dir();
    if !legacy_dir.is_dir() || workspace.db_path().is_file() {
        return Ok(false);
    }
    relocate_legacy_self_host(workspace, false)
}

pub fn relocate_legacy_self_host(
    workspace: &Workspace,
    dry_run: bool,
) -> Result<bool, WorkspaceError> {
    let legacy_dir = workspace.legacy_self_host_dir();
    if !legacy_dir.is_dir() {
        return Ok(false);
    }
    if workspace.db_path().is_file() {
        return Ok(false);
    }
    if dry_run {
        return Ok(true);
    }
    workspace.ensure_layout()?;
    let legacy_db = legacy_dir.join(DB_FILE);
    if legacy_db.is_file() {
        fs::rename(&legacy_db, workspace.db_path()).map_err(io_err)?;
    }
    move_dir_contents(&legacy_dir.join(RUNS_DIR), &workspace.runs_dir())?;
    for entry in fs::read_dir(&legacy_dir).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == DB_FILE || name_str == RUNS_DIR {
            continue;
        }
        let dest = workspace.popsicle_dir().join(&name);
        if dest.exists() {
            continue;
        }
        fs::rename(entry.path(), dest).map_err(io_err)?;
    }
    remove_dir_if_empty(&legacy_dir)?;
    Ok(true)
}

fn cleanup_stale_legacy_self_host_subdir(
    workspace: &Workspace,
    dry_run: bool,
) -> Result<bool, WorkspaceError> {
    let legacy_dir = workspace.legacy_self_host_dir();
    if !legacy_dir.is_dir() || !workspace.db_path().is_file() {
        return Ok(false);
    }
    if dry_run {
        return Ok(true);
    }
    move_dir_contents(&legacy_dir.join(RUNS_DIR), &workspace.runs_dir())?;
    for entry in fs::read_dir(&legacy_dir).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str == RUNS_DIR {
            continue;
        }
        let dest = workspace.popsicle_dir().join(&name);
        if dest.exists() {
            continue;
        }
        fs::rename(entry.path(), dest).map_err(io_err)?;
    }
    remove_dir_if_empty(&legacy_dir)?;
    Ok(true)
}

fn move_dir_contents(from: &Path, to: &Path) -> Result<(), WorkspaceError> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to).map_err(io_err)?;
    for entry in fs::read_dir(from).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let dest = to.join(entry.file_name());
        if dest.exists() {
            continue;
        }
        fs::rename(entry.path(), dest).map_err(io_err)?;
    }
    remove_dir_if_empty(from)?;
    Ok(())
}

fn remove_dir_if_empty(path: &Path) -> Result<(), WorkspaceError> {
    if !path.is_dir() {
        return Ok(());
    }
    if fs::read_dir(path).map_err(io_err)?.next().is_some() {
        return Ok(());
    }
    fs::remove_dir(path).map_err(io_err)
}

fn load_state_sqlite(workspace: &Workspace) -> Result<StoreState, WorkspaceError> {
    workspace.ensure_layout()?;
    if !workspace.db_path().is_file() {
        return Ok(StoreState::default());
    }
    let db = SqliteStateDb::open(&workspace.db_path())?;
    Ok(StoreState::from_snapshot(db.load()?))
}

fn legacy_workspace_artifacts(workspace: &Workspace) -> Vec<&'static str> {
    let mut out = Vec::new();
    if workspace.legacy_db_path().is_file() {
        out.push("legacy_popsicle_db");
    }
    if workspace.state_path().is_file() {
        out.push("legacy_state_tsv");
    }
    if workspace.legacy_self_host_dir().is_dir() {
        out.push("legacy_self_host_subdir");
    }
    out
}

fn purge_legacy_workspace_files(
    workspace: &Workspace,
    dry_run: bool,
) -> Result<Vec<String>, WorkspaceError> {
    let mut removed = Vec::new();
    let legacy_db = workspace.legacy_db_path();
    if legacy_db.is_file() {
        removed.push("legacy_popsicle_db".to_string());
        if !dry_run {
            fs::remove_file(&legacy_db).map_err(io_err)?;
        }
    }
    Ok(removed)
}

fn load_state_tsv(workspace: &Workspace) -> Result<StoreState, WorkspaceError> {
    load_state_tsv_from(&workspace.state_path())
}

fn load_state_tsv_from(path: &Path) -> Result<StoreState, WorkspaceError> {
    if !path.is_file() {
        return Ok(StoreState::default());
    }
    let content = fs::read_to_string(path).map_err(io_err)?;
    let mut state = StoreState::default();
    for line in content.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        match cols.first().copied() {
            Some("meta") if cols.len() >= 3 => match cols[1] {
                "next_issue_num" => state.next_issue_num = cols[2].parse().unwrap_or(1),
                "next_run_num" => state.next_run_num = cols[2].parse().unwrap_or(1),
                "next_doc_num" => state.next_doc_num = cols[2].parse().unwrap_or(1),
                _ => {}
            },
            Some("issue") if cols.len() >= 9 => {
                let key = cols[1].to_string();
                let legacy = cols[6].to_string();
                state.issues.insert(
                    key.clone(),
                    IssueRow {
                        key,
                        issue_type: cols[2].into(),
                        priority: cols[3].into(),
                        status: cols[4].into(),
                        title: cols[5].into(),
                        product_id: legacy.clone(),
                        spec_id: legacy,
                        pipeline: if cols[7].is_empty() {
                            None
                        } else {
                            Some(cols[7].into())
                        },
                        description: cols[8].into(),
                        epic_task_id: cols
                            .get(9)
                            .filter(|s| !s.is_empty())
                            .map(|s| (*s).to_string()),
                    },
                );
            }
            Some("run") if cols.len() >= 6 => {
                let run_id = cols[1].to_string();
                state.runs.insert(
                    run_id.clone(),
                    RunRow {
                        run_id,
                        issue_key: cols[2].into(),
                        pipeline_name: cols[3].into(),
                        spec_id: cols[4].into(),
                        spec_locked: cols[5] == "true",
                    },
                );
            }
            Some("issue_task") if cols.len() >= 8 => {
                state.issue_tasks.push(IssueTaskLink {
                    issue_key: cols[1].into(),
                    sort_order: cols[2].parse().unwrap_or(0),
                    role: cols[3].into(),
                    task_id: optional_tsv_field(cols[4]),
                    proposed_title: optional_tsv_field(cols[5]),
                    journey_stage: optional_tsv_field(cols[6]),
                    source: cols[7].into(),
                });
            }
            Some("doc") if cols.len() >= 7 => {
                let id = cols[1].to_string();
                state.documents.insert(
                    id.clone(),
                    DocumentRow {
                        id,
                        doc_type: cols[2].into(),
                        title: cols[3].into(),
                        status: cols[4].into(),
                        version: cols[5].parse().unwrap_or(1),
                        parent_id: None,
                        file_path: cols[6].into(),
                        body: String::new(),
                    },
                );
            }
            _ => {}
        }
    }
    Ok(state)
}

fn io_err(e: impl ToString) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

fn parse_issue_type(raw: &str) -> Result<(), WorkspaceError> {
    match raw {
        "product" | "technical" | "bug" | "idea" => Ok(()),
        other => Err(WorkspaceError::InvalidState(format!(
            "unknown issue type: {other}"
        ))),
    }
}

fn count_occurrences(haystack: &str, needle: &str) -> usize {
    haystack.matches(needle).count()
}

fn normalize_issue_rows(workspace: &Workspace, state: &mut StoreState) -> bool {
    let mut changed = false;
    for row in state.issues.values_mut() {
        let before_product = row.product_id.clone();
        let before_spec = row.spec_id.clone();
        crate::workspace_readers::backfill_issue_products(
            &workspace.root,
            &mut row.product_id,
            &mut row.spec_id,
        );
        if row.product_id != before_product || row.spec_id != before_spec {
            changed = true;
        }
    }
    for run in state.runs.values_mut() {
        let before = run.spec_id.clone();
        if let Ok(resolved) =
            crate::workspace_readers::resolve_product_id(&workspace.root, &run.spec_id)
        {
            run.spec_id = resolved;
        }
        if run.spec_id != before {
            changed = true;
        }
    }
    changed
}

fn normalize_issue_tasks(state: &mut StoreState) {
    for issue in state.issues.values() {
        let has_links = state.issue_tasks.iter().any(|l| l.issue_key == issue.key);
        if has_links {
            continue;
        }
        if let Some(epic) = issue.epic_task_id.as_ref().filter(|s| !s.is_empty()) {
            state.issue_tasks.push(IssueTaskLink {
                issue_key: issue.key.clone(),
                role: "linked".into(),
                task_id: Some(epic.clone()),
                proposed_title: None,
                journey_stage: None,
                source: "epic-migrate".into(),
                sort_order: 0,
            });
        }
    }
}

fn optional_tsv_field(raw: &str) -> Option<String> {
    if raw.is_empty() {
        None
    } else {
        Some(raw.to_string())
    }
}

fn issue_row_to_domain(row: &IssueRow) -> Issue {
    let issue_type = match row.issue_type.as_str() {
        "technical" => IssueType::Technical,
        "bug" => IssueType::Bug,
        "idea" => IssueType::Idea,
        _ => IssueType::Product,
    };
    Issue {
        key: row.key.clone(),
        title: row.title.clone(),
        description: row.description.clone(),
        issue_type,
        pipeline: row.pipeline.clone(),
        spec_id: row.product_id.clone(),
    }
}

/// Load a pipeline definition (used by CLI and Tauri UI).
/// Check names some pipeline gate references that the project neither binds
/// nor skips — every stage gated on one of them will fail.
pub fn unbound_checks(workspace: &Workspace) -> Vec<String> {
    let config = load_project_config(&workspace.root).unwrap_or_default();
    let mut out: Vec<String> = list_pipeline_template_names(&workspace.root)
        .iter()
        .filter_map(|n| load_pipeline_def(workspace, n).ok())
        .flat_map(|p| p.check_names())
        .filter(|c| !config.checks.contains_key(c))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `{slice-name}` → `[TBD: slice-name]`; `{{…}}` is left alone (it already
/// counts as a placeholder).
fn mark_placeholders(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find('{') {
        let (head, tail) = rest.split_at(i);
        out.push_str(head);
        if let Some(after) = tail.strip_prefix("{{") {
            out.push_str("{{");
            rest = after;
            continue;
        }
        match tail[1..].find('}') {
            Some(j)
                if tail[1..1 + j]
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_ ".contains(c))
                    && j > 0 =>
            {
                out.push_str(&format!("[TBD: {}]", &tail[1..1 + j]));
                rest = &tail[j + 2..];
            }
            _ => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn load_pipeline_def(
    workspace: &Workspace,
    name: &str,
) -> Result<PipelineDef, WorkspaceError> {
    let (source, content) = resolve_pipeline(&workspace.root, name).ok_or_else(|| {
        WorkspaceError::NotFound(format!(
            "pipeline {name} (available: {})",
            list_pipeline_template_names(&workspace.root).join(", ")
        ))
    })?;
    PipelineDef::parse(&content, &source.describe()).map_err(|e| WorkspaceError::Io(e.to_string()))
}

fn session_path(workspace: &Workspace, run_id: &str) -> PathBuf {
    workspace.runs_dir().join(format!("{run_id}.json"))
}

/// What the engine observed during a run: the commit the run started from
/// and every check attempt (passed or not), in order.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RunEvidence {
    pub run_id: String,
    #[serde(default)]
    pub base_sha: String,
    #[serde(default)]
    pub checks: Vec<crate::gate::CheckRecord>,
}

pub(crate) fn evidence_path(workspace: &Workspace, run_id: &str) -> PathBuf {
    workspace.runs_dir().join(format!("{run_id}.evidence.json"))
}

pub fn load_evidence(workspace: &Workspace, run_id: &str) -> RunEvidence {
    fs::read_to_string(evidence_path(workspace, run_id))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| RunEvidence {
            run_id: run_id.to_string(),
            ..Default::default()
        })
}

fn save_evidence(workspace: &Workspace, evidence: &RunEvidence) -> Result<(), WorkspaceError> {
    let json = serde_json::to_string_pretty(evidence).map_err(|e| io_err(e.to_string()))?;
    fs::write(evidence_path(workspace, &evidence.run_id), json).map_err(io_err)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedSession {
    pipeline_name: String,
    run_id: String,
    run_status: String,
    current_stage_index: i64,
    total_stages: i64,
    stages: Vec<PersistedStage>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct PersistedStage {
    name: String,
    status: String,
    requires_approval: bool,
    approved_at: i64,
}

fn save_session(workspace: &Workspace, session: &PipelineSession) -> Result<(), WorkspaceError> {
    let persisted = PersistedSession {
        pipeline_name: session.pipeline.name.clone(),
        run_id: session.run.id.clone(),
        run_status: run_status_to_str(session.run.status).into(),
        current_stage_index: session.run.current_stage_index,
        total_stages: session.run.total_stages,
        stages: session
            .stages
            .iter()
            .map(|s| PersistedStage {
                name: s.name.clone(),
                status: stage_status_to_str(s.status).into(),
                requires_approval: s.requires_approval,
                approved_at: s.approved_at,
            })
            .collect(),
    };
    let json = serde_json::to_string_pretty(&persisted).map_err(|e| io_err(e.to_string()))?;
    fs::write(session_path(workspace, &session.run.id), json).map_err(io_err)?;
    Ok(())
}

/// Load a persisted pipeline session (used by CLI and Tauri UI).
pub(crate) fn load_session(
    workspace: &Workspace,
    run_id: &str,
) -> Result<PipelineSession, WorkspaceError> {
    let content = fs::read_to_string(session_path(workspace, run_id))
        .map_err(|_| WorkspaceError::NotFound(format!("run {run_id}")))?;
    let persisted: PersistedSession =
        serde_json::from_str(&content).map_err(|e| io_err(e.to_string()))?;
    let pipeline = load_pipeline_def(workspace, &persisted.pipeline_name)?;
    let mut session = PipelineSession::new_pending(&persisted.run_id, pipeline);
    if session.stages.len() != persisted.stages.len() {
        return Err(WorkspaceError::InvalidState(format!(
            "pipeline `{}` stage count changed since run `{}` was created",
            persisted.pipeline_name, persisted.run_id
        )));
    }
    session.run.status = run_status_from_str(&persisted.run_status);
    session.run.current_stage_index = persisted.current_stage_index;
    session.run.total_stages = persisted.total_stages;
    for (stage, saved) in session.stages.iter_mut().zip(persisted.stages.iter()) {
        stage.status = stage_status_from_str(&saved.status);
        stage.requires_approval = saved.requires_approval;
        stage.approved_at = saved.approved_at;
    }
    Ok(session)
}

fn alloc_run_id(counter: &mut u32) -> String {
    let n = *counter;
    *counter += 1;
    format!(
        "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        n,
        (n >> 8) & 0xffff,
        n & 0xfff,
        (n >> 4) & 0xfff,
        n as u64 * 0x1000000000001
    )
}

fn stage_status_to_str(s: StageStatus) -> &'static str {
    match s {
        StageStatus::StageBlocked => "blocked",
        StageStatus::StageReady => "ready",
        StageStatus::StageInProgress => "in_progress",
        StageStatus::StageCompleted => "completed",
        StageStatus::StageError => "error",
    }
}

fn stage_status_from_str(s: &str) -> StageStatus {
    match s {
        "ready" => StageStatus::StageReady,
        "in_progress" => StageStatus::StageInProgress,
        "completed" => StageStatus::StageCompleted,
        "error" => StageStatus::StageError,
        _ => StageStatus::StageBlocked,
    }
}

fn run_status_to_str(s: PipelineRunStatus) -> &'static str {
    match s {
        PipelineRunStatus::RunPending => "pending",
        PipelineRunStatus::RunInProgress => "in_progress",
        PipelineRunStatus::RunCompleted => "completed",
        PipelineRunStatus::RunBlocked => "blocked",
    }
}

fn run_status_from_str(s: &str) -> PipelineRunStatus {
    match s {
        "in_progress" => PipelineRunStatus::RunInProgress,
        "completed" => PipelineRunStatus::RunCompleted,
        "blocked" => PipelineRunStatus::RunBlocked,
        _ => PipelineRunStatus::RunPending,
    }
}

fn ws_err(e: storage::WorkspaceError) -> crate::CliError {
    let msg = e.to_string();
    if let Some(rest) = msg.strip_prefix("invalid state: lock:") {
        let mut parts = rest.splitn(3, ':');
        let stage = parts.next().unwrap_or("stage");
        let next = parts.next().unwrap_or("add --confirm");
        return crate::CliError::actionable(
            "lock",
            stage,
            next,
            "stage requires explicit approval",
        );
    }
    if let Some(rest) = msg.strip_prefix("invalid state: gate:") {
        let mut parts = rest.splitn(2, ':');
        let stage = parts.next().unwrap_or("stage");
        let detail = parts.next().unwrap_or("gate failed").trim();
        return crate::CliError::actionable(
            "gate",
            stage,
            "满足 gate 条件后重跑 `popsicle pipeline stage complete`；gate 在任何 approval_mode 都执行、auto 不可绕过",
            format!("machine gate failed: {detail}"),
        );
    }
    if let Some(rest) = msg.strip_prefix("invalid state: active-run:") {
        let mut parts = rest.splitn(2, ':');
        let run_id = parts.next().unwrap_or("run");
        let next = parts.next().unwrap_or("complete the active pipeline run");
        return crate::CliError::actionable(
            "pipeline",
            run_id,
            next,
            "issue already has an active run",
        );
    }
    if let Some(rest) = msg.strip_prefix("invalid state: spec-lock:") {
        let mut parts = rest.splitn(3, ':');
        let issue_spec = parts.next().unwrap_or("issue-spec");
        let provided = parts.next().unwrap_or("provided-spec");
        let next = parts.next().unwrap_or("omit --spec or pass the issue spec");
        return crate::CliError::actionable(
            "invalid-args",
            provided,
            next,
            format!("issue spec is `{issue_spec}`"),
        );
    }
    let (category, next) = match &e {
        storage::WorkspaceError::NotFound(id) => ("not-found", format!("check `{id}` exists")),
        storage::WorkspaceError::InvalidState(_) => ("pipeline", msg.clone()),
        storage::WorkspaceError::Io(msg) => ("io", msg.clone()),
    };
    crate::CliError::actionable(category, "workspace", next, msg)
}

/// Binary entrypoint domain (ADR-009 Phase 1 TSV backend).
pub struct WorkspaceDomain {
    store: LocalWorkspace,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceBootstrapOutcome {
    pub created: bool,
    pub intent_coder_installed: bool,
}

/// Runtime workspace bootstrap (not IDD `project-init`): `.popsicle/`, pipelines,
/// intent-coder module, and `project.yaml` / `AGENTS.md` agent block.
fn init_next_step(
    outcome: &WorkspaceBootstrapOutcome,
    lang: crate::project_config::AgentLanguage,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if outcome.intent_coder_installed {
        parts.push("intent-coder module installed".into());
    }
    if parts.is_empty() {
        crate::i18n::init_issue_create_hint(lang).to_string()
    } else {
        match lang {
            crate::project_config::AgentLanguage::ZhCn => format!(
                "{}；创建 issue 前请阅读 intent-coder/skills/issue-author/guide.md",
                parts.join("；")
            ),
            crate::project_config::AgentLanguage::En => format!(
                "{}; read intent-coder/skills/issue-author/guide.md before issue create",
                parts.join("; ")
            ),
        }
    }
}

pub fn bootstrap_workspace_at(root: &Path) -> Result<WorkspaceBootstrapOutcome, WorkspaceError> {
    let canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let workspace = Workspace::at(canon);
    let created = !workspace.popsicle_dir().is_dir();
    workspace.ensure_layout()?;
    let module = install_intent_coder_module(&workspace, false)?;
    ensure_project_config(&workspace.root)?;
    let mut store =
        LocalWorkspace::open_at_workspace_with_source(workspace, WorkspaceSource::LazyBootstrap)?;
    store.init()?;
    Ok(WorkspaceBootstrapOutcome {
        created,
        intent_coder_installed: module.installed,
    })
}

fn is_missing_workspace_error(err: &WorkspaceError) -> bool {
    matches!(
        err,
        WorkspaceError::InvalidState(msg) if msg == "no .popsicle workspace root found"
            || msg.contains("not a popsicle workspace")
    )
}

impl WorkspaceDomain {
    pub fn open() -> Result<Self, crate::CliError> {
        Self::open_with_lazy(None)
    }

    pub fn open_with(cli_project: Option<&str>) -> Result<Self, crate::CliError> {
        LocalWorkspace::open_with(cli_project)
            .map(|store| Self { store })
            .map_err(ws_err)
    }

    /// Resolve an existing workspace, or lazily bootstrap cwd / `--project` when none exists.
    pub fn open_with_lazy(cli_project: Option<&str>) -> Result<Self, crate::CliError> {
        if let Some(p) = cli_project.filter(|s| !s.is_empty()) {
            let canon = fs::canonicalize(Path::new(p)).unwrap_or_else(|_| PathBuf::from(p));
            if canon.join(".popsicle").is_dir() {
                return Self::open_with(Some(p));
            }
            bootstrap_workspace_at(&canon).map_err(ws_err)?;
            return LocalWorkspace::open_resolved(ResolvedWorkspace {
                root: canon,
                source: WorkspaceSource::LazyBootstrap,
            })
            .map(|store| Self { store })
            .map_err(ws_err);
        }
        match LocalWorkspace::open_with(None) {
            Ok(store) => Ok(Self { store }),
            Err(e) if is_missing_workspace_error(&e) => {
                let cwd = std::env::current_dir().map_err(|e| ws_err(io_err(e)))?;
                bootstrap_workspace_at(&cwd).map_err(ws_err)?;
                let root = fs::canonicalize(&cwd).unwrap_or(cwd);
                LocalWorkspace::open_resolved(ResolvedWorkspace {
                    root,
                    source: WorkspaceSource::LazyBootstrap,
                })
                .map(|store| Self { store })
                .map_err(ws_err)
            }
            Err(e) => Err(ws_err(e)),
        }
    }

    /// Open for `popsicle init`: when no `.popsicle/` exists anywhere up the
    /// tree, bootstrap the current directory as a new workspace root.
    pub fn open_or_bootstrap() -> Result<Self, crate::CliError> {
        Self::open_or_bootstrap_with(None)
    }

    pub fn open_or_bootstrap_with(cli_project: Option<&str>) -> Result<Self, crate::CliError> {
        let resolved = resolve_init_root(cli_project).map_err(ws_err)?;
        LocalWorkspace::open_resolved(resolved)
            .map(|store| Self { store })
            .map_err(ws_err)
    }

    pub fn workspace_root(&self) -> &std::path::Path {
        &self.store.workspace.root
    }

    pub fn workspace_source(&self) -> WorkspaceSource {
        self.store.workspace_source
    }

    pub fn project_language(&self) -> crate::project_config::AgentLanguage {
        load_project_config(&self.store.workspace.root)
            .map(|c| c.agent.language)
            .unwrap_or_else(|_| crate::project_config::detect_default_language())
    }
}

impl crate::CliDomain for WorkspaceDomain {
    fn workspace_root(&self) -> Result<&std::path::Path, crate::CliError> {
        Ok(WorkspaceDomain::workspace_root(self))
    }

    fn project_language(&self) -> crate::project_config::AgentLanguage {
        WorkspaceDomain::project_language(self)
    }

    fn current_workspace(&self) -> Result<BTreeMap<String, String>, crate::CliError> {
        Ok(BTreeMap::from([
            (
                "workspace_root".into(),
                self.store.workspace.root.display().to_string(),
            ),
            (
                "workspace_source".into(),
                self.store.workspace_source.as_str().to_string(),
            ),
        ]))
    }
    fn init_workspace(&mut self) -> Result<crate::InitResult, crate::CliError> {
        let outcome = bootstrap_workspace_at(&self.store.workspace.root).map_err(ws_err)?;
        let project_cfg = load_project_config(&self.store.workspace.root).map_err(ws_err)?;
        self.store = LocalWorkspace::open_resolved(ResolvedWorkspace {
            root: self.store.workspace.root.clone(),
            source: self.store.workspace_source,
        })
        .map_err(ws_err)?;
        let lang = project_cfg.agent.language;
        let next_step = init_next_step(&outcome, lang);
        let next_with_config = if project_cfg.workflow.sync_agents_md {
            match lang {
                crate::project_config::AgentLanguage::ZhCn => {
                    format!("{next_step}；项目偏好已同步到 AGENTS.md")
                }
                crate::project_config::AgentLanguage::En => {
                    format!("{next_step}; project preferences synced to AGENTS.md")
                }
            }
        } else {
            next_step
        };
        Ok(crate::InitResult {
            workspace_ready: true,
            has_next_step: true,
            next_step: next_with_config,
        })
    }

    fn create_issue(
        &mut self,
        issue_type: &str,
        title: &str,
        product_id: &str,
        pipeline: Option<&str>,
        priority: &str,
        description: &str,
        epic_task_id: Option<&str>,
        linked_task_ids: &[&str],
        proposed_tasks: &[(String, Option<String>)],
    ) -> Result<crate::IssueCreateResult, crate::CliError> {
        let row = self
            .store
            .create_issue(
                issue_type,
                title,
                product_id,
                pipeline,
                priority,
                description,
                epic_task_id,
                linked_task_ids,
                proposed_tasks,
            )
            .map_err(ws_err)?;
        let agent_context = crate::project_config::agent_prompt_context(&self.store.workspace.root);
        Ok(crate::IssueCreateResult {
            key: row.key,
            product_id: row.product_id,
            pipeline: row.pipeline,
            agent_context,
        })
    }

    fn list_issues(&self) -> Result<Vec<BTreeMap<String, String>>, crate::CliError> {
        self.store
            .list_issues()
            .map(|rows| {
                rows.into_iter()
                    .map(|issue| {
                        BTreeMap::from([
                            ("key".into(), issue.key),
                            ("type".into(), issue.issue_type),
                            ("priority".into(), issue.priority),
                            ("status".into(), issue.status),
                            ("title".into(), issue.title),
                            ("product".into(), issue.product_id),
                        ])
                    })
                    .collect()
            })
            .map_err(ws_err)
    }

    fn show_issue(&self, key: &str) -> Result<BTreeMap<String, String>, crate::CliError> {
        let issue = self.store.get_issue(key).map_err(ws_err)?;
        let mut fields = BTreeMap::from([
            ("key".into(), issue.key),
            ("type".into(), issue.issue_type),
            ("priority".into(), issue.priority),
            ("status".into(), issue.status),
            ("title".into(), issue.title),
            ("product".into(), issue.product_id),
            ("description".into(), issue.description),
        ]);
        if let Some(p) = issue.pipeline {
            fields.insert("pipeline".into(), p);
        }
        if let Some(epic) = issue.epic_task_id {
            fields.insert("epic_task_id".into(), epic);
        }
        let task_links = self.store.list_issue_tasks(key).map_err(ws_err)?;
        fields.insert("task_link_count".into(), task_links.len().to_string());
        for (idx, link) in task_links.iter().enumerate() {
            fields.insert(format!("task_link_{idx}_role"), link.role.clone());
            if let Some(task_id) = &link.task_id {
                fields.insert(format!("task_link_{idx}_task_id"), task_id.clone());
            }
            if let Some(title) = &link.proposed_title {
                fields.insert(format!("task_link_{idx}_proposed_title"), title.clone());
            }
            if let Some(stage) = &link.journey_stage {
                fields.insert(format!("task_link_{idx}_journey_stage"), stage.clone());
            }
            fields.insert(format!("task_link_{idx}_source"), link.source.clone());
        }
        let run_ids = self.store.run_ids_for_issue(key);
        fields.insert("run_count".into(), run_ids.len().to_string());
        if let Some(active) = self.store.active_run_id(key).map_err(ws_err)? {
            fields.insert("active_run_id".into(), active);
        }
        for (idx, run_id) in run_ids.iter().enumerate() {
            fields.insert(format!("run_{idx}_id"), run_id.clone());
        }
        Ok(fields)
    }

    fn close_issue(
        &mut self,
        key: &str,
        no_run: Option<&str>,
    ) -> Result<BTreeMap<String, String>, crate::CliError> {
        let issue = self.store.close_issue(key, no_run).map_err(ws_err)?;
        Ok(BTreeMap::from([
            ("key".into(), issue.key),
            ("issue_status".into(), issue.status),
            ("title".into(), issue.title),
        ]))
    }

    fn link_issue_tasks(
        &mut self,
        key: &str,
        task_ids: &[&str],
        replace: bool,
        drop_proposed: bool,
    ) -> Result<crate::IssueLinkResult, crate::CliError> {
        let links = self
            .store
            .link_issue_tasks(key, task_ids, replace, drop_proposed)
            .map_err(ws_err)?;
        let linked_count = links.iter().filter(|l| l.role == "linked").count();
        Ok(crate::IssueLinkResult {
            links_updated: true,
            linked_count,
            task_link_count: links.len(),
        })
    }

    fn start_issue(
        &mut self,
        key: &str,
        spec_id: &str,
        pipeline: &str,
    ) -> Result<crate::IssueStartResult, crate::CliError> {
        let run = self
            .store
            .start_issue(key, spec_id, pipeline)
            .map_err(ws_err)?;
        let agent_context = crate::project_config::agent_prompt_context(&self.store.workspace.root);
        Ok(crate::IssueStartResult {
            run_created: true,
            spec_locked: run.spec_locked,
            has_run_id: !run.run_id.is_empty(),
            run_id: run.run_id,
            agent_context,
        })
    }

    fn create_doc(
        &mut self,
        skill: &str,
        title: &str,
        run_id: &str,
    ) -> Result<crate::DocCreateResult, crate::CliError> {
        let doc = self
            .store
            .create_doc(skill, title, run_id)
            .map_err(ws_err)?;
        Ok(crate::DocCreateResult {
            artifact_file_exists: doc.artifact_file_exists,
            document_row_exists: true,
            has_doc_id: true,
            doc_id: doc.doc_id,
            file_path: doc.file_path,
            agent_context: doc.agent_context,
        })
    }

    fn list_docs(
        &self,
        run_id: Option<&str>,
    ) -> Result<Vec<BTreeMap<String, String>>, crate::CliError> {
        self.store
            .list_docs(run_id)
            .map(|rows| {
                rows.into_iter()
                    .map(|doc| {
                        BTreeMap::from([
                            ("id".into(), doc.id),
                            ("title".into(), doc.title),
                            ("doc_type".into(), doc.doc_type),
                            ("file_path".into(), doc.file_path),
                        ])
                    })
                    .collect()
            })
            .map_err(ws_err)
    }

    fn show_doc(&self, doc_id: &str) -> Result<BTreeMap<String, String>, crate::CliError> {
        let doc = self.store.get_doc(doc_id).map_err(ws_err)?;
        Ok(BTreeMap::from([
            ("id".into(), doc.id),
            ("title".into(), doc.title),
            ("doc_type".into(), doc.doc_type),
            ("status".into(), doc.status),
            ("file_path".into(), doc.file_path),
        ]))
    }

    fn check_doc(&self, doc_id: &str) -> Result<BTreeMap<String, String>, crate::CliError> {
        let check = self.store.check_doc(doc_id).map_err(ws_err)?;
        let mut fields = BTreeMap::from([
            ("doc_id".into(), check.doc_id.clone()),
            ("file_path".into(), check.file_path.clone()),
            ("file_exists".into(), check.file_exists.to_string()),
            (
                "frontmatter_complete".into(),
                check.frontmatter_complete.to_string(),
            ),
            ("body_filled".into(), check.body_filled.to_string()),
            (
                "placeholder_count".into(),
                check.placeholder_count.to_string(),
            ),
            (
                "checkboxes_total".into(),
                check.checkboxes_total.to_string(),
            ),
            (
                "checkboxes_checked".into(),
                check.checkboxes_checked.to_string(),
            ),
            (
                "guard_failures".into(),
                serde_json::to_string(&check.guard_failures).unwrap_or_default(),
            ),
            ("passed".into(), check.passed.to_string()),
        ]);
        if check.passed {
            if let Some(run_id) =
                crate::telemetry_bridge::run_id_from_artifact_path(&check.file_path)
            {
                fields.insert(
                    "telemetry_gen_ai_hint".into(),
                    crate::telemetry_bridge::gen_ai_hint(&run_id, &check.doc_id),
                );
            }
        }
        Ok(fields)
    }

    fn pipeline_status(&self, run_id: &str) -> Result<BTreeMap<String, String>, crate::CliError> {
        let snap = self.store.pipeline_status(run_id).map_err(ws_err)?;
        let mut fields = BTreeMap::from([
            ("run_id".into(), snap.run_id),
            ("pipeline".into(), snap.pipeline_name),
            ("run_status".into(), snap.run_status),
            ("current_stage".into(), snap.current_stage),
            (
                "current_stage_index".into(),
                snap.current_stage_index.to_string(),
            ),
            ("total_stages".into(), snap.total_stages.to_string()),
        ]);
        if let Some(key) = self.store.issue_key_for_run(run_id) {
            fields.insert("issue_key".into(), key);
        }
        let evidence = load_evidence(&self.store.workspace, run_id);
        fields.insert("base_sha".into(), evidence.base_sha.clone());
        fields.insert(
            "checks".into(),
            serde_json::to_string(&evidence.checks).unwrap_or_default(),
        );
        for (idx, stage) in snap.stages.iter().enumerate() {
            if let Some(name) = stage.get("name") {
                fields.insert(format!("stage_{idx}_name"), name.clone());
            }
            if let Some(status) = stage.get("status") {
                fields.insert(format!("stage_{idx}_status"), status.clone());
            }
        }
        Ok(fields)
    }

    fn pipeline_next(&self, run_id: &str) -> Result<String, crate::CliError> {
        self.store.pipeline_next(run_id).map_err(ws_err)
    }

    fn stage_work_package(
        &self,
        run_id: &str,
    ) -> Result<BTreeMap<String, String>, crate::CliError> {
        self.store.stage_work_package(run_id).map_err(ws_err)
    }

    fn complete_stage(
        &mut self,
        stage: &str,
        run_id: &str,
        confirm: bool,
    ) -> Result<crate::StageAdvanceResult, crate::CliError> {
        let result = self
            .store
            .complete_stage(stage, run_id, confirm)
            .map_err(ws_err)?;
        Ok(crate::StageAdvanceResult {
            previous_completed: true,
            downstream_ready: result.downstream_ready,
            status_reflects_state: true,
            current_stage: result.current_stage,
        })
    }

    fn doctor(
        &self,
        _format: crate::OutputFormat,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        let prov = binary_provenance_for(&self.store.workspace, self.store.workspace_source)
            .map_err(ws_err)?;
        let trusted = prov.is_trusted();
        let next_step = if trusted {
            "popsicle issue list".to_string()
        } else {
            "cargo build -p cli-ux && ./target/debug/popsicle doctor".to_string()
        };
        // Project-facing diagnostics: shown in every workspace.
        let mut fields = BTreeMap::from([
            ("executable_path".into(), prov.executable_path),
            ("cli_version".into(), env!("CARGO_PKG_VERSION").into()),
            ("workspace_root".into(), prov.workspace_root),
            ("workspace_source".into(), prov.workspace_source),
            ("global_config_path".into(), prov.global_config_path),
            (
                "registered_projects".into(),
                prov.registered_projects.to_string(),
            ),
            ("dev_workspace".into(), prov.dev_workspace.to_string()),
            (
                "used_system_binary".into(),
                prov.used_system_binary.to_string(),
            ),
            ("used_local_bin".into(), prov.used_local_bin.to_string()),
            (
                "storage_backend".into(),
                self.store.backend().describe(&self.store.workspace),
            ),
            (
                "pipelines_ignored_local_copies".into(),
                serde_json::to_string(&crate::intent_coder_resolve::ignored_local_pipelines(
                    &self.store.workspace.root,
                ))
                .unwrap_or_default(),
            ),
            (
                "checks_unbound".into(),
                serde_json::to_string(&unbound_checks(&self.store.workspace)).unwrap_or_default(),
            ),
            (
                "intent_coder_module".into(),
                intent_coder_module_version(&self.store.workspace)
                    .unwrap_or_else(|| "not installed".into()),
            ),
            (
                "intent_coder_bundle".into(),
                if self
                    .store
                    .workspace
                    .intent_coder_source()
                    .join("module.yaml")
                    .is_file()
                {
                    "workspace_root_override".into()
                } else {
                    "embedded".into()
                },
            ),
        ]);
        // Tool-internal build provenance: only meaningful inside the popsicle
        // dev repo (where the workspace builds its own `target/debug/popsicle`).
        // Hiding it in real migration projects prevents `cli-ux` / `PROJ-11`
        // from being mistaken for the user's own product/issue (feedback #7).
        if prov.dev_workspace {
            fields.insert("package".into(), prov.package);
            fields.insert("build_source".into(), prov.build_source);
            fields.insert(
                "expected_workspace_binary".into(),
                prov.expected_workspace_binary,
            );
            fields.insert(
                "current_workspace_binary_match".into(),
                prov.current_workspace_binary_match.to_string(),
            );
            fields.insert(
                "used_parent_binary".into(),
                prov.used_parent_binary.to_string(),
            );
            fields.insert("phase_2_issue".into(), "PROJ-11".into());
        }
        if let Ok(cfg) = load_project_config(&self.store.workspace.root) {
            fields.insert(
                "project_config_path".into(),
                project_config_path(&self.store.workspace.root)
                    .display()
                    .to_string(),
            );
            fields.insert(
                "agent_language".into(),
                cfg.agent.language.as_str().to_string(),
            );
            fields.insert("products_dir".into(), cfg.paths.products_dir.clone());
            fields.insert(
                "approval_mode".into(),
                cfg.workflow.approval_mode.as_str().to_string(),
            );
            if !cfg.paths.default_product.is_empty() {
                fields.insert("default_product".into(), cfg.paths.default_product.clone());
            }
        }
        let legacy = legacy_workspace_artifacts(&self.store.workspace);
        if !legacy.is_empty() {
            fields.insert("legacy_artifacts".into(), legacy.join(","));
            if legacy.contains(&"legacy_self_host_subdir") {
                fields.insert(
                    "legacy_relocate_next".into(),
                    "popsicle admin relocate-workspace".to_string(),
                );
            }
            if legacy.contains(&"legacy_popsicle_db") {
                fields.insert(
                    "legacy_purge_next".into(),
                    "popsicle admin purge-legacy-workspace".to_string(),
                );
            }
        }
        let status = if !trusted {
            "warn"
        } else if legacy.is_empty() {
            "ok"
        } else {
            "warn"
        };
        Ok(crate::CommandResponse {
            status,
            next_step: Some(next_step),
            fields,
        })
    }

    fn tool_run(
        &self,
        tool: &str,
        args: &BTreeMap<String, String>,
    ) -> Result<crate::ToolRunResult, crate::CliError> {
        if tool == "telemetry" {
            let format = args.get("format").map(String::as_str).unwrap_or("json");
            let json = format == "json";
            let (code, fields) =
                crate::telemetry_bridge::run_telemetry_tool(&self.store.workspace.root, args, json);
            return Ok(crate::ToolRunResult {
                exit_code: code,
                fields,
            });
        }
        if tool == "intent-validate" {
            let path = args.get("path").map(String::as_str).unwrap_or("");
            let format = args.get("format").map(String::as_str).unwrap_or("json");
            let merge = matches!(
                args.get("merge").map(String::as_str),
                Some("true" | "1" | "yes")
            );
            // feedback #20: accept `include_asis=true|1|yes` or the raw flag string
            // (`--include-asis`); pulls @asis intents into Z3 instead of skipping them.
            let include_asis = matches!(
                args.get("include_asis").map(String::as_str),
                Some("true" | "1" | "yes" | "--include-asis")
            );
            let code =
                run_intent_validate_opts(&self.store.workspace, path, format, merge, include_asis)
                    .map_err(|e| match e {
                WorkspaceError::NotFound(name) => crate::CliError::actionable(
                    "not-found",
                    tool,
                    "run `popsicle admin sync-intent-coder` or add intent-coder/tools/<name>/tool.yaml",
                    format!("unknown tool: {name}"),
                ),
                WorkspaceError::InvalidState(msg) => crate::CliError::actionable(
                    "invalid-args",
                    tool,
                    format!("popsicle tool run {tool} --help"),
                    &msg,
                ),
                other => ws_err(other),
            })?;
            return Ok(crate::ToolRunResult {
                exit_code: code,
                fields: BTreeMap::new(),
            });
        }
        let code = run_tool(&self.store.workspace, tool, args).map_err(|e| match e {
            WorkspaceError::NotFound(name) => crate::CliError::actionable(
                "not-found",
                tool,
                "run `popsicle admin sync-intent-coder` or add intent-coder/tools/<name>/tool.yaml",
                format!("unknown tool: {name}"),
            ),
            WorkspaceError::InvalidState(msg) => crate::CliError::actionable(
                "invalid-args",
                tool,
                format!("popsicle tool run {tool} --help"),
                &msg,
            ),
            other => ws_err(other),
        })?;
        Ok(crate::ToolRunResult {
            exit_code: code,
            fields: BTreeMap::new(),
        })
    }

    fn admin_migrate(&mut self, workspace: &str) -> Result<crate::AdminResult, crate::CliError> {
        let migrated = self.store.migrate_to_sqlite().map_err(ws_err)?;
        let details = BTreeMap::from([
            ("migrated".into(), migrated.to_string()),
            (
                "storage_backend".into(),
                self.store.backend().describe(&self.store.workspace),
            ),
        ]);
        Ok(crate::AdminResult {
            under_admin_tree: true,
            explicit_workspace: !workspace.is_empty(),
            workspace: if workspace.is_empty() {
                self.store.workspace.root.display().to_string()
            } else {
                workspace.to_string()
            },
            details,
        })
    }

    fn admin_reinit(&mut self, workspace: &str) -> Result<crate::AdminResult, crate::CliError> {
        self.admin_migrate(workspace)
    }

    fn admin_sync_intent_coder(&mut self) -> Result<crate::AdminResult, crate::CliError> {
        let result = install_intent_coder_module(&self.store.workspace, true).map_err(ws_err)?;
        let mut details = BTreeMap::from([
            ("installed".into(), result.installed.to_string()),
            ("dest".into(), result.dest),
        ]);
        if let Some(v) = result.version {
            details.insert("version".into(), v);
        }
        if let Some(src) = result.source {
            details.insert("source".into(), src.as_str().into());
        }
        if let Some(reason) = result.skipped_reason {
            details.insert("skipped_reason".into(), reason);
        }
        Ok(crate::AdminResult {
            under_admin_tree: true,
            explicit_workspace: false,
            workspace: self.store.workspace.root.display().to_string(),
            details,
        })
    }

    fn admin_sync_project_config(&mut self) -> Result<crate::AdminResult, crate::CliError> {
        let root = &self.store.workspace.root;
        let config = load_project_config(root).map_err(ws_err)?;
        sync_agents_md(root, &config).map_err(ws_err)?;
        let gitignore_synced =
            crate::project_config::sync_gitignore(root, &config).map_err(ws_err)?;
        let details = BTreeMap::from([
            ("synced".into(), "true".into()),
            ("gitignore_synced".into(), gitignore_synced.to_string()),
            (
                "git_track_workspace".into(),
                config.git.track_workspace.to_string(),
            ),
            (
                "project_config_path".into(),
                project_config_path(root).display().to_string(),
            ),
            (
                "agent_language".into(),
                config.agent.language.as_str().to_string(),
            ),
            ("products_dir".into(), config.paths.products_dir),
        ]);
        Ok(crate::AdminResult {
            under_admin_tree: true,
            explicit_workspace: false,
            workspace: root.display().to_string(),
            details,
        })
    }

    fn admin_backfill_pipeline_names(
        &mut self,
        workspace: &str,
        dry_run: bool,
    ) -> Result<crate::AdminResult, crate::CliError> {
        let _ = workspace;
        let store = &mut self.store;
        let mut issues_updated = 0usize;
        let mut runs_updated = 0usize;
        for row in store.state.issues.values_mut() {
            if let Some(name) = row.pipeline.as_deref() {
                if let Some(canonical) = crate::pipeline_taxonomy::canonicalize_if_deprecated(name)
                {
                    issues_updated += 1;
                    if !dry_run {
                        row.pipeline = Some(canonical.to_string());
                    }
                }
            }
        }
        for run in store.state.runs.values_mut() {
            if let Some(canonical) =
                crate::pipeline_taxonomy::canonicalize_if_deprecated(&run.pipeline_name)
            {
                runs_updated += 1;
                if !dry_run {
                    run.pipeline_name = canonical.to_string();
                }
            }
        }
        let mut removed_files = Vec::new();
        let pipelines_dir = store.workspace.pipelines_dir();
        for stem in crate::pipeline_taxonomy::deprecated_pipeline_install_stems() {
            let path = pipelines_dir.join(format!("{stem}.pipeline.yaml"));
            if path.is_file() {
                removed_files.push(stem.to_string());
                if !dry_run {
                    fs::remove_file(&path).map_err(|e| ws_err(io_err(e)))?;
                }
            }
        }
        if !dry_run && (issues_updated > 0 || runs_updated > 0) {
            store.save().map_err(ws_err)?;
        }
        let root = store.workspace.root.display().to_string();
        let details = BTreeMap::from([
            ("dry_run".into(), dry_run.to_string()),
            ("issues_updated".into(), issues_updated.to_string()),
            ("runs_updated".into(), runs_updated.to_string()),
            (
                "deprecated_files_removed".into(),
                if removed_files.is_empty() {
                    String::new()
                } else {
                    removed_files.join(",")
                },
            ),
        ]);
        Ok(crate::AdminResult {
            under_admin_tree: true,
            explicit_workspace: !workspace.is_empty(),
            workspace: if workspace.is_empty() {
                root
            } else {
                workspace.to_string()
            },
            details,
        })
    }

    fn admin_purge_legacy_workspace(
        &mut self,
        workspace: &str,
        dry_run: bool,
    ) -> Result<crate::AdminResult, crate::CliError> {
        let _ = workspace;
        let store = &mut self.store;
        let removed = purge_legacy_workspace_files(&store.workspace, dry_run).map_err(ws_err)?;
        let root = store.workspace.root.display().to_string();
        let details = BTreeMap::from([
            ("dry_run".into(), dry_run.to_string()),
            (
                "legacy_files_removed".into(),
                if removed.is_empty() {
                    String::new()
                } else {
                    removed.join(",")
                },
            ),
        ]);
        Ok(crate::AdminResult {
            under_admin_tree: true,
            explicit_workspace: !workspace.is_empty(),
            workspace: if workspace.is_empty() {
                root
            } else {
                workspace.to_string()
            },
            details,
        })
    }

    fn admin_relocate_workspace(
        &mut self,
        workspace: &str,
        dry_run: bool,
    ) -> Result<crate::AdminResult, crate::CliError> {
        let _ = workspace;
        let store = &mut self.store;
        let relocated = relocate_legacy_self_host(&store.workspace, dry_run).map_err(ws_err)?;
        let cleaned =
            cleanup_stale_legacy_self_host_subdir(&store.workspace, dry_run).map_err(ws_err)?;
        let root = store.workspace.root.display().to_string();
        let details = BTreeMap::from([
            ("dry_run".into(), dry_run.to_string()),
            ("relocated".into(), relocated.to_string()),
            ("cleaned_stale_subdir".into(), cleaned.to_string()),
            (
                "storage_backend".into(),
                store.backend().describe(&store.workspace),
            ),
        ]);
        Ok(crate::AdminResult {
            under_admin_tree: true,
            explicit_workspace: !workspace.is_empty(),
            workspace: if workspace.is_empty() {
                root
            } else {
                workspace.to_string()
            },
            details,
        })
    }
}
