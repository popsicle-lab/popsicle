//! Local workspace store: the SQLite state db in the workspace state directory
//! `$POPSICLE_HOME/workspaces/<workspace_id>/` (ADR-034), one transaction per
//! operation (ADR-033); stage progress, sessions and claims live in the db.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;

use artifact_system::Document;
use skill_runtime::domain::{PipelineRunStatus, StageStatus};
use skill_runtime::loader::PipelineDef;
use skill_runtime::pipeline_session::PipelineSession;
use skill_runtime::{Issue, IssueType};
use storage::Counter;
use storage::{
    ClaimRow, DocCheckRow, DocCreateRow, DocumentRow, IssueRow, IssueTaskLink, PipelineStatusRow,
    ProductPinRow, RunNoteRow, RunRow, RunStartRow, RunStateRow, SessionRow, SqliteStateDb,
    StageCompleteRow, StageRow, StateRead, StateWrite, WorkspaceError, WorkspaceStore,
};

use crate::global_config::{
    global_config_path, resolve_init_root, resolve_workspace_root, ResolvedWorkspace,
    WorkspaceSource,
};
use crate::intent_coder_resolve::{list_pipeline_template_names, resolve_pipeline, PipelineSource};
use crate::packs::{self, Pack};
use crate::pipeline_taxonomy::{is_migration_bootstrap, is_migration_slice_delivery};
use crate::project_config::{
    ensure_project_config, load_project_config, project_config_path, stage_needs_explicit_confirm,
    sync_agents_md,
};

const POPSICLE_DIR: &str = ".popsicle";
const DB_FILE: &str = "state.db";
pub(crate) const RUNS_DIR: &str = "runs";
const PIPELINES_DIR: &str = ".popsicle/pipelines";
const ROOTS_FILE: &str = "roots.json";

/// Names of all pipelines bundled into the binary (from embedded intent-coder).
pub fn bundled_pipeline_names() -> Vec<String> {
    crate::intent_coder_resolve::bundled_pipeline_names()
}

/// Pipeline template names available in a workspace.
pub fn list_installed_pipeline_names(workspace: &Workspace) -> Vec<String> {
    packs::selected(workspace, None)
        .map(|pack| list_pipeline_template_names(&workspace.root, &pack))
        .unwrap_or_default()
}

/// A checkout of a popsicle project and its state directory (ADR-034).
///
/// `root` is the checkout (repository working tree, holds `.popsicle/project.yaml`);
/// `state` is `$POPSICLE_HOME/workspaces/<workspace_id>/`, shared by every
/// checkout and worktree with the same `workspace_id`.
#[derive(Debug, Clone)]
pub struct Workspace {
    pub root: PathBuf,
    pub state: PathBuf,
}

impl Workspace {
    /// The checkout at `root`; fails when it has no `workspace_id`.
    pub fn at(root: PathBuf) -> Result<Self, WorkspaceError> {
        let state = storage::workspace_dir::state_dir(&root)?;
        Ok(Self { root, state })
    }

    pub fn workspace_id(&self) -> String {
        self.state
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Repository-side config directory (`.popsicle/`).
    pub fn popsicle_dir(&self) -> PathBuf {
        self.root.join(POPSICLE_DIR)
    }

    pub fn db_path(&self) -> PathBuf {
        self.state.join(DB_FILE)
    }

    /// Gate evidence records (`<run_id>.evidence.json`).
    pub fn runs_dir(&self) -> PathBuf {
        self.state.join(RUNS_DIR)
    }

    pub fn artifacts_dir(&self, run_id: &str) -> PathBuf {
        self.state.join(artifacts_rel(run_id))
    }

    /// Absolute path of a document's artifact (`DocumentRow::file_path` is
    /// relative to the state directory).
    pub fn doc_path(&self, file_path: &str) -> PathBuf {
        self.state.join(file_path)
    }

    pub fn roots_path(&self) -> PathBuf {
        self.state.join(ROOTS_FILE)
    }

    pub fn expected_binary(&self) -> PathBuf {
        self.root.join("target/debug/popsicle")
    }

    pub fn pipelines_dir(&self) -> PathBuf {
        self.root.join(PIPELINES_DIR)
    }

    pub fn ensure_layout(&self) -> Result<(), WorkspaceError> {
        fs::create_dir_all(self.runs_dir()).map_err(io_err)?;
        Ok(())
    }
}

/// One checkout that has used a state directory (`roots.json`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RootEntry {
    pub path: String,
    /// Registered project name, else the checkout directory name.
    pub name: String,
    /// `checkout` | `worktree`
    pub kind: String,
}

pub fn load_roots(workspace: &Workspace) -> Vec<RootEntry> {
    fs::read_to_string(workspace.roots_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Record `entry` in `roots.json` unless its path is already there.
pub fn register_root(workspace: &Workspace, entry: RootEntry) -> Result<(), WorkspaceError> {
    let mut roots = load_roots(workspace);
    if roots.iter().any(|r| r.path == entry.path) {
        return Ok(());
    }
    roots.push(entry);
    save_roots(workspace, &roots)
}

/// Drop worktree entries whose directory no longer exists (`git worktree
/// remove` happened); returns the forgotten paths.
pub fn forget_missing_worktrees(workspace: &Workspace) -> Result<Vec<String>, WorkspaceError> {
    let (gone, kept): (Vec<RootEntry>, Vec<RootEntry>) = load_roots(workspace)
        .into_iter()
        .partition(|r| r.kind == "worktree" && !Path::new(&r.path).is_dir());
    if !gone.is_empty() {
        save_roots(workspace, &kept)?;
    }
    Ok(gone.into_iter().map(|r| r.path).collect())
}

fn save_roots(workspace: &Workspace, roots: &[RootEntry]) -> Result<(), WorkspaceError> {
    fs::create_dir_all(&workspace.state).map_err(io_err)?;
    let tmp = workspace
        .state
        .join(format!("{ROOTS_FILE}.{}.tmp", std::process::id()));
    let json = serde_json::to_string_pretty(&roots).map_err(io_err)?;
    fs::write(&tmp, json).map_err(io_err)?;
    fs::rename(&tmp, workspace.roots_path()).map_err(io_err)
}

fn checkout_root_entry(root: &Path) -> RootEntry {
    let path = root.display().to_string();
    let name = crate::global_config::load_global_config()
        .ok()
        .and_then(|cfg| cfg.projects.into_iter().find(|p| p.path == path))
        .map(|p| p.name)
        .unwrap_or_else(|| crate::global_config::derive_project_name(root));
    // A linked git worktree has a `.git` *file* (`gitdir: …`); no git call needed.
    let kind = if root.join(".git").is_file() {
        "worktree"
    } else {
        "checkout"
    };
    RootEntry {
        path,
        name,
        kind: kind.into(),
    }
}

/// A `workspace_id` copied into another project makes both share one state
/// directory; it shows up as checkouts with different project names.
fn shared_id_warnings(workspace: &Workspace) -> Vec<String> {
    let mut names: Vec<String> = load_roots(workspace)
        .into_iter()
        .filter(|r| r.kind == "checkout" && Path::new(&r.path).is_dir())
        .map(|r| r.name)
        .collect();
    names.sort();
    names.dedup();
    if names.len() < 2 {
        return Vec::new();
    }
    vec![format!(
        "workspace-id-shared:checkouts named {} use workspace_id {}; if one is a copied project rather than another clone, run `popsicle init --new-id` in it",
        names.join(", "),
        workspace.workspace_id()
    )]
}

/// `artifacts/<run_id>/`, relative to the state directory.
pub fn artifacts_rel(run_id: &str) -> String {
    format!("artifacts/{run_id}/")
}

/// Where indexed state lives: the local SQLite db, or a team host (ADR-042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateBackend {
    Sqlite,
    Team,
}

fn rel_display(workspace: &Workspace, path: &std::path::Path) -> String {
    path.strip_prefix(&workspace.root)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

/// Local workspace store (ADR-033): every operation reads or writes the
/// SQLite state db directly, one transaction per operation. Implements
/// [`WorkspaceStore`].
pub struct LocalWorkspace {
    pub workspace: Workspace,
    pub workspace_source: WorkspaceSource,
    backend: StateBackend,
    /// `None` until the workspace has a state db (opened lazily on first write).
    db: Option<SqliteStateDb>,
    /// Team mode (ADR-042): every state op goes to this host instead of `db`.
    remote: Option<storage::remote::RemoteStore>,
}

impl LocalWorkspace {
    /// Guards the skill declares that `content` does not satisfy. Guards
    /// needing run state (`upstream_approved`) are covered by the stage order
    /// itself and skipped here.
    fn guard_failures(&self, pack: &Pack, skill: &str, content: &str) -> Vec<String> {
        // A document of a skill the pack does not have declares no guards; a
        // stage cannot be completed with one (`Pack::require_skills_of`).
        let Ok(loaded) = pack.skill(skill) else {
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
    fn template_body(&self, pack: &Pack, skill: &str) -> Result<String, WorkspaceError> {
        let Ok(loaded) = pack.skill(skill) else {
            return Ok(String::new());
        };
        let Some(template) = loaded.artifacts.into_iter().find_map(|a| a.template) else {
            return Ok(String::new());
        };
        let text = packs::document(pack, skill, &template)?;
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
        Ok(out)
    }

    /// The current stage's work package for `pipeline next`.
    pub fn stage_work_package(
        &self,
        run_id: &str,
    ) -> Result<BTreeMap<String, String>, WorkspaceError> {
        let session = self.session(run_id)?;
        let snap = session.snapshot();
        let idx = snap.current_stage_index as usize;
        let mut out = BTreeMap::new();
        let Some(def) = session.pipeline.stages.get(idx) else {
            return Ok(out);
        };
        let root = &self.workspace.root;
        if self.waiting_topic(run_id)?.is_none() {
            self.hold_directories(run_id)?;
        }
        let run_docs = self.run_documents(run_id)?;
        if let Promotion::RebaseRequired { pinned } = self.promotion_state(&session, idx, run_id)? {
            out.insert("rebase_required".into(), "true".into());
            out.insert("pinned_sha".into(), pinned);
        }
        let notes = self.stage_notes(run_id, Some(&def.name), 5)?;
        if !notes.is_empty() {
            out.insert("notes".into(), notes_json(&notes));
        }
        // The first stage of a run starts with the project's progress (ADR-037).
        if idx == 0 && snap.stages[0].status == StageStatus::StageInProgress {
            if let Some(run) = self.run_row(run_id)? {
                let product = self.get_issue(&run.issue_key)?.product_id;
                // A brief, not a precondition: never fail `pipeline next` over it.
                if let Ok(report) = self.context_report(Some(&product)) {
                    out.insert("context".into(), crate::progress::render_markdown(&report));
                }
            }
        }
        if let Some((claim, label)) = self.stage_claim(run_id, &def.name)? {
            out.insert("claimed_by".into(), claim.session_id);
            out.insert("claimed_by_label".into(), label);
            out.insert("lease_expires_at".into(), claim.expires_at);
        }
        if let Some(run) = self.run_row(run_id)? {
            if let Some(path) = run.worktree_path {
                out.insert("worktree_path".into(), path);
            }
            if let Some(branch) = run.branch {
                out.insert("branch".into(), branch);
            }
        }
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
        let pack = packs::of_run(&self.workspace, run_id)?;
        out.insert("pack".into(), packs::describe(&pack.lock).to_string());
        let run = self
            .run_row(run_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("run {run_id}")))?;
        let issue = self.get_issue(&run.issue_key)?;
        let product = issue.product_id.clone();
        out.insert("goal".into(), self.goal_json(&issue)?.to_string());
        let (forbid, why) = session
            .pipeline
            .boundary
            .map_or((Vec::new(), ""), |b| self.forbidden_paths(b));
        out.insert(
            "bounds".into(),
            serde_json::json!({
                // Empty: the issue names no paths, so anything not forbidden.
                "may_change": issue.scope,
                "may_not_change": forbid,
                "reason": why,
            })
            .to_string(),
        );
        out.insert(
            "requires_approval".into(),
            def.requires_approval.to_string(),
        );
        let mut skills = Vec::new();
        for skill in def.instruction_skills() {
            let loaded = pack.skill(skill)?;
            let dir = &loaded.source_dir;
            let text = packs::instructions(&pack, skill)?;
            let (instructions, complete) = packs::first_part(&text);
            let titles: Vec<String> = packs::sections(&text).into_iter().map(|(t, _)| t).collect();
            let docs: Vec<String> = run_docs
                .iter()
                .filter(|d| d.doc_type == skill)
                .map(|d| d.id.clone())
                .collect();
            skills.push(serde_json::json!({
                "name": skill,
                "instructions": instructions,
                // Otherwise `pipeline read --section <title>` gives the rest.
                "instructions_complete": complete,
                "sections": titles,
                "readable": packs::documents(&pack, skill)?,
                "templates": loaded.artifacts.iter()
                    .filter(|a| a.template.is_some() || !a.lands_at.is_empty())
                    .map(|a| serde_json::json!({
                        "artifact": a.artifact_type,
                        "doc": a.template,
                        "path": a.template.as_ref().map(|t| rel(&dir.join(t))),
                        "lands_at": landing_patterns(&a.lands_at, &product),
                    }))
                    .collect::<Vec<_>>(),
                "guards": loaded.guards,
                "documents": docs,
                "document_required": def.skill_names().contains(&skill),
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
        let upstream: Vec<serde_json::Value> = run_docs
            .iter()
            .filter(|d| earlier.contains(&d.doc_type.as_str()))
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
                    Some(b) => serde_json::json!({"check": name, "run": b.run, "evidence": b.evidence, "reuse": b.reuse, "scope": b.scope, "environment": b.environment, "background": b.background, "external": b.external, "coverage": b.coverage, "resources": b.resources}),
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
        out.insert(
            "deliver".into(),
            serde_json::to_string(&delivery_steps(def, run_id)).unwrap_or_default(),
        );
        for skill in def.instruction_skills() {
            crate::telemetry_bridge::orchestration_span(
                root,
                run_id,
                Some(&run),
                "popsicle.step.deliver",
                &[
                    ("popsicle.stage", &def.name),
                    ("popsicle.skill", skill),
                    ("popsicle.pack.name", &pack.lock.name),
                    ("popsicle.pack.version", &pack.lock.version),
                    (
                        "popsicle.pack.digest",
                        pack.lock.digest.as_deref().unwrap_or("live"),
                    ),
                ],
            );
        }
        Ok(out)
    }

    /// Intents the run's issue is about: the `related_intents` of its tasks.
    pub(crate) fn target_intents(
        &self,
        run_id: &str,
    ) -> Result<Vec<crate::intent_cli::IntentRef>, WorkspaceError> {
        let Some(key) = self.issue_key_for_run(run_id) else {
            return Ok(Vec::new());
        };
        let product = self.get_issue(&key)?.product_id;
        let mut out = Vec::new();
        for id in self
            .list_issue_tasks(&key)?
            .into_iter()
            .filter_map(|l| l.task_id)
        {
            let task =
                crate::workspace_readers::read_task(&self.workspace.root, &id, Some(&product))?;
            let related: Vec<String> = task
                .frontmatter
                .get("related_intents")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            for r in related
                .iter()
                .filter_map(|r| crate::intent_cli::IntentRef::parse(r))
            {
                if !out.contains(&r) {
                    out.push(r);
                }
            }
        }
        Ok(out)
    }

    /// What the run is for: the issue and the tasks it is linked to.
    fn goal_json(&self, issue: &IssueRow) -> Result<serde_json::Value, WorkspaceError> {
        let tasks: Vec<serde_json::Value> = self
            .list_issue_tasks(&issue.key)?
            .iter()
            .map(|l| match &l.task_id {
                Some(id) => {
                    let task = crate::workspace_readers::read_task(
                        &self.workspace.root,
                        id,
                        Some(&issue.product_id),
                    );
                    serde_json::json!({
                        "task_id": id,
                        "title": task.as_ref().ok().map(|t| t.title.clone()),
                    })
                }
                None => serde_json::json!({"proposed": l.proposed_title}),
            })
            .collect();
        Ok(serde_json::json!({
            "issue": issue.key,
            "title": issue.title,
            "description": issue.description,
            "product": issue.product_id,
            "tasks": tasks,
        }))
    }

    /// `pipeline read`: a part of the current stage's instructions, or one of
    /// the skill's documents, from the pack the run is locked to.
    pub fn read_step(
        &self,
        run_id: &str,
        skill: Option<&str>,
        doc: Option<&str>,
        section: Option<&str>,
    ) -> Result<String, WorkspaceError> {
        let session = self.session(run_id)?;
        let idx = session.snapshot().current_stage_index as usize;
        let stage = session.pipeline.stages.get(idx);
        let of_stage = stage.map(|s| s.instruction_skills()).unwrap_or_default();
        let known = session
            .pipeline
            .stages
            .iter()
            .flat_map(|s| s.instruction_skills());
        let skill = match skill {
            Some(asked) => known.into_iter().find(|s| *s == asked).ok_or_else(|| {
                WorkspaceError::NotFound(format!("skill {asked} in this run's pipeline"))
            })?,
            None => match of_stage.as_slice() {
                [only] => only,
                [] => {
                    return Err(WorkspaceError::NotFound(
                        "instructions: the current stage has no skill".into(),
                    ))
                }
                several => {
                    return Err(WorkspaceError::InvalidState(format!(
                        "pack:the stage has several skills; add --skill {}",
                        several.join("|")
                    )))
                }
            },
        };
        let pack = packs::of_run(&self.workspace, run_id)?;
        let text = match doc {
            Some(doc) => packs::document(&pack, skill, doc)?,
            None => packs::instructions(&pack, skill)?,
        };
        match section {
            Some(title) => packs::section(&text, title),
            None => Ok(text),
        }
    }

    /// Commits other runs promoted (product pins not set by `run_id`): they and
    /// their ancestors are not this run's changes.
    fn integrated_by_other_runs(&self, run_id: &str) -> Result<Vec<String>, WorkspaceError> {
        // Product by product with the existing read: a new store op would change the state-db
        // contract (`storage::schema_version`) and cut off team servers of the same release line.
        let mut pins = Vec::new();
        for product in crate::workspace_readers::list_products(&self.workspace.root)? {
            if let Some(p) = self.read(|db| db.get_product_pin(&product))? {
                if p.updated_by_run.as_deref() != Some(run_id) {
                    pins.push(p.pinned_sha);
                }
            }
        }
        Ok(pins)
    }

    /// Paths a run with this boundary may not change, and why.
    fn forbidden_paths(&self, boundary: skill_runtime::Boundary) -> (Vec<String>, &'static str) {
        let config = load_project_config(&self.workspace.root).unwrap_or_default();
        let (defaults, extra, what) = match boundary {
            skill_runtime::Boundary::Delivery => (
                crate::gate::DELIVERY_FORBID,
                config.boundaries.delivery_forbid,
                "a delivery run may not change requirements; stop and open a spec issue (feature-spec) to change them",
            ),
            skill_runtime::Boundary::Spec => (
                crate::gate::SPEC_FORBID,
                config.boundaries.spec_forbid,
                "a spec run may not change acceptance bindings; that is the delivery run's job",
            ),
        };
        let forbid = defaults.iter().map(|s| s.to_string()).chain(extra);
        (forbid.collect(), what)
    }

    /// Anti-collusion: a delivery run may not change requirements, a spec run
    /// may not change acceptance bindings (compared with the run's base commit).
    fn require_boundary(
        &self,
        session: &PipelineSession,
        run_id: &str,
        stage: &str,
    ) -> Result<(), WorkspaceError> {
        let Some(boundary) = session.pipeline.boundary else {
            return Ok(());
        };
        let base = self
            .run_row(run_id)?
            .map(|r| r.base_sha)
            .unwrap_or_default();
        if base.is_empty() {
            return Ok(()); // not a git workspace: nothing to compare against
        }
        let (forbid, what) = self.forbidden_paths(boundary);
        let integrated = self.integrated_by_other_runs(run_id)?;
        let Some(changed) =
            crate::gate::changed_by_run(&self.workspace.root, &base, run_id, &integrated)
        else {
            return Ok(());
        };
        let bad = crate::gate::boundary_violations(&changed, &forbid);
        if bad.is_empty() {
            return Ok(());
        }
        Err(WorkspaceError::InvalidState(format!(
            "boundary:{stage}:{what}; changed by this run since {}: {}",
            &base[..base.len().min(12)],
            bad.join(", ")
        )))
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
        let run_docs = self.run_documents(run_id)?;
        for skill in def.skill_names() {
            let docs: Vec<String> = run_docs
                .iter()
                .filter(|d| d.doc_type == skill)
                .map(|d| d.id.clone())
                .collect();
            // After joint acceptance one document serves the whole topic.
            let docs = if docs.is_empty() && self.is_past_joint_checks(run_id)? {
                self.topic_documents(run_id, skill)?
            } else {
                docs
            };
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

    /// Documents of `skill` that other members of the run's topic wrote after
    /// joint acceptance.
    fn topic_documents(&self, run_id: &str, skill: &str) -> Result<Vec<String>, WorkspaceError> {
        let Some(issue) = self.issue_key_for_run(run_id) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for m in crate::topics::of_issue(self, &issue)?
            .map(|t| t.members)
            .unwrap_or_default()
        {
            for run in self.run_ids_for_issue(&m.issue) {
                if run != run_id && self.is_past_joint_checks(&run)? {
                    let docs = self.run_documents(&run)?;
                    out.extend(
                        docs.into_iter()
                            .filter(|d| d.doc_type == skill)
                            .map(|d| d.id),
                    );
                }
            }
        }
        Ok(out)
    }

    /// PDR-014: every artifact a stage's skills declare `lands_at` for needs
    /// a matching file in the repository written by this run (the same
    /// notion of "written" as the boundary check). Without a git base there
    /// is no telling who wrote a file, so a matching file is enough.
    fn require_landed_artifacts(
        &self,
        session: &PipelineSession,
        idx: usize,
        run_id: &str,
        stage: &str,
        product: &str,
    ) -> Result<(), WorkspaceError> {
        let Some(def) = session.pipeline.stages.get(idx) else {
            return Ok(());
        };
        let root = &self.workspace.root;
        let pack = packs::of_run(&self.workspace, run_id)?;
        let base = self
            .run_row(run_id)?
            .map(|r| r.base_sha)
            .unwrap_or_default();
        let written = if base.is_empty() {
            None
        } else {
            let integrated = self.integrated_by_other_runs(run_id)?;
            crate::gate::changed_by_run(root, &base, run_id, &integrated)
        };
        for skill in def.skill_names() {
            let loaded = pack.skill(skill)?;
            for artifact in loaded.artifacts.iter().filter(|a| !a.lands_at.is_empty()) {
                let patterns = landing_patterns(&artifact.lands_at, product);
                let landed = match &written {
                    Some(files) => files.iter().any(|f| {
                        patterns.iter().any(|p| crate::gate::glob_match(p, f))
                            && root.join(f).is_file()
                    }),
                    None => patterns
                        .iter()
                        .any(|p| crate::gate::any_file_matches(root, p)),
                };
                if !landed {
                    let what = if written.is_some() {
                        "no file matching it was added or changed by this run"
                    } else {
                        "no file matches it"
                    };
                    return Err(WorkspaceError::InvalidState(format!(
                        "landing:{stage}:{skill}/{}:{}: {what}; write the {} there, then rerun `popsicle pipeline stage complete {stage} --run {run_id}`",
                        artifact.artifact_type,
                        patterns.join(" | "),
                        artifact.artifact_type,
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
        Self::open_at_workspace_with_source(Workspace::at(resolved.root)?, resolved.source)
    }

    pub fn open_at(root: PathBuf) -> Result<Self, WorkspaceError> {
        Self::open_at_workspace_with_source(Workspace::at(root)?, WorkspaceSource::CwdWalk)
    }

    fn open_at_workspace_with_source(
        workspace: Workspace,
        workspace_source: WorkspaceSource,
    ) -> Result<Self, WorkspaceError> {
        if workspace.state.is_dir() {
            register_root(&workspace, checkout_root_entry(&workspace.root))?;
        }
        if let Some(team) = crate::team::load_config(&workspace.state) {
            let remote = crate::team::open_remote(&workspace, &team)?;
            remote.ensure_schema()?;
            crate::team::pull(&workspace, &remote)?;
            let mut store = Self {
                workspace,
                workspace_source,
                backend: StateBackend::Team,
                db: None,
                remote: Some(remote),
            };
            crate::topics::import_files(&mut store)?;
            return Ok(store);
        }
        let db = if workspace.db_path().is_file() {
            Some(SqliteStateDb::open(&workspace.db_path())?)
        } else {
            None
        };
        let mut store = Self {
            workspace,
            workspace_source,
            backend: StateBackend::Sqlite,
            db,
            remote: None,
        };
        if store.db.is_some() {
            crate::topics::import_files(&mut store)?;
        }
        Ok(store)
    }

    /// Read from the state db; a workspace without one reads as empty.
    pub(crate) fn read<T: Default>(
        &self,
        f: impl FnOnce(&dyn StateRead) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        if let Some(remote) = &self.remote {
            return f(&remote.reader());
        }
        match &self.db {
            Some(db) => f(db),
            None => Ok(T::default()),
        }
    }

    /// Run `f` in one write transaction, creating the state db if needed.
    pub(crate) fn write<T>(
        &mut self,
        f: impl FnOnce(&dyn StateWrite) -> Result<T, WorkspaceError>,
    ) -> Result<T, WorkspaceError> {
        if let Some(remote) = &self.remote {
            return remote.write(f);
        }
        if self.db.is_none() {
            self.workspace.ensure_layout()?;
            register_root(&self.workspace, checkout_root_entry(&self.workspace.root))?;
            self.db = Some(SqliteStateDb::open(&self.workspace.db_path())?);
        }
        self.db
            .as_mut()
            .expect("state db opened above")
            .write(|tx| f(tx))
    }

    fn session(&self, run_id: &str) -> Result<PipelineSession, WorkspaceError> {
        if self.db.is_none() && self.remote.is_none() {
            return Err(WorkspaceError::NotFound(format!("run {run_id}")));
        }
        self.read(|db| load_session(db, &self.workspace, run_id).map(Some))?
            .ok_or_else(|| WorkspaceError::NotFound(format!("run {run_id}")))
    }

    pub fn run_row(&self, run_id: &str) -> Result<Option<RunRow>, WorkspaceError> {
        self.read(|db| db.get_run(run_id))
    }

    /// Documents of `run_id` (artifacts under `artifacts/<run_id>/` in the state directory).
    fn run_documents(&self, run_id: &str) -> Result<Vec<DocumentRow>, WorkspaceError> {
        self.read(|db| db.list_documents(&artifacts_rel(run_id)))
    }

    pub fn backend(&self) -> StateBackend {
        self.backend
    }

    /// `storage_backend` in doctor / settings.
    pub fn backend_description(&self) -> String {
        match &self.remote {
            Some(r) => format!("team ({} · workspace {})", r.base(), r.workspace_id()),
            None => format!(
                "sqlite ({})",
                rel_display(&self.workspace, &self.workspace.db_path())
            ),
        }
    }

    /// The team host, when this workspace is in team mode.
    pub fn remote(&self) -> Option<&storage::remote::RemoteStore> {
        self.remote.as_ref()
    }

    /// Upload state files changed by the last command (team mode; ADR-042 D5).
    pub fn team_push(&self) -> Result<(), WorkspaceError> {
        match &self.remote {
            Some(r) => crate::team::push(&self.workspace, r),
            None => Ok(()),
        }
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn load_run_session(&self, run_id: &str) -> Result<PipelineSession, WorkspaceError> {
        self.session(run_id)
    }

    pub fn pipeline_name_for_run(&self, run_id: &str) -> Result<String, WorkspaceError> {
        self.run_row(run_id)?
            .map(|r| r.pipeline_name)
            .ok_or_else(|| WorkspaceError::NotFound(run_id.into()))
    }

    pub fn issue_key_for_run(&self, run_id: &str) -> Option<String> {
        self.run_row(run_id).ok().flatten().map(|r| r.issue_key)
    }

    pub fn active_run_id(&self, issue_key: &str) -> Result<Option<String>, WorkspaceError> {
        self.read(|db| active_run(db, issue_key))
    }

    pub fn run_ids_for_issue(&self, issue_key: &str) -> Vec<String> {
        self.read(|db| db.runs_for_issue(issue_key))
            .unwrap_or_default()
            .into_iter()
            .map(|r| r.run_id)
            .collect()
    }
}

/// The run of `issue_key` that has not completed yet, if any.
pub(crate) fn active_run(
    db: &(impl StateRead + ?Sized),
    issue_key: &str,
) -> Result<Option<String>, WorkspaceError> {
    for run in db.runs_for_issue(issue_key)? {
        if run_is_open(db, &run.run_id)? {
            return Ok(Some(run.run_id));
        }
    }
    Ok(None)
}

fn run_is_open(db: &(impl StateRead + ?Sized), run_id: &str) -> Result<bool, WorkspaceError> {
    Ok(db
        .get_run_state(run_id)?
        .is_some_and(|s| run_status_from_str(&s.run_status) != PipelineRunStatus::RunCompleted))
}

/// Whether runs of a workspace that need not be the current one are open.
pub(crate) enum RunStates {
    Local(SqliteStateDb),
    Team(storage::remote::RemoteStore),
    Unreadable,
}

impl RunStates {
    pub(crate) fn open(workspace: &Workspace) -> Self {
        match crate::team::load_config(&workspace.state) {
            Some(team) => {
                crate::team::open_remote(workspace, &team).map_or(Self::Unreadable, Self::Team)
            }
            None => SqliteStateDb::open(&workspace.db_path()).map_or(Self::Unreadable, Self::Local),
        }
    }

    /// What cannot be read may be open.
    pub(crate) fn is_open(&self, run_id: &str) -> bool {
        match self {
            Self::Local(db) => run_is_open(db, run_id),
            Self::Team(remote) => run_is_open(&remote.reader(), run_id),
            Self::Unreadable => Ok(true),
        }
        .unwrap_or(true)
    }
}

impl WorkspaceStore for LocalWorkspace {
    fn init(&mut self) -> Result<(), WorkspaceError> {
        self.write(|_| Ok(()))
    }

    fn create_issue(
        &mut self,
        issue_type: &str,
        title: &str,
        product_id: &str,
        pipeline: Option<&str>,
        priority: &str,
        description: &str,
        linked_task_ids: &[&str],
        proposed_tasks: &[(String, Option<String>)],
    ) -> Result<IssueRow, WorkspaceError> {
        self.create_related_issue(
            issue_type,
            title,
            product_id,
            pipeline,
            priority,
            description,
            linked_task_ids,
            proposed_tasks,
            &crate::IssueRelations::default(),
        )
    }

    fn list_issue_tasks(&self, issue_key: &str) -> Result<Vec<IssueTaskLink>, WorkspaceError> {
        let _ = self.get_issue(issue_key)?;
        self.read(|db| db.list_issue_tasks(issue_key))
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
        self.write(|tx| {
            tx.get_issue(issue_key)?
                .ok_or_else(|| WorkspaceError::NotFound(issue_key.into()))?;
            if drop_proposed {
                tx.delete_issue_tasks(issue_key, "proposed")?;
            }
            if replace {
                tx.delete_issue_tasks(issue_key, "linked")?;
            }
            let existing = tx.list_issue_tasks(issue_key)?;
            let mut sort_order = existing
                .iter()
                .map(|l| l.sort_order)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            for tid in &normalized {
                let exists = existing
                    .iter()
                    .any(|l| l.role == "linked" && l.task_id.as_deref() == Some(tid.as_str()));
                if exists {
                    continue;
                }
                tx.insert_issue_task(&IssueTaskLink {
                    issue_key: issue_key.to_string(),
                    role: "linked".into(),
                    task_id: Some(tid.clone()),
                    proposed_title: None,
                    journey_stage: None,
                    source: "issue-link".into(),
                    sort_order,
                })?;
                sort_order += 1;
            }
            tx.list_issue_tasks(issue_key)
        })
    }

    fn list_issues(&self) -> Result<Vec<IssueRow>, WorkspaceError> {
        self.read(|db| db.list_issues())
    }

    fn get_issue(&self, key: &str) -> Result<IssueRow, WorkspaceError> {
        self.read(|db| db.get_issue(key))?
            .ok_or_else(|| WorkspaceError::NotFound(key.into()))
    }

    fn close_issue(
        &mut self,
        key: &str,
        no_run_reason: Option<&str>,
    ) -> Result<IssueRow, WorkspaceError> {
        let reason = no_run_reason.map(str::trim).filter(|r| !r.is_empty());
        self.write(|tx| {
            let mut row = tx
                .get_issue(key)?
                .ok_or_else(|| WorkspaceError::NotFound(key.into()))?;
            if let Some(active) = active_run(tx, key)? {
                return Err(WorkspaceError::InvalidState(format!(
                    "active-run:{active}:complete all stages of the active run before closing"
                )));
            }
            let mut completed = false;
            for run in tx.runs_for_issue(key)? {
                completed |= tx.get_run_state(&run.run_id)?.is_some_and(|s| {
                    run_status_from_str(&s.run_status) == PipelineRunStatus::RunCompleted
                });
            }
            if !completed && reason.is_none() {
                return Err(WorkspaceError::InvalidState(format!(
                    "no-completed-run:{key}:this issue has no completed run; if it is closed without one (duplicate, won't do, done elsewhere), say why: `popsicle issue close {key} --no-run \"<reason>\"`"
                )));
            }
            row.status = "done".into();
            if let Some(r) = reason.filter(|_| !completed) {
                row.description = format!(
                    "{}\n\n关闭说明（无已完成的 run）：{r}",
                    row.description.trim_end()
                );
            }
            tx.put_issue(&row)?;
            Ok(row)
        })
    }

    fn start_issue(
        &mut self,
        key: &str,
        spec_id: &str,
        pipeline: &str,
    ) -> Result<RunStartRow, WorkspaceError> {
        self.start_run(key, spec_id, pipeline, None)
    }

    fn create_doc(
        &mut self,
        skill: &str,
        title: &str,
        run_id: &str,
    ) -> Result<DocCreateRow, WorkspaceError> {
        let run_row = self
            .run_row(run_id)?
            .ok_or_else(|| WorkspaceError::NotFound(format!("run {run_id}")))?;
        // Project preferences are returned in the CLI response (see the
        // `agent_context` field), NOT written into the artifact. The block is
        // multi-line and can contain `---` (from PROJECT_CONTEXT.md); injecting
        // it into the line-oriented YAML frontmatter prematurely closes the
        // frontmatter and makes `doc check` report frontmatter_complete:false.
        let agent_context = crate::project_config::agent_prompt_context(&self.workspace.root);
        self.hold_directories(run_id)?;
        let pack = packs::of_run(&self.workspace, run_id)?;
        let body = format!("# {title}\n{}", self.template_body(&pack, skill)?);
        let workspace = self.workspace.clone();
        let (doc_id, abs_path) = self.write(|tx| {
            let doc_id = format!("doc-{}", tx.next_counter(Counter::Doc)?);
            let mut doc = Document::new(&doc_id, skill, title);
            doc.extra_frontmatter
                .insert("pipeline_run_id".into(), run_id.to_string());
            doc.body = body;
            let rel_path = format!("{}{doc_id}.{skill}.md", artifacts_rel(run_id));
            let abs_path = workspace.doc_path(&rel_path);
            if let Some(parent) = abs_path.parent() {
                fs::create_dir_all(parent).map_err(io_err)?;
            }
            fs::write(&abs_path, doc.to_file_content()).map_err(io_err)?;
            tx.insert_document(&DocumentRow::from_document(&doc, rel_path))?;
            Ok((doc_id, abs_path))
        })?;
        crate::telemetry_bridge::orchestration_span(
            &self.workspace.root,
            run_id,
            Some(&run_row),
            "popsicle.doc.create",
            &[("popsicle.doc_id", &doc_id), ("popsicle.skill", skill)],
        );
        Ok(DocCreateRow {
            doc_id,
            file_path: abs_path.display().to_string(),
            artifact_file_exists: abs_path.is_file(),
            agent_context,
        })
    }

    fn list_docs(&self, run_id: Option<&str>) -> Result<Vec<DocumentRow>, WorkspaceError> {
        match run_id {
            Some(rid) => self.run_documents(rid),
            None => self.read(|db| db.list_documents("")),
        }
    }

    fn get_doc(&self, doc_id: &str) -> Result<DocumentRow, WorkspaceError> {
        self.read(|db| db.get_document(doc_id))?
            .ok_or_else(|| WorkspaceError::NotFound(doc_id.into()))
    }

    fn check_doc(&self, doc_id: &str) -> Result<DocCheckRow, WorkspaceError> {
        let row = self.get_doc(doc_id)?;
        let abs_path = self.workspace.doc_path(&row.file_path);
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

        let run_id = crate::telemetry_bridge::run_id_from_artifact_path(&row.file_path);
        let guard_failures = if file_exists {
            let pack = match &run_id {
                Some(run_id) => packs::of_run(&self.workspace, run_id)?,
                None => packs::selected(&self.workspace, None)?,
            };
            self.guard_failures(&pack, &row.doc_type, &content)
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
            file_path: abs_path.display().to_string(),
            file_exists,
            frontmatter_complete,
            body_filled,
            placeholder_count,
            checkboxes_total,
            checkboxes_checked,
            passed,
        };
        if let Some(run_id) = run_id {
            let run_row = self.run_row(&run_id)?;
            crate::telemetry_bridge::doc_check_span(
                &self.workspace.root,
                run_row.as_ref(),
                &result,
            );
        }
        Ok(result)
    }

    fn pipeline_status(&self, run_id: &str) -> Result<PipelineStatusRow, WorkspaceError> {
        let session = self.session(run_id)?;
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
        let session = self.session(run_id)?;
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
        if let Some(topic) = self.waiting_topic(run_id)? {
            return Ok(format!(
                "popsicle topic verify {topic}  # `{stage}` waits for the topic's joint acceptance"
            ));
        }
        if current.status == StageStatus::StageInProgress {
            if let Promotion::RebaseRequired { pinned } =
                self.promotion_state(&session, idx, run_id)?
            {
                return Ok(format!(
                    "rebase_required: `{stage}` promotes and this checkout does not contain the product's pinned commit {pinned}; `git rebase {pinned}`, then `popsicle pipeline stage complete {stage} --run {run_id}` (the engine reruns the spec check)"
                ));
            }
            if is_gate_only {
                return Ok(format!(
                    "run gate: `popsicle pipeline stage complete {stage} --run {run_id}`（本 stage 只有机验 gate，不需要文档）{gate_hint}"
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
        self.complete_stage_with(stage, run_id, confirm, false, false)
            .map(|(row, _)| row)
    }
}

impl LocalWorkspace {
    /// `pipeline stage complete`: also returns the records of the checks this
    /// attempt evaluated. `no_reuse` runs every check (PDR-015); `wait` stays
    /// until background checks are finished (PDR-020).
    pub fn complete_stage_with(
        &mut self,
        stage: &str,
        run_id: &str,
        confirm: bool,
        no_reuse: bool,
        wait: bool,
    ) -> Result<(StageCompleteRow, Vec<crate::gate::CheckRecord>), WorkspaceError> {
        self.hold_directories(run_id)?;
        let done = self.complete_stage_inner(stage, run_id, confirm, no_reuse, wait)?;
        self.release_when_ended(run_id)?;
        Ok(done)
    }

    /// Complete a member's stage with the topic's evidence. The members share
    /// one directory, so none of them has to be the one that writes there.
    pub(crate) fn complete_jointly(
        &mut self,
        stage: &str,
        run_id: &str,
    ) -> Result<(), WorkspaceError> {
        self.complete_stage_inner(stage, run_id, false, false, false)?;
        self.release_when_ended(run_id)
    }

    fn release_when_ended(&mut self, run_id: &str) -> Result<(), WorkspaceError> {
        if !self.run_is_open(run_id)? {
            crate::topics::release(self, run_id)?;
        }
        Ok(())
    }

    /// The run works where the store is and, when it has one, in its
    /// worktree; in directories popsicle made, only while no other run does.
    fn hold_directories(&self, run_id: &str) -> Result<(), WorkspaceError> {
        let Some(run) = self.run_row(run_id)? else {
            return Ok(());
        };
        let own = run.worktree_path.map(PathBuf::from).filter(|p| p.is_dir());
        for path in std::iter::once(self.workspace.root.clone()).chain(own) {
            crate::topics::hold(self, &path, &run.issue_key, run_id, false)?;
        }
        Ok(())
    }

    /// The topic whose joint acceptance the run waits for.
    fn waiting_topic(&self, run_id: &str) -> Result<Option<String>, WorkspaceError> {
        let Some(issue) = self.issue_key_for_run(run_id) else {
            return Ok(None);
        };
        Ok(crate::topics::of_issue(self, &issue)?
            .filter(|t| {
                let awaiting = t.member(&issue).and_then(|m| m.awaiting.as_ref());
                awaiting.is_some_and(|a| a.run_id == run_id)
            })
            .map(|t| t.id))
    }

    /// Checks of these gates that a topic runs once for all its members.
    fn joint_names(
        gates: &[skill_runtime::GateSpec],
        checks: &BTreeMap<String, crate::project_config::CheckBinding>,
    ) -> Vec<String> {
        gates
            .iter()
            .filter_map(|g| g.check_name())
            .filter(|name| {
                checks.get(*name).is_some_and(|b| {
                    b.skip.is_none() && b.joint.unwrap_or(*name == crate::quality::GREEN_CHECK)
                })
            })
            .map(str::to_string)
            .collect()
    }

    /// Whether every stage of the run with a joint check is completed.
    pub(crate) fn is_past_joint_checks(&self, run_id: &str) -> Result<bool, WorkspaceError> {
        if !self.run_is_open(run_id)? {
            return Ok(true);
        }
        let config = load_project_config(&self.workspace.root).unwrap_or_default();
        let session = self.session(run_id)?;
        let last = session
            .pipeline
            .stages
            .iter()
            .rposition(|s| !Self::joint_names(&s.gate, &config.checks).is_empty());
        let current = session.run.current_stage_index as usize;
        Ok(last.is_some_and(|last| current > last))
    }

    /// The topic that verifies this run's joint checks, unless the run has to
    /// be verified on its own: marked so, or changing paths the project lists.
    fn joint_topic(
        &self,
        run: &RunRow,
        config: &crate::project_config::ProjectConfig,
    ) -> Result<Option<crate::topics::Topic>, WorkspaceError> {
        let Some(topic) = crate::topics::of_issue(self, &run.issue_key)? else {
            return Ok(None);
        };
        // A child worktree is another branch: its commit is not the topic's.
        let elsewhere = run.branch.as_deref().is_some_and(|b| b != topic.branch);
        if elsewhere || topic.member(&run.issue_key).is_some_and(|m| m.alone) {
            return Ok(None);
        }
        let risky = &config.workflow.verify_alone;
        if !risky.is_empty() && !run.base_sha.is_empty() {
            let integrated = self.integrated_by_other_runs(&run.run_id)?;
            let changed = crate::gate::changed_by_run(
                &self.workspace.root,
                &run.base_sha,
                &run.run_id,
                &integrated,
            );
            let hits = |f: &String| risky.iter().any(|p| crate::gate::glob_match(p, f));
            if changed.unwrap_or_default().iter().any(hits) {
                return Ok(None);
            }
        }
        Ok(Some(topic))
    }

    /// The joint checks of the members' pipelines.
    fn joint_check_names(
        &self,
        topic: &crate::topics::Topic,
        config: &crate::project_config::ProjectConfig,
    ) -> Result<Vec<String>, WorkspaceError> {
        let mut names: Vec<String> = Vec::new();
        for m in &topic.members {
            if let Some(run) = self.run_ids_for_issue(&m.issue).pop() {
                for stage in &self.session(&run)?.pipeline.stages {
                    names.extend(Self::joint_names(&stage.gate, &config.checks));
                }
            }
        }
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// What the joint acceptance of the topic says about `head` (PDR-032), by
    /// what this checkout is configured for. Without joint checks there is
    /// nothing to verify.
    pub(crate) fn joint_standing(
        &self,
        topic: &crate::topics::Topic,
        head: &crate::check_reuse::Head,
    ) -> Result<crate::delivery::Joint, WorkspaceError> {
        let config = load_project_config(&self.workspace.root).unwrap_or_default();
        let names = self.joint_check_names(topic, &config)?;
        if names.is_empty() {
            return Ok(crate::delivery::Joint::NotNeeded);
        }
        let mut products = Vec::new();
        for m in &topic.members {
            products.push(self.get_issue(&m.issue)?.product_id);
        }
        products.sort();
        products.dedup();
        let of = |p| self.joint_context(topic, p, &config);
        let ctxs: Vec<_> = products.iter().map(|p| of(p)).collect();
        Ok(crate::topics::standing(&ctxs, topic, &names, head))
    }

    /// Run the topic's joint checks for one product, unless this commit has a
    /// passed result: `(records, whether they ran)`.
    pub(crate) fn joint_checks(
        &mut self,
        topic: &crate::topics::Topic,
        product: &str,
        wait: bool,
    ) -> Result<(Vec<crate::gate::CheckRecord>, bool), WorkspaceError> {
        let config = load_project_config(&self.workspace.root).unwrap_or_default();
        let names = self.joint_check_names(topic, &config)?;
        if names.is_empty() {
            return Err(WorkspaceError::InvalidState(format!(
                "topic:{} has no joint checks: bind `checks.accept`, or mark a check `joint: true`",
                topic.id
            )));
        }
        let commit = crate::gate::head_commit(&self.workspace.root).0;
        let workspace_id = storage::remote::config::workspace_id_of(&self.workspace.state);
        let mut ctx = self.joint_context(topic, product, &config);
        if let Some(records) = crate::topics::results(&ctx, &topic.id, &names) {
            return Ok((records, false));
        }
        ctx.finished = match commit.filter(|_| config.checks.values().any(|c| c.background)) {
            Some(commit) => crate::queue::finished_records(&workspace_id, &commit)?,
            None => Vec::new(),
        };
        let gates: Vec<_> = names
            .iter()
            .map(|n| skill_runtime::GateSpec::Check(n.clone()))
            .collect();
        let project = crate::machine::project_name(&self.workspace.root);
        let requester = crate::queue::Requester {
            workspace_id: &workspace_id,
            project: &project,
            issue_key: &topic.id,
        };
        let (mut settled, pending) = Self::settle_elsewhere(&ctx, &gates, &requester, wait)?;
        if !pending.is_empty() {
            return Err(WorkspaceError::InvalidState(format!(
                "check-pending:{JOINT_STAGE}:{}:{}",
                topic.id,
                crate::queue::describe(&pending)
            )));
        }
        let mut evidence = load_evidence(&self.workspace, &topic.id);
        let mut records = Vec::new();
        for (name, gate) in names.iter().zip(&gates) {
            let report = settled
                .remove(name)
                .unwrap_or_else(|| crate::gate::evaluate_one(&ctx, gate));
            let report = crate::quality::judge(&ctx, &[], &evidence, report);
            records.extend(report.record);
        }
        evidence.checks.extend(
            records
                .iter()
                .filter(|r| r.job.is_none() || !evidence.checks.iter().any(|c| c.job == r.job))
                .cloned()
                .collect::<Vec<_>>(),
        );
        save_evidence(&self.workspace, &evidence)?;
        for record in &records {
            crate::telemetry_bridge::check_span(&self.workspace.root, &topic.id, None, record);
        }
        Ok((records, true))
    }

    /// Results of the gates' external sources (PDR-025). A check that must not
    /// run here and has none stops the stage; GitHub is not asked about a
    /// checkout with changes, whose results it cannot have.
    fn external_reports(
        ctx: &crate::gate::GateContext,
        gates: &[skill_runtime::GateSpec],
    ) -> Result<BTreeMap<String, crate::gate::GateReport>, WorkspaceError> {
        let mut out = BTreeMap::new();
        let mut host = None;
        for name in gates.iter().filter_map(|g| g.check_name()) {
            let Some(source) = ctx.checks.get(name).and_then(|b| b.external.as_ref()) else {
                continue;
            };
            let mut ask = || -> Result<Vec<crate::external::Candidate>, WorkspaceError> {
                if host.is_none() {
                    host = Some(crate::github::GitHub::open(ctx.root)?);
                }
                match &host {
                    Some(host) => crate::external::collect(host, ctx, name),
                    None => Ok(Vec::new()),
                }
            };
            let dirty = crate::gate::head_commit(ctx.root).1;
            let found = match (source.required, dirty) {
                (false, true) => continue,
                (false, _) => ask().unwrap_or_default(),
                (true, _) => ask()?,
            };
            let why: Vec<String> = found
                .iter()
                .filter_map(|c| Some(format!("{}: {}", c.url, c.refused.as_ref()?)))
                .collect();
            if let Some(record) = found.into_iter().find_map(|c| c.record) {
                out.insert(name.to_string(), crate::external::report(record));
            } else if source.required {
                return Err(WorkspaceError::InvalidState(format!(
                    "external-wait:{}:{}:{name}:{}",
                    ctx.stage,
                    ctx.run_id,
                    if why.is_empty() {
                        format!("{} has no run for this commit", source.workflow)
                    } else {
                        why.join("; ")
                    }
                )));
            }
        }
        Ok(out)
    }

    /// Results of the gates' checks that do not run in this process: external
    /// ones, then background jobs.
    #[allow(clippy::type_complexity)]
    fn settle_elsewhere(
        ctx: &crate::gate::GateContext,
        gates: &[skill_runtime::GateSpec],
        requester: &crate::queue::Requester,
        wait: bool,
    ) -> Result<
        (
            BTreeMap<String, crate::gate::GateReport>,
            Vec<crate::queue::Pending>,
        ),
        WorkspaceError,
    > {
        let external = Self::external_reports(ctx, gates)?;
        let here: Vec<_> = gates
            .iter()
            .filter(|g| !g.check_name().is_some_and(|n| external.contains_key(n)))
            .cloned()
            .collect();
        let (mut settled, pending) = crate::queue::settle(ctx, &here, requester, wait)?;
        settled.extend(external);
        Ok((settled, pending))
    }

    /// Call `f` with the situation `check` is judged in: the run's, or once
    /// for each product of a topic.
    pub(crate) fn with_check(
        &self,
        of: &crate::check_cli::For,
        check: &str,
        mut f: impl FnMut(&crate::gate::GateContext) -> Result<(), WorkspaceError>,
    ) -> Result<(), WorkspaceError> {
        let config = load_project_config(&self.workspace.root).unwrap_or_default();
        match of {
            crate::check_cli::For::Topic(id) => {
                let topic = crate::topics::get(self, id)?;
                let mut products = std::collections::BTreeSet::new();
                for m in &topic.members {
                    products.insert(self.get_issue(&m.issue)?.product_id);
                }
                for product in &products {
                    f(&self.joint_context(&topic, product, &config))?;
                }
                Ok(())
            }
            crate::check_cli::For::Run(id) => {
                let run = self
                    .run_row(id)?
                    .ok_or_else(|| WorkspaceError::NotFound(format!("run {id}")))?;
                let session = self.session(id)?;
                let stage = session
                    .pipeline
                    .stages
                    .iter()
                    .find(|s| s.gate.iter().any(|g| g.check_name() == Some(check)))
                    .ok_or_else(|| {
                        WorkspaceError::NotFound(format!("a stage of run {id} gated on `{check}`"))
                    })?;
                f(&crate::gate::GateContext {
                    root: &self.workspace.root,
                    state_dir: &self.workspace.state,
                    product: &self.get_issue(&run.issue_key)?.product_id,
                    run_id: id,
                    stage: &stage.name,
                    base_sha: &run.base_sha,
                    checks: &config.checks,
                    machine: None,
                    finished: Vec::new(),
                    no_reuse: false,
                })
            }
        }
    }

    fn joint_context<'a>(
        &'a self,
        topic: &'a crate::topics::Topic,
        product: &'a str,
        config: &'a crate::project_config::ProjectConfig,
    ) -> crate::gate::GateContext<'a> {
        crate::gate::GateContext {
            root: &self.workspace.root,
            state_dir: &self.workspace.state,
            product,
            run_id: &topic.id,
            stage: JOINT_STAGE,
            base_sha: &topic.base_sha,
            checks: &config.checks,
            machine: crate::global_config::global_home()
                .and_then(|home| storage::machines::check_origin(&home))
                .ok(),
            finished: Vec::new(),
            no_reuse: false,
        }
    }

    fn complete_stage_inner(
        &mut self,
        stage: &str,
        run_id: &str,
        confirm: bool,
        no_reuse: bool,
        wait: bool,
    ) -> Result<(StageCompleteRow, Vec<crate::gate::CheckRecord>), WorkspaceError> {
        let mut session = self.session(run_id)?;
        let snap = session.snapshot();
        let current_name = snap.current_stage_name().unwrap_or("");
        if current_name != stage {
            return Err(WorkspaceError::InvalidState(format!(
                "current stage is `{current_name}`, not `{stage}`"
            )));
        }
        if let Some(issue) = self.issue_key_for_run(run_id) {
            crate::decisions::require_decided(&self.workspace, &issue)?;
        }
        let idx = session.run.current_stage_index as usize;
        // Machine gate axis: evaluated for EVERY approval_mode BEFORE the human
        // approval axis; `auto` cannot bypass it. Fail-closed.
        let product = match self.issue_key_for_run(run_id) {
            Some(key) => self
                .get_issue(&key)
                .map(|i| i.product_id)
                .unwrap_or_default(),
            None => String::new(),
        };
        let caller = current_session_id();
        self.read(|db| {
            ensure_may_complete(
                db,
                run_id,
                stage,
                &storage::time::now_rfc3339(),
                caller.as_deref(),
            )
        })?;
        // Nothing below means anything with other skills than the run's.
        packs::of_run(&self.workspace, run_id)?;
        self.require_stage_documents(&session, idx, run_id, stage)?;
        self.require_landed_artifacts(&session, idx, run_id, stage, &product)?;
        self.require_boundary(&session, run_id, stage)?;
        let promotion = self.promotion_state(&session, idx, run_id)?;
        if let Promotion::RebaseRequired { pinned } = &promotion {
            return Err(WorkspaceError::InvalidState(format!(
                "rebase-required:{stage}:product {product} was promoted at {pinned}; rebase onto it (`git rebase {pinned}`) and rerun `popsicle pipeline stage complete {stage} --run {run_id}`"
            )));
        }
        let mut gates = session
            .pipeline
            .stages
            .get(idx)
            .map(|s| s.gate.clone())
            .unwrap_or_default();
        // A rebased run re-proves its requirements before it promotes (CollabI5).
        if matches!(promotion, Promotion::Revalidate { .. })
            && !gates.iter().any(|g| g.check_name() == Some("spec"))
        {
            gates.push(skill_runtime::GateSpec::Check("spec".into()));
        }
        let mut checked = Vec::new();
        if !gates.is_empty() {
            let config = load_project_config(&self.workspace.root).unwrap_or_default();
            let mut evidence = load_evidence(&self.workspace, run_id);
            let base_sha = self
                .run_row(run_id)?
                .map(|r| r.base_sha)
                .unwrap_or_default();
            let workspace_id = storage::remote::config::workspace_id_of(&self.workspace.state);
            let finished = crate::gate::head_commit(&self.workspace.root)
                .0
                .filter(|_| config.checks.values().any(|c| c.background))
                .map(|commit| crate::queue::finished_records(&workspace_id, &commit))
                .transpose()?
                .unwrap_or_default();
            let ctx = crate::gate::GateContext {
                root: &self.workspace.root,
                state_dir: &self.workspace.state,
                product: &product,
                run_id,
                stage,
                base_sha: &base_sha,
                checks: &config.checks,
                machine: crate::global_config::global_home()
                    .and_then(|home| storage::machines::check_origin(&home))
                    .ok(),
                finished,
                no_reuse,
            };
            let targets = self.target_intents(run_id)?;
            // A member of a topic does not run the joint checks: it takes the
            // topic's result for this commit, or waits for one.
            let joint = Self::joint_names(&gates, &config.checks);
            let topic = match (joint.is_empty(), self.run_row(run_id)?) {
                (false, Some(run)) => self.joint_topic(&run, &config)?,
                _ => None,
            };
            let taken = topic.as_ref().and_then(|t| {
                let ctx = self.joint_context(t, &product, &config);
                crate::topics::results(&ctx, &t.id, &joint)
            });
            let (waits, gates): (Vec<_>, Vec<_>) = gates.iter().cloned().partition(|g| {
                topic.is_some() && g.check_name().is_some_and(|n| joint.iter().any(|j| j == n))
            });
            // Background checks first: while one has no result, running the
            // others here would only be repeated later.
            let project = crate::machine::project_name(&self.workspace.root);
            let requester = crate::queue::Requester {
                workspace_id: &workspace_id,
                project: &project,
                issue_key: &self.issue_key_for_run(run_id).unwrap_or_default(),
            };
            let (mut settled, pending) = Self::settle_elsewhere(&ctx, &gates, &requester, wait)?;
            if !pending.is_empty() {
                return Err(WorkspaceError::InvalidState(format!(
                    "check-pending:{stage}:{run_id}:{}",
                    crate::queue::describe(&pending)
                )));
            }
            let adopted = topic.iter().flat_map(|t| {
                let records = taken.clone().unwrap_or_default();
                records
                    .into_iter()
                    .map(|r| crate::gate::adopt(r, stage, &t.id))
            });
            let reports: Vec<_> = gates
                .iter()
                .map(|g| {
                    g.check_name()
                        .and_then(|name| settled.remove(name))
                        .unwrap_or_else(|| crate::gate::evaluate_one(&ctx, g))
                })
                .chain(adopted)
                .map(|r| crate::quality::judge(&ctx, &targets, &evidence, r))
                .collect();
            // A background result is in the evidence once, however often the
            // stage is tried.
            checked = reports
                .iter()
                .filter_map(|r| r.record.clone())
                .filter(|r| r.job.is_none() || !evidence.checks.iter().any(|c| c.job == r.job))
                .collect();
            evidence.checks.extend(checked.iter().cloned());
            save_evidence(&self.workspace, &evidence)?;
            let run_row = self.run_row(run_id)?;
            for record in &checked {
                crate::telemetry_bridge::check_span(
                    &self.workspace.root,
                    run_id,
                    run_row.as_ref(),
                    record,
                );
            }
            if let Some(failed) = reports.iter().find(|r| !r.passed) {
                return Err(WorkspaceError::InvalidState(format!(
                    "gate:{stage}:{} — {}",
                    failed.name, failed.detail
                )));
            }
            if let (Some(topic), None, false) = (&topic, &taken, waits.is_empty()) {
                let issue = self.issue_key_for_run(run_id).unwrap_or_default();
                crate::topics::wait(self, &topic.id, &issue, run_id, stage)?;
                let topic = crate::topics::get(self, &topic.id)?;
                let missing = crate::topics::missing(self, &topic)?;
                return Err(WorkspaceError::InvalidState(format!(
                    "joint-wait:{stage}:{}:{}",
                    topic.id,
                    crate::topics::describe_unmet(&missing)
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
        let issue_key = self.issue_key_for_run(run_id).unwrap_or_default();
        session.set_span_sink(crate::telemetry_bridge::session_span_sink(
            &self.workspace.root,
            &issue_key,
        ));
        session
            .complete_current()
            .map_err(|e| WorkspaceError::InvalidState(format!("complete failed: {e:?}")))?;
        let skills = session.pipeline.stages[idx].skill_names();
        let promotes = session.pipeline.stages[idx].promotes;
        let head_sha = crate::gate::head_commit(&self.workspace.root)
            .0
            .unwrap_or_default();
        let completion = StageCompletion {
            index: idx,
            head_sha: head_sha.clone(),
            doc_ids: self
                .run_documents(run_id)?
                .into_iter()
                .filter(|d| skills.contains(&d.doc_type.as_str()))
                .map(|d| d.id)
                .collect(),
        };
        let workspace = self.workspace.clone();
        self.write(|tx| {
            // Gates ran without the write lock; make sure nobody completed this
            // stage meanwhile before recording the transition.
            let now = load_session(tx, &workspace, run_id)?;
            if now.run.current_stage_index as usize != idx
                || now.stages[idx].status != StageStatus::StageInProgress
            {
                return Err(WorkspaceError::InvalidState(format!(
                    "stage-moved:{stage}:another session completed `{stage}` meanwhile; run `popsicle pipeline status --run {run_id}`"
                )));
            }
            let now = storage::time::now_rfc3339();
            ensure_may_complete(tx, run_id, stage, &now, caller.as_deref())?;
            save_session(tx, &session, Some(completion))?;
            tx.release_claims(run_id, stage, &now)?;
            if let Promotion::Revalidate { head } = &promotion {
                tx.set_run_base_sha(run_id, head)?;
            }
            if promotes && !head_sha.is_empty() && !product.is_empty() {
                tx.put_product_pin(&ProductPinRow {
                    product_id: product.clone(),
                    pinned_sha: head_sha.clone(),
                    updated_at: now.clone(),
                    updated_by_run: Some(run_id.to_string()),
                })?;
            }
            Ok(())
        })?;
        let snap = session.snapshot();
        let row = StageCompleteRow {
            current_stage: snap.current_stage_name().unwrap_or("done").into(),
            downstream_ready: snap.run_status != PipelineRunStatus::RunCompleted,
        };
        Ok((row, checked))
    }

    /// A finished spec run changed requirements: say how to describe that in
    /// the pull request.
    fn next_after_spec(&self, run_id: &str) -> Result<Option<String>, WorkspaceError> {
        let session = self.session(run_id)?;
        if session.pipeline.boundary != Some(skill_runtime::Boundary::Spec)
            || session.run.status != PipelineRunStatus::RunCompleted
        {
            return Ok(None);
        }
        let Some(run) = self.run_row(run_id)? else {
            return Ok(None);
        };
        let product = self.get_issue(&run.issue_key)?.product_id;
        Ok((!product.is_empty()).then(|| {
            format!("popsicle product changes {product} --run {run_id}  # for the pull request")
        }))
    }

    /// `run note`: record progress on a run's current stage (ADR-037).
    pub fn add_run_note(&mut self, run_id: &str, body: &str) -> Result<RunNoteRow, WorkspaceError> {
        let session = self.session(run_id)?;
        let stage = session.snapshot().current_stage_name().map(str::to_string);
        let note = RunNoteRow {
            id: 0,
            at: storage::time::now_rfc3339(),
            run_id: run_id.to_string(),
            stage,
            session_id: current_session_id(),
            body: body.trim().to_string(),
        };
        if note.body.is_empty() {
            return Err(WorkspaceError::InvalidState(
                "run-note:empty:pass the note text: popsicle run note --run <id> \"<text>\"".into(),
            ));
        }
        self.write(|tx| tx.insert_run_note(&note))?;
        Ok(note)
    }

    /// The latest notes on a stage of a run (oldest first).
    pub fn stage_notes(
        &self,
        run_id: &str,
        stage: Option<&str>,
        limit: usize,
    ) -> Result<Vec<RunNoteRow>, WorkspaceError> {
        self.read(|db| db.run_notes(run_id, stage, limit))
    }

    /// `popsicle context`: progress of the workspace, optionally one product.
    pub fn context_report(
        &self,
        product: Option<&str>,
    ) -> Result<crate::progress::ContextReport, WorkspaceError> {
        use crate::progress::*;
        let product = match product {
            Some(p) => Some(crate::workspace_readers::resolve_product_id(
                &self.workspace.root,
                p,
            )?),
            None => None,
        };
        let issues: Vec<IssueRow> = self
            .list_issues()?
            .into_iter()
            .filter(|i| product.as_ref().is_none_or(|p| &i.product_id == p))
            .collect();
        let mut active = Vec::new();
        let mut closed: Vec<(String, ClosedIssue)> = Vec::new();
        let mut open_items = Vec::new();
        let mut accept: Option<(u64, Acceptance)> = None;
        let judge = crate::check_reuse::Judge::open(&self.workspace.root, &self.workspace.state);
        // `of`: an issue, or a topic that was verified after its issues closed.
        let mut accepted = |of: &str, run_id: &str| {
            for c in load_evidence(&self.workspace, run_id).checks {
                if c.check == "accept" && accept.as_ref().is_none_or(|(t, _)| c.finished_at > *t) {
                    accept = Some((
                        c.finished_at,
                        Acceptance {
                            issue_key: of.to_string(),
                            run_id: run_id.to_string(),
                            status: c.status.clone(),
                            detail: c.detail.clone(),
                            evidence: c.evidence.as_ref().map(|e| e.path.clone()),
                            misfits: judge.misfits(run_id, &c),
                            unproven: c.acceptance.as_ref().map(|a| a.unproven()),
                            commit: c.commit,
                        },
                    ));
                }
            }
        };
        for topic in crate::topics::list(self)? {
            let of_product = |m: &storage::topics::Member| issues.iter().any(|i| i.key == m.issue);
            if topic.members.iter().any(of_product) {
                accepted(&topic.id, &topic.id);
            }
        }
        for issue in &issues {
            let runs = self.read(|db| db.runs_for_issue(&issue.key))?;
            let Some(latest) = runs.iter().max_by(|a, b| a.created_at.cmp(&b.created_at)) else {
                continue;
            };
            let docs = self.run_documents(&latest.run_id)?;
            let read_doc = |d: &DocumentRow| {
                fs::read_to_string(self.workspace.doc_path(&d.file_path)).unwrap_or_default()
            };
            let is_active =
                self.active_run_id(&issue.key)?.as_deref() == Some(latest.run_id.as_str());
            if is_active || issue.status == "done" {
                for d in &docs {
                    for item in open_items_of(&read_doc(d)) {
                        open_items.push(OpenItem {
                            issue_key: issue.key.clone(),
                            doc_id: d.id.clone(),
                            item,
                        });
                    }
                }
            }
            accepted(&issue.key, &latest.run_id);
            if is_active {
                let session = self.session(&latest.run_id)?;
                let snap = session.snapshot();
                let stage = snap.current_stage_name().unwrap_or("done").to_string();
                let claim = self.stage_claim(&latest.run_id, &stage)?;
                let last_note = self
                    .stage_notes(&latest.run_id, None, 1)?
                    .pop()
                    .map(|n| n.body);
                active.push(ActiveRun {
                    issue_key: issue.key.clone(),
                    title: issue.title.clone(),
                    product: issue.product_id.clone(),
                    run_id: latest.run_id.clone(),
                    pipeline: latest.pipeline_name.clone(),
                    stage,
                    stage_index: snap.current_stage_index,
                    total_stages: snap.total_stages,
                    worktree_path: latest.worktree_path.clone(),
                    claimed_by: claim.as_ref().map(|(c, label)| {
                        if label.is_empty() {
                            c.session_id.clone()
                        } else {
                            format!("{label} ({})", c.session_id)
                        }
                    }),
                    lease_expires_at: claim.map(|(c, _)| c.expires_at),
                    last_note,
                });
            } else if issue.status == "done" {
                let last = docs
                    .iter()
                    .max_by_key(|d| d.id.trim_start_matches("doc-").parse::<u64>().unwrap_or(0));
                let conclusion = last
                    .and_then(|d| conclusion_of(&read_doc(d)))
                    .unwrap_or_default();
                closed.push((
                    latest.created_at.clone(),
                    ClosedIssue {
                        key: issue.key.clone(),
                        title: issue.title.clone(),
                        product: issue.product_id.clone(),
                        conclusion,
                    },
                ));
            }
        }
        closed.sort_by(|a, b| b.0.cmp(&a.0));
        closed.truncate(10);
        let keep: Vec<String> = closed
            .iter()
            .map(|c| c.1.key.clone())
            .chain(active.iter().map(|a| a.issue_key.clone()))
            .collect();
        open_items.retain(|o| keep.contains(&o.issue_key));
        Ok(ContextReport {
            generated_at: storage::time::now_rfc3339(),
            product,
            active,
            recently_closed: closed.into_iter().map(|c| c.1).collect(),
            open_items,
            acceptance: accept.map(|(_, a)| a),
        })
    }
}

/// Where a promoting stage stands against its product's pinned commit (ADR-036).
enum Promotion {
    /// Not a promoting stage, no pin yet, or the run already contains the pin.
    Clear,
    /// The checkout does not contain the pinned commit: rebase first (CollabI5).
    RebaseRequired { pinned: String },
    /// Rebased onto the pin since the run started: rerun the spec check.
    Revalidate { head: String },
}

fn git_is_ancestor(root: &Path, ancestor: &str, descendant: &str) -> bool {
    ProcessCommand::new("git")
        .args(["merge-base", "--is-ancestor", ancestor, descendant])
        .current_dir(root)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Literal part of a glob before its first wildcard.
fn glob_prefix(glob: &str) -> &str {
    let end = glob.find(['*', '?', '[', '{']).unwrap_or(glob.len());
    &glob[..end]
}

/// An open issue that writes in the same place.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Overlap {
    pub issue: String,
    pub title: String,
    pub topic: Option<String>,
    pub started: bool,
    pub paths: Vec<String>,
}

/// Two write scopes may touch the same files when one literal prefix contains
/// the other (`services/catalog/**` vs `services/**`).
fn scopes_overlap(a: &str, b: &str) -> bool {
    let (pa, pb) = (glob_prefix(a), glob_prefix(b));
    pa.starts_with(pb) || pb.starts_with(pa)
}

impl LocalWorkspace {
    /// Create an issue with what it belongs to, or nothing at all.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn create_related_issue(
        &mut self,
        issue_type: &str,
        title: &str,
        product_id: &str,
        pipeline: Option<&str>,
        priority: &str,
        description: &str,
        linked_task_ids: &[&str],
        proposed_tasks: &[(String, Option<String>)],
        relations: &crate::IssueRelations,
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
        let mut linked: Vec<String> = linked_task_ids
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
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

        let pipeline = pipeline.map(str::to_string);

        self.write(|tx| {
            let key = format!("PROJ-{}", tx.next_counter(Counter::Issue)?);
            let row = IssueRow {
                key: key.clone(),
                issue_type: issue_type.into(),
                priority: priority.into(),
                status: "open".into(),
                title: title.into(),
                product_id: product_id.clone(),
                spec_id: product_id,
                pipeline,
                description: description.into(),
                scope: relations.scope.clone(),
            };
            tx.put_issue(&row)?;
            let mut sort_order = 0u32;
            for task_id in &linked {
                tx.insert_issue_task(&IssueTaskLink {
                    issue_key: key.clone(),
                    role: "linked".into(),
                    task_id: Some(task_id.clone()),
                    proposed_title: None,
                    journey_stage: None,
                    source: "issue-create".into(),
                    sort_order,
                })?;
                sort_order += 1;
            }
            for (proposed_title, journey_stage) in proposed_tasks {
                let title = proposed_title.trim();
                if title.is_empty() {
                    continue;
                }
                tx.insert_issue_task(&IssueTaskLink {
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
                })?;
                sort_order += 1;
            }
            if let Some(topic) = &relations.topic {
                crate::topics::join(tx, topic, &row.key, false)?;
            }
            if !relations.after.is_empty() {
                crate::topics::wait_for(tx, &row.key, &relations.after)?;
            }
            Ok(row)
        })
    }

    /// Open issues that write where `key` does and are not related to it yet.
    pub(crate) fn unrelated_overlaps(&self, key: &str) -> Result<Vec<Overlap>, WorkspaceError> {
        let issue = self.get_issue(key)?;
        if issue.scope.is_empty() {
            return Ok(Vec::new());
        }
        let topics = crate::topics::list(self)?;
        let topic_of = |key: &str| {
            let mut open = topics.iter().filter(|t| !t.closed);
            open.find(|t| t.member(key).is_some()).map(|t| t.id.clone())
        };
        let (mine, after) = (topic_of(key), crate::topics::dependencies(self, key)?);
        let mut out = Vec::new();
        for other in self.list_issues_oldest_first()? {
            if other.key == key || other.status == "done" || after.contains(&other.key) {
                continue;
            }
            let topic = topic_of(&other.key);
            if topic.is_some() && topic == mine {
                continue;
            }
            let both = |b: &&String| issue.scope.iter().any(|a| scopes_overlap(a, b));
            let paths: Vec<String> = other.scope.iter().filter(both).cloned().collect();
            if !paths.is_empty() {
                out.push(Overlap {
                    issue: other.key,
                    title: other.title,
                    topic,
                    started: other.status == "in_progress",
                    paths,
                });
            }
        }
        Ok(out)
    }

    /// `issue create --scope`: the paths the issue expects to write.
    pub fn edit_issue(
        &mut self,
        key: &str,
        edit: &crate::IssueEdit,
    ) -> Result<IssueRow, WorkspaceError> {
        self.write(|tx| {
            let mut issue = tx
                .get_issue(key)?
                .ok_or_else(|| WorkspaceError::NotFound(key.into()))?;
            let put = |field: &mut String, value: &Option<String>| {
                if let Some(v) = value {
                    field.clone_from(v);
                }
            };
            put(&mut issue.title, &edit.title);
            put(&mut issue.description, &edit.description);
            put(&mut issue.priority, &edit.priority);
            if let Some(scope) = &edit.scope {
                issue.scope.clone_from(scope);
            }
            tx.put_issue(&issue)?;
            Ok(issue)
        })
    }

    /// Task and write-scope overlaps between `issue` and other issues with an
    /// active run.
    fn overlap_warnings(&self, issue: &IssueRow) -> Result<Vec<String>, WorkspaceError> {
        let mine: Vec<String> = self
            .list_issue_tasks(&issue.key)?
            .into_iter()
            .filter(|l| l.role == "linked")
            .filter_map(|l| l.task_id)
            .collect();
        let mut out = Vec::new();
        for other in self.list_issues()? {
            if other.key == issue.key || self.active_run_id(&other.key)?.is_none() {
                continue;
            }
            let theirs: Vec<String> = self
                .list_issue_tasks(&other.key)?
                .into_iter()
                .filter(|l| l.role == "linked")
                .filter_map(|l| l.task_id)
                .collect();
            let shared: Vec<&String> = mine.iter().filter(|t| theirs.contains(t)).collect();
            if !shared.is_empty() {
                out.push(format!(
                    "task-overlap:{} also works on {}",
                    other.key,
                    shared
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                ));
            }
            for a in &issue.scope {
                for b in other.scope.iter().filter(|b| scopes_overlap(a, b)) {
                    out.push(format!(
                        "scope-overlap:{} writes {b} (this issue: {a})",
                        other.key
                    ));
                }
            }
        }
        Ok(out)
    }

    fn promotion_state(
        &self,
        session: &PipelineSession,
        idx: usize,
        run_id: &str,
    ) -> Result<Promotion, WorkspaceError> {
        if !session.pipeline.stages.get(idx).is_some_and(|s| s.promotes) {
            return Ok(Promotion::Clear);
        }
        let Some(run) = self.run_row(run_id)? else {
            return Ok(Promotion::Clear);
        };
        let product = self.get_issue(&run.issue_key)?.product_id;
        let Some(pin) = self.read(|db| db.get_product_pin(&product))? else {
            return Ok(Promotion::Clear);
        };
        let root = &self.workspace.root;
        let Some(head) = crate::gate::head_commit(root).0 else {
            return Ok(Promotion::Clear);
        };
        if !git_is_ancestor(root, &pin.pinned_sha, &head) {
            return Ok(Promotion::RebaseRequired {
                pinned: pin.pinned_sha,
            });
        }
        if !run.base_sha.is_empty() && !git_is_ancestor(root, &pin.pinned_sha, &run.base_sha) {
            return Ok(Promotion::Revalidate { head });
        }
        Ok(Promotion::Clear)
    }

    /// The groups of a comparison, each change with what was last found for
    /// its rule.
    fn change_groups(
        &self,
        product: &str,
        artifact: &serde_json::Value,
        language: crate::project_config::AgentLanguage,
    ) -> Result<String, WorkspaceError> {
        let root = &self.workspace.root;
        // A product that is gone now has no findings to show.
        let found =
            crate::product_map::verdicts(root, &self.workspace.state, product).unwrap_or_default();
        let groups = crate::spec_changes::groups(artifact, language);
        let mut groups = serde_json::to_value(groups).map_err(io_err)?;
        for list in groups
            .as_object_mut()
            .into_iter()
            .flat_map(|g| g.values_mut())
        {
            for change in list.as_array_mut().into_iter().flatten() {
                let text = |k: &str| change[k].as_str().unwrap_or_default().to_string();
                change["evidence"] = found
                    .get(&(text("file"), text("name")))
                    .cloned()
                    .unwrap_or_default();
            }
        }
        Ok(groups.to_string())
    }

    /// `product changes`: the requirement changes of `product` from `base`
    /// (default: where the run started, else where the branch left the remote
    /// default branch) to `head` (default: the working tree). With a run, the
    /// artifact is kept among its evidence.
    fn product_changes(
        &self,
        product: &str,
        base: Option<&str>,
        head: Option<&str>,
        run_id: Option<&str>,
        language: crate::project_config::AgentLanguage,
    ) -> Result<crate::CommandResponse, WorkspaceError> {
        let root = &self.workspace.root;
        let product = crate::workspace_readers::resolve_product_id(root, product)?;
        let run = match run_id {
            Some(id) => Some(
                self.run_row(id)?
                    .ok_or_else(|| WorkspaceError::NotFound(format!("run {id}")))?,
            ),
            None => None,
        };
        let commit = |rev: &str| {
            crate::gate::git(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{rev}^{{commit}}"),
                ],
            )
            .ok_or_else(|| WorkspaceError::NotFound(format!("commit {rev}")))
        };
        let base = match (base, run.map(|r| r.base_sha).filter(|s| !s.is_empty())) {
            (Some(base), _) => commit(base)?,
            (None, Some(started)) => commit(&started)?,
            (None, None) => crate::gate::git(root, &["merge-base", "HEAD", "origin/HEAD"])
                .ok_or_else(|| {
                    WorkspaceError::InvalidState(
                        "spec-changes:no remote default branch to compare with; pass --base <commit> or --run <run_id>".into(),
                    )
                })?,
        };
        let head = head.map(commit).transpose()?;
        let artifact = crate::spec_changes::impact(&crate::spec_changes::Comparison {
            root,
            product: &product,
            base: &base,
            head: head.as_deref(),
        })?;
        let short = |sha: &str| sha[..sha.len().min(10)].to_string();
        let markdown = crate::spec_changes::markdown(
            &artifact,
            &product,
            &short(&base),
            head.as_deref().map(short).as_deref(),
            language,
        );
        let mut fields = BTreeMap::from([
            ("markdown".into(), markdown),
            ("product".into(), product.clone()),
            ("base".into(), base),
            ("tool".into(), crate::intent_artifacts::tool_of(&artifact)),
            ("impact".into(), artifact.to_string()),
            (
                "groups".into(),
                self.change_groups(&product, &artifact, language)?,
            ),
        ]);
        if let Some(head) = head {
            fields.insert("head".into(), head);
        }
        if let Some(run_id) = run_id {
            let dir = self
                .workspace
                .artifacts_dir(run_id)
                .join("evidence/spec-changes");
            fs::create_dir_all(&dir).map_err(io_err)?;
            let path = dir.join(format!("{product}.impact.json"));
            fs::write(&path, artifact.to_string()).map_err(io_err)?;
            fields.insert("artifact".into(), path.display().to_string());
        }
        Ok(crate::CommandResponse {
            status: "ok",
            next_step: None,
            fields,
        })
    }

    /// `product pin`: set a product's pinned commit by hand (default HEAD).
    pub fn pin_product(
        &mut self,
        product: &str,
        sha: Option<&str>,
    ) -> Result<ProductPinRow, WorkspaceError> {
        let product = crate::workspace_readers::resolve_product_id(&self.workspace.root, product)?;
        let sha = match sha {
            Some(s) => s.to_string(),
            None => crate::gate::head_commit(&self.workspace.root)
                .0
                .ok_or_else(|| {
                    WorkspaceError::InvalidState(
                        "product-pin:not a git checkout; pass --sha".into(),
                    )
                })?,
        };
        let pin = ProductPinRow {
            product_id: product,
            pinned_sha: sha,
            updated_at: storage::time::now_rfc3339(),
            updated_by_run: None,
        };
        self.write(|tx| tx.put_product_pin(&pin))?;
        Ok(pin)
    }
}

fn notes_json(notes: &[RunNoteRow]) -> String {
    serde_json::to_string(
        &notes
            .iter()
            .map(|n| {
                serde_json::json!({
                    "at": n.at, "stage": n.stage, "session": n.session_id, "body": n.body
                })
            })
            .collect::<Vec<_>>(),
    )
    .unwrap_or_default()
}

/// `POPSICLE_SESSION`, when set: the session this process acts for.
pub fn current_session_id() -> Option<String> {
    SESSION_OVERRIDE
        .with(|s| s.borrow().clone())
        .or_else(|| std::env::var("POPSICLE_SESSION").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

thread_local! {
    /// The session of the HTTP request this thread serves (`Popsicle-Session`
    /// header); takes precedence over `POPSICLE_SESSION`.
    static SESSION_OVERRIDE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Act as `session` on this thread until the guard drops (HTTP API requests).
pub fn with_session<T>(session: Option<String>, f: impl FnOnce() -> T) -> T {
    SESSION_OVERRIDE.with(|s| *s.borrow_mut() = session);
    let out = f();
    SESSION_OVERRIDE.with(|s| *s.borrow_mut() = None);
    out
}

/// The process that started the session: the agent's shell on unix, this
/// process elsewhere.
fn session_pid() -> u32 {
    #[cfg(unix)]
    {
        std::os::unix::process::parent_id()
    }
    #[cfg(not(unix))]
    {
        std::process::id()
    }
}

fn local_user() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_else(|_| "unknown".into())
}

/// CollabI4: a stage can be completed only when nobody holds a live claim on
/// it, or the caller's session does.
fn ensure_may_complete(
    db: &dyn StateRead,
    run_id: &str,
    stage: &str,
    now: &str,
    caller: Option<&str>,
) -> Result<(), WorkspaceError> {
    let Some(claim) = db.live_claim(run_id, stage, now)? else {
        return Ok(());
    };
    if Some(claim.session_id.as_str()) == caller {
        return Ok(());
    }
    let label = db
        .get_session(&claim.session_id)?
        .map(|s| s.label)
        .unwrap_or_default();
    Err(WorkspaceError::InvalidState(format!(
        "claimed:{stage}:session {} ({label}) holds `{stage}` until {}; wait for it to release or expire, or run as that session (POPSICLE_SESSION={})",
        claim.session_id, claim.expires_at, claim.session_id
    )))
}

impl LocalWorkspace {
    fn claim_ttl_secs(&self) -> i64 {
        i64::from(
            load_project_config(&self.workspace.root)
                .map(|c| c.workflow.claim_ttl_minutes)
                .unwrap_or(30),
        ) * 60
    }

    fn lease_until(&self) -> String {
        storage::time::rfc3339(storage::time::unix_now() + self.claim_ttl_secs())
    }

    /// `session start`: register a session for this agent / terminal.
    pub fn start_session(&mut self, label: &str) -> Result<SessionRow, WorkspaceError> {
        let now = storage::time::now_rfc3339();
        let row = SessionRow {
            id: ulid::Ulid::generate().to_string(),
            label: label.to_string(),
            owner: local_user(),
            pid: i64::from(session_pid()),
            host: crate::machine::this_name(),
            started_at: now.clone(),
            last_seen_at: now.clone(),
            ended_at: None,
        };
        self.write(|tx| {
            tx.insert_session(&row)?;
            tx.record_activity(
                &now,
                &row.id,
                None,
                None,
                None,
                "session.start",
                Some(label),
            )
        })?;
        Ok(row)
    }

    /// Open sessions and the live claims, for `session list`.
    pub fn session_overview(&self) -> Result<(Vec<SessionRow>, Vec<ClaimRow>), WorkspaceError> {
        let now = storage::time::now_rfc3339();
        self.read(|db| Ok((db.open_sessions()?, db.live_claims(&now)?)))
    }

    /// `session end`: close the session and release its claims.
    pub fn end_session(&mut self, id: &str) -> Result<(), WorkspaceError> {
        let now = storage::time::now_rfc3339();
        self.write(|tx| {
            tx.get_session(id)?
                .ok_or_else(|| WorkspaceError::NotFound(format!("session {id}")))?;
            tx.end_session(id, &now)?;
            tx.record_activity(&now, id, None, None, None, "session.end", None)
        })
    }

    /// Keep the current session alive and renew its claims (every command
    /// run with `POPSICLE_SESSION` calls this).
    pub fn heartbeat(&mut self) -> Result<(), WorkspaceError> {
        let Some(id) = current_session_id() else {
            return Ok(());
        };
        if self.db.is_none() && self.remote.is_none() {
            return Ok(());
        }
        // Every write makes what other machines hold outdated, so a team hears
        // from a session at most once a minute.
        let beat = self.workspace.state.join("cache/heartbeat").join(&id);
        let limit = self.claim_ttl_secs().clamp(0, 600) as u64 / 10;
        let recent = || {
            let at = fs::metadata(&beat).ok()?.modified().ok()?;
            (at.elapsed().ok()?.as_secs() < limit).then_some(())
        };
        let in_team = self.remote.is_some() && packs::is_plain_name(&id);
        if in_team && recent().is_some() {
            return Ok(());
        }
        let now = storage::time::now_rfc3339();
        let until = self.lease_until();
        self.write(|tx| tx.heartbeat(&id, &now, &until))?;
        if in_team {
            let _ = fs::create_dir_all(beat.parent().unwrap_or(&beat));
            let _ = fs::write(&beat, "");
        }
        Ok(())
    }

    /// `POST /v1/sessions/{id}/heartbeat`: renew a named session.
    pub fn heartbeat_session(&mut self, id: &str) -> Result<SessionRow, WorkspaceError> {
        let session = self
            .read(|db| db.get_session(id))?
            .filter(|s| s.ended_at.is_none())
            .ok_or_else(|| WorkspaceError::NotFound(format!("session {id}")))?;
        let now = storage::time::now_rfc3339();
        let until = self.lease_until();
        self.write(|tx| tx.heartbeat(id, &now, &until))?;
        Ok(SessionRow {
            last_seen_at: now,
            ..session
        })
    }

    /// The activity feed, newest first (`GET /v1/activity`).
    pub fn activity(
        &self,
        run_id: Option<&str>,
        issue_key: Option<&str>,
        limit: usize,
    ) -> Result<Vec<storage::ActivityRow>, WorkspaceError> {
        self.read(|db| db.activity(run_id, issue_key, limit))
    }

    /// The state db's change counter (`/v1/ws`); `None` before the db exists.
    pub fn data_version(&self) -> Option<i64> {
        if let Some(remote) = &self.remote {
            return remote.recent_info().ok().map(|i| i.data_version as i64);
        }
        self.db.as_ref().and_then(|db| db.data_version().ok())
    }

    fn require_session(&self) -> Result<String, WorkspaceError> {
        let id = current_session_id().ok_or_else(|| {
            WorkspaceError::InvalidState(
                "no-session:claims belong to a session: run `popsicle session start --label <name>` and export POPSICLE_SESSION".into(),
            )
        })?;
        match self.read(|db| db.get_session(&id))? {
            Some(s) if s.ended_at.is_none() => Ok(id),
            _ => Err(WorkspaceError::InvalidState(format!(
                "no-session:session {id} is unknown or ended; run `popsicle session start` and export the new POPSICLE_SESSION"
            ))),
        }
    }

    /// `pipeline claim`: lease the current stage of a run (CollabI2).
    pub fn claim_stage(&mut self, run_id: &str, stage: &str) -> Result<ClaimRow, WorkspaceError> {
        let session = self.require_session()?;
        let current = self.session(run_id)?;
        let snap = current.snapshot();
        let current_name = snap.current_stage_name().unwrap_or("");
        if current_name != stage {
            return Err(WorkspaceError::InvalidState(format!(
                "current stage is `{current_name}`, not `{stage}`"
            )));
        }
        let now = storage::time::now_rfc3339();
        let until = self.lease_until();
        let issue_key = self.issue_key_for_run(run_id);
        self.write(|tx| {
            if let Some(live) = tx.live_claim(run_id, stage, &now)? {
                if live.session_id != session {
                    ensure_may_complete(tx, run_id, stage, &now, Some(&session))?;
                }
                tx.set_claim_expiry(&live.id, &until)?;
                return Ok(ClaimRow {
                    expires_at: until.clone(),
                    ..live
                });
            }
            let claim = ClaimRow {
                id: ulid::Ulid::generate().to_string(),
                run_id: run_id.to_string(),
                stage: stage.to_string(),
                session_id: session.clone(),
                claimed_at: now.clone(),
                expires_at: until.clone(),
                released_at: None,
            };
            tx.insert_claim(&claim)?;
            tx.record_activity(
                &now,
                &session,
                issue_key.as_deref(),
                Some(run_id),
                Some(stage),
                "stage.claim",
                None,
            )?;
            Ok(claim)
        })
    }

    /// `pipeline release`: give up the caller's claim on a stage.
    pub fn release_stage(&mut self, run_id: &str, stage: &str) -> Result<(), WorkspaceError> {
        let session = self.require_session()?;
        let now = storage::time::now_rfc3339();
        let issue_key = self.issue_key_for_run(run_id);
        self.write(|tx| {
            ensure_may_complete(tx, run_id, stage, &now, Some(&session))?;
            tx.release_claims(run_id, stage, &now)?;
            tx.record_activity(
                &now,
                &session,
                issue_key.as_deref(),
                Some(run_id),
                Some(stage),
                "stage.release",
                None,
            )
        })
    }

    /// What needs a human across the active runs (ADR-041 D2): the current
    /// stage of each run, classified as `approval`, `gate_failed`,
    /// `rebase_required` or `claim_expired`.
    pub fn inbox(&self) -> Result<Vec<InboxItem>, WorkspaceError> {
        let mode = crate::project_config::load_project_config(&self.workspace.root)
            .map(|c| c.workflow.approval_mode)
            .unwrap_or_default();
        let now = storage::time::now_rfc3339();
        let mut out = Vec::new();
        for d in crate::decisions::list(&self.workspace)? {
            let due = crate::decisions::is_due(self, &d);
            if d.standing == crate::decisions::Standing::Asked || due {
                out.push(InboxItem {
                    kind: "decision".into(),
                    issue_key: d.issues.first().cloned().unwrap_or_default(),
                    title: d.question,
                    run_id: String::new(),
                    stage: String::new(),
                    detail: d.id,
                });
            }
        }
        for issue in self.list_issues()? {
            let Some(run_id) = self.active_run_id(&issue.key)? else {
                continue;
            };
            let session = self.session(&run_id)?;
            let idx = session.snapshot().current_stage_index as usize;
            let Some(def) = session.pipeline.stages.get(idx) else {
                continue;
            };
            let item = |kind: &str, detail: String| InboxItem {
                kind: kind.into(),
                issue_key: issue.key.clone(),
                title: issue.title.clone(),
                run_id: run_id.clone(),
                stage: def.name.clone(),
                detail,
            };
            if let Promotion::RebaseRequired { pinned } =
                self.promotion_state(&session, idx, &run_id)?
            {
                out.push(item("rebase_required", format!("git rebase {pinned}")));
            }
            let evidence = load_evidence(&self.workspace, &run_id);
            if let Some(last) = evidence.checks.iter().rev().find(|c| c.stage == def.name) {
                if last.status == "failed" || last.status == "unbound" {
                    out.push(item(
                        "gate_failed",
                        format!(
                            "{}: {} (exit {})",
                            last.check,
                            last.command.clone().unwrap_or_default(),
                            last.exit_code
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| "-".into())
                        ),
                    ));
                }
            }
            let live = self.read(|db| db.live_claim(&run_id, &def.name, &now))?;
            // One that waits for the joint acceptance has nothing to claim it for.
            if live.is_none() && self.waiting_topic(&run_id)?.is_none() {
                if let Some(expired) = self.read(|db| db.expired_claim(&run_id, &def.name, &now))? {
                    out.push(item(
                        "claim_expired",
                        format!("{} · {}", expired.session_id, expired.expires_at),
                    ));
                }
            }
            let needs_human = crate::project_config::stage_needs_explicit_confirm(
                mode,
                &def.name,
                def.requires_approval,
            );
            if needs_human && live.is_none() {
                let skills = def.skill_names();
                let docs: Vec<DocumentRow> = self
                    .run_documents(&run_id)?
                    .into_iter()
                    .filter(|d| skills.contains(&d.doc_type.as_str()))
                    .collect();
                let checked = skills.is_empty()
                    || docs
                        .iter()
                        .any(|d| self.check_doc(&d.id).is_ok_and(|c| c.passed));
                if checked {
                    out.push(item(
                        "approval",
                        docs.last().map(|d| d.id.clone()).unwrap_or_default(),
                    ));
                }
            }
        }
        Ok(out)
    }

    /// The live claim on a stage, with the holder's label.
    pub fn stage_claim(
        &self,
        run_id: &str,
        stage: &str,
    ) -> Result<Option<(ClaimRow, String)>, WorkspaceError> {
        let now = storage::time::now_rfc3339();
        self.read(|db| {
            Ok(match db.live_claim(run_id, stage, &now)? {
                Some(c) => {
                    let label = db
                        .get_session(&c.session_id)?
                        .map(|s| s.label)
                        .unwrap_or_default();
                    Some((c, label))
                }
                None => None,
            })
        })
    }

    /// Create a git worktree on a new branch, by default beside the checkout
    /// in `<repo>.wt/<name>`.
    pub(crate) fn add_worktree(
        &self,
        name: &str,
        branch: &str,
        path: Option<&str>,
        // Go on with a branch that is there already.
        again: bool,
    ) -> Result<WorktreeSpec, WorkspaceError> {
        let root = &self.workspace.root.clone();
        let committed = ProcessCommand::new("git")
            .args(["diff", "--quiet", "HEAD", "--", ".popsicle/project.yaml"])
            .current_dir(root)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            && ProcessCommand::new("git")
                .args(["ls-files", "--error-unmatch", ".popsicle/project.yaml"])
                .current_dir(root)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
        if !committed {
            return Err(WorkspaceError::InvalidState(
                "worktree:project-yaml:commit .popsicle/project.yaml first; the worktree must carry the same workspace_id".into(),
            ));
        }
        let repo = crate::global_config::derive_project_name(root);
        let target = match path {
            Some(p) => PathBuf::from(p),
            None => root
                .parent()
                .unwrap_or(root)
                .join(format!("{repo}.wt"))
                .join(name),
        };
        let spec = WorktreeSpec {
            path: target,
            branch: branch.into(),
        };
        if let Some(parent) = spec.path.parent() {
            fs::create_dir_all(parent).map_err(io_err)?;
        }
        let git = |args: &[&str]| {
            ProcessCommand::new("git")
                .args(args)
                .current_dir(root)
                .output()
                .map_err(io_err)
        };
        let target = spec.path.display().to_string();
        let full = format!("refs/heads/{}", spec.branch);
        let exists = git(&["rev-parse", "--verify", "--quiet", &full])?;
        let args = if again && exists.status.success() {
            // git still knows the directory that is gone.
            git(&["worktree", "prune"])?;
            vec!["worktree", "add", &target, &spec.branch]
        } else {
            vec!["worktree", "add", "-b", &spec.branch, &target, "HEAD"]
        };
        let out = git(&args)?;
        if !out.status.success() {
            return Err(WorkspaceError::InvalidState(format!(
                "worktree:git:`git {}` failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        let spec = WorktreeSpec {
            path: fs::canonicalize(&spec.path).unwrap_or(spec.path),
            branch: spec.branch,
        };
        register_root(
            &self.workspace,
            RootEntry {
                path: spec.path.display().to_string(),
                name: repo,
                kind: "worktree".into(),
            },
        )?;
        Ok(spec)
    }

    /// `issue start --worktree [--path]`: create a git worktree on branch
    /// `idd/<KEY>` (default `../<repo>.wt/<KEY>`) and start the run there.
    pub fn start_run_in_worktree(
        &mut self,
        key: &str,
        spec_id: &str,
        pipeline: &str,
        path: Option<&str>,
    ) -> Result<(RunStartRow, WorktreeSpec), WorkspaceError> {
        let _ = self.get_issue(key)?;
        if let Some(active) = self.active_run_id(key)? {
            return Err(WorkspaceError::InvalidState(format!(
                "active-run:{active}:complete or cancel the active run before starting another"
            )));
        }
        self.can_start(key)?;
        let root = &self.workspace.root.clone();
        let spec = self.add_worktree(key, &format!("idd/{key}"), path, false)?;
        let base = crate::gate::head_commit(&spec.path).0.unwrap_or_default();
        crate::topics::record_worktree(&self.workspace, &spec, &base, None)?;
        match self.start_run(key, spec_id, pipeline, Some(&spec)) {
            Ok(run) => Ok((run, spec)),
            Err(e) => {
                crate::topics::forget_worktree(&spec.path);
                let _ = ProcessCommand::new("git")
                    .arg("worktree")
                    .arg("remove")
                    .arg("--force")
                    .arg(&spec.path)
                    .current_dir(root)
                    .status();
                let _ = ProcessCommand::new("git")
                    .args(["branch", "-D", &spec.branch])
                    .current_dir(root)
                    .status();
                Err(e)
            }
        }
    }
}

/// Where `issue start --worktree` put the run's code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeSpec {
    pub path: PathBuf,
    pub branch: String,
}

impl LocalWorkspace {
    /// Start a run of `key`; with `worktree`, the run works in that git
    /// worktree and branch (`issue start --worktree`, ADR-035).
    /// Refuse to start an issue that has to wait for others (PDR-023).
    pub(crate) fn can_start(&self, key: &str) -> Result<(), WorkspaceError> {
        let unmet = crate::topics::unmet(self, key)?;
        if unmet.is_empty() {
            return crate::decisions::require_decided(&self.workspace, key);
        }
        Err(WorkspaceError::InvalidState(format!(
            "topic:{key} waits for {}",
            crate::topics::describe_unmet(&unmet)
        )))
    }

    /// Checkouts made by hand are not guarded, only pointed out.
    fn shared_checkout_warning(&self, key: &str) -> Result<Option<String>, WorkspaceError> {
        let mut others = Vec::new();
        for issue in self.list_issues()? {
            if issue.key == key || issue.status != "in_progress" {
                continue;
            }
            if let Some(run) = self.active_run_id(&issue.key)? {
                if self
                    .run_row(&run)?
                    .is_some_and(|r| r.worktree_path.is_none())
                {
                    others.push(issue.key);
                }
            }
        }
        Ok((!others.is_empty()).then(|| {
            format!(
                "shared-checkout:{} may be writing in this checkout, too; `issue start --worktree` gives a run its own",
                others.join(", ")
            )
        }))
    }

    pub(crate) fn get_issue_row(&self, key: &str) -> Result<IssueRow, WorkspaceError> {
        self.get_issue(key)
    }

    /// Issues by number.
    pub(crate) fn list_issues_oldest_first(&self) -> Result<Vec<IssueRow>, WorkspaceError> {
        let mut issues = self.list_issues()?;
        let number = |key: &str| key.rsplit('-').next().and_then(|n| n.parse::<u64>().ok());
        issues.sort_by_key(|i| number(&i.key));
        Ok(issues)
    }

    pub(crate) fn run_is_open(&self, run_id: &str) -> Result<bool, WorkspaceError> {
        self.read(|db| run_is_open(db, run_id))
    }

    /// Tasks linked to each issue.
    pub(crate) fn tasks_by_issue(&self) -> Result<BTreeMap<String, Vec<String>>, WorkspaceError> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for link in self.read(|db| db.all_issue_tasks())? {
            out.entry(link.issue_key).or_default().extend(link.task_id);
        }
        Ok(out)
    }

    /// Commit at the last completed stage of the run.
    pub(crate) fn run_head(&self, run_id: &str) -> Result<Option<String>, WorkspaceError> {
        let state = self.read(|db| db.get_run_state(run_id))?;
        Ok(state.map(|s| s.head_sha).filter(|sha| !sha.is_empty()))
    }

    /// When the last stage of a completed run was completed.
    pub(crate) fn run_completed_at(&self, run_id: &str) -> Result<Option<i64>, WorkspaceError> {
        let Some(state) = self.read(|db| db.get_run_state(run_id))? else {
            return Ok(None);
        };
        let times: Option<Vec<i64>> = state
            .stages
            .iter()
            .map(|s| storage::time::parse_rfc3339(s.completed_at.as_deref()?))
            .collect();
        Ok(times.and_then(|t| t.into_iter().max()))
    }

    pub(crate) fn current_stage(&self, run_id: &str) -> Result<String, WorkspaceError> {
        let session = self.session(run_id)?;
        let stage = session.snapshot().current_stage_name().map(str::to_string);
        Ok(stage.unwrap_or_default())
    }

    /// The pipeline a run of `issue` gets: asked for, the issue's, the pack's
    /// default for the issue type.
    fn pipeline_for(
        &self,
        issue: &IssueRow,
        pack: &Pack,
        asked: &str,
    ) -> Result<String, WorkspaceError> {
        if !asked.is_empty() {
            return Ok(asked.to_string());
        }
        if let Some(name) = issue.pipeline.as_ref().filter(|p| !p.is_empty()) {
            return Ok(name.clone());
        }
        if let Some(name) = pack.manifest()?.default_pipelines.get(&issue.issue_type) {
            return Ok(name.clone());
        }
        issue_row_to_domain(issue)
            .resolved_pipeline()
            .map(str::to_string)
            .ok_or_else(|| WorkspaceError::InvalidState("no resolvable pipeline".into()))
    }

    pub fn start_run(
        &mut self,
        key: &str,
        spec_id: &str,
        pipeline: &str,
        worktree: Option<&WorktreeSpec>,
    ) -> Result<RunStartRow, WorkspaceError> {
        let issue = self.get_issue(key)?;
        if let Some(active) = self.active_run_id(key)? {
            return Err(WorkspaceError::InvalidState(format!(
                "active-run:{active}:complete or cancel the active run before starting another"
            )));
        }
        self.can_start(key)?;
        let lock_key = issue.product_id.clone();
        if !spec_id.is_empty() && spec_id != lock_key {
            return Err(WorkspaceError::InvalidState(format!(
                "product-lock:{}:{}:omit --spec/--product or pass the issue product",
                lock_key, spec_id
            )));
        }
        let resolved_spec = lock_key;
        let topic = crate::topics::of_issue(self, key)?.map(|t| t.id);
        let pack = packs::selected(&self.workspace, Some((key, topic.as_deref())))?;
        pack.require_dependencies(&self.workspace.root)?;
        let pipeline_name = self.pipeline_for(&issue, &pack, pipeline)?;
        if is_migration_slice_delivery(&pipeline_name)
            || crate::pipeline_taxonomy::is_feature_delivery(&pipeline_name)
        {
            let links = self.list_issue_tasks(key)?;
            crate::pipeline_gate::validate_slice_delivery_start(
                &self.workspace.root,
                &issue.product_id,
                &links,
            )?;
        }
        let (run_lock, pipeline_def) = load_pipeline_def(&self.workspace, &pack, &pipeline_name)?;
        pack.require_skills_of(&pipeline_def)?;
        let mut warnings = self.overlap_warnings(&issue)?;
        let reject = load_project_config(&self.workspace.root)
            .map(|c| c.workflow.scope_conflict == "reject")
            .unwrap_or(false);
        if reject && !warnings.is_empty() {
            return Err(WorkspaceError::InvalidState(format!(
                "scope-conflict:{key}:{}; finish or narrow the other run, or set workflow.scope_conflict: warn",
                warnings.join("; ")
            )));
        }
        if worktree.is_none() {
            warnings.extend(self.shared_checkout_warning(key)?);
        }
        let run_id = ulid::Ulid::generate().to_string();
        let place = worktree.map_or(self.workspace.root.clone(), |w| w.path.clone());
        let holds = crate::topics::hold(self, &place, key, &run_id, false)?;
        let workspace = self.workspace.clone();
        let spans = crate::telemetry_bridge::DeferredSpans::new(
            crate::telemetry_bridge::session_span_sink(&workspace.root, key),
        );
        let started = self.write(|tx| {
            // Re-checked under the write lock: two concurrent `issue start`
            // calls serialize here, so at most one run becomes active (I1).
            if let Some(active) = active_run(tx, key)? {
                return Err(WorkspaceError::InvalidState(format!(
                    "active-run:{active}:complete or cancel the active run before starting another"
                )));
            }
            let mut issue = tx
                .get_issue(key)?
                .ok_or_else(|| WorkspaceError::NotFound(key.into()))?;
            let mut session =
                PipelineSession::new_pending(&run_id, pipeline_def).with_span_sink(spans.clone());
            session.start().map_err(|e| {
                WorkspaceError::InvalidState(format!("pipeline start failed: {e:?}"))
            })?;
            let (base_sha, _) = crate::gate::head_commit(&workspace.root);
            // Before the run exists: there is no run without its lock.
            packs::lock_run(&workspace, &run_id, &run_lock)?;
            tx.insert_run(
                &RunRow {
                    run_id: run_id.clone(),
                    issue_key: key.to_string(),
                    pipeline_name,
                    spec_id: resolved_spec.clone(),
                    spec_locked: true,
                    base_sha: base_sha.unwrap_or_default(),
                    branch: worktree.map(|w| w.branch.clone()),
                    worktree_path: worktree.map(|w| w.path.display().to_string()),
                    created_at: storage::time::now_rfc3339(),
                },
                &initial_run_state(&session),
            )?;
            issue.status = "in_progress".into();
            issue.spec_id = resolved_spec;
            tx.put_issue(&issue)?;
            Ok(())
        });
        if let Err(e) = started {
            if holds {
                let _ = crate::topics::release(self, &run_id);
            }
            return Err(e);
        }
        spans.flush();
        Ok(RunStartRow {
            run_id,
            spec_locked: true,
            warnings,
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
    binary_provenance_for(&resolved.root, resolved.source)
}

pub fn binary_provenance_for(
    root: &Path,
    source: WorkspaceSource,
) -> Result<BinaryProvenance, WorkspaceError> {
    let exe = std::env::current_exe().map_err(|e| io_err(e.to_string()))?;
    let expected = root.join("target/debug/popsicle");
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
    let used_parent = root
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
        workspace_root: root.display().to_string(),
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

/// A tool of the selected pack, of the pack in the binary, or of the project.
fn resolve_tool_yaml(workspace: &Workspace, tool: &str) -> Result<PathBuf, WorkspaceError> {
    let not_found = || WorkspaceError::NotFound(format!("{tool} tool.yaml"));
    if !packs::is_plain_name(tool) {
        return Err(not_found());
    }
    let selected = packs::selected(workspace, None)?;
    let mut dirs = vec![selected.dir.join("tools")];
    if !selected.is_live() {
        dirs.push(packs::built_in(false)?.dir.join("tools"));
    }
    dirs.push(workspace.root.join(".popsicle/tools"));
    dirs.into_iter()
        .map(|d| d.join(tool).join("tool.yaml"))
        .find(|p| p.is_file())
        .ok_or_else(not_found)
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
    let tool_dir = tool_yaml.parent().unwrap_or(&workspace.root);
    let status = ProcessCommand::new("sh")
        .arg("-c")
        .arg(&rendered)
        .current_dir(&workspace.root)
        .env("POPSICLE_TOOL_DIR", tool_dir)
        .status()
        .map_err(|e| io_err(e.to_string()))?;
    Ok(status.code().unwrap_or(1))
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

/// Load a pipeline definition (used by CLI and the web UI).
/// Check names some pipeline gate references that the project neither binds
/// nor skips — every stage gated on one of them will fail.
pub fn unbound_checks(workspace: &Workspace) -> Vec<String> {
    let config = load_project_config(&workspace.root).unwrap_or_default();
    let Ok(pack) = packs::selected(workspace, None) else {
        return Vec::new();
    };
    let mut out: Vec<String> = list_pipeline_template_names(&workspace.root, &pack)
        .iter()
        .filter_map(|n| load_pipeline_def(workspace, &pack, n).ok())
        .map(|(_, p)| p)
        .flat_map(|p| p.check_names())
        .filter(|c| !config.checks.contains_key(c))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `{slice-name}` → `[TBD: slice-name]`; `{{…}}` is left alone (it already
/// counts as a placeholder).
/// An artifact's `lands_at` patterns for `product`.
fn landing_patterns(lands_at: &[String], product: &str) -> Vec<String> {
    lands_at
        .iter()
        .map(|p| p.replace("{product}", product))
        .collect()
}

/// How the stage's work is handed in.
fn delivery_steps(def: &skill_runtime::PipelineStageDef, run_id: &str) -> Vec<String> {
    let mut steps: Vec<String> = def
        .skill_names()
        .iter()
        .map(|skill| {
            format!(
                "`popsicle doc create {skill} --title \"…\" --run {run_id}`, fill the document it names, then `popsicle doc check <doc>`"
            )
        })
        .collect();
    steps.push(format!(
        "commit your changes with a line `run: {run_id}` in the message"
    ));
    steps.push(format!(
        "`popsicle pipeline stage complete {} --run {run_id}`",
        def.name
    ));
    steps
}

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

fn intent_tool_error(tool: &str, e: WorkspaceError) -> crate::CliError {
    match e {
        WorkspaceError::InvalidState(msg) => crate::CliError::actionable(
            "intent",
            tool,
            "install intent >= 0.3 and check `intent.version` in .popsicle/project.yaml",
            &msg,
        ),
        other => ws_err(other),
    }
}

/// The definition of a pipeline as it is now, and what a run of it locks.
fn load_pipeline_def(
    workspace: &Workspace,
    pack: &Pack,
    name: &str,
) -> Result<(packs::RunLock, PipelineDef), WorkspaceError> {
    let (source, yaml) = resolve_pipeline(&workspace.root, pack, name).ok_or_else(|| {
        WorkspaceError::NotFound(format!(
            "pipeline {name} (available: {})",
            list_pipeline_template_names(&workspace.root, pack).join(", ")
        ))
    })?;
    let def = PipelineDef::parse(&yaml, &source.describe())
        .map_err(|e| WorkspaceError::Io(e.to_string()))?;
    let lock = packs::RunLock {
        pack: pack.lock.clone(),
        pipeline: yaml,
        pipeline_in_pack: matches!(source, PipelineSource::Pack(_)),
    };
    Ok((lock, def))
}

/// One entry of the web inbox (`/v1/views/inbox`, ADR-041 D2).
#[derive(Debug, Clone, serde::Serialize)]
pub struct InboxItem {
    /// `approval` | `gate_failed` | `rebase_required` | `claim_expired`
    pub kind: String,
    pub issue_key: String,
    pub title: String,
    pub run_id: String,
    pub stage: String,
    pub detail: String,
}

/// A workspace state directory found under `$POPSICLE_HOME/workspaces/`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LocalWorkspaceEntry {
    pub workspace_id: String,
    pub name: String,
    pub roots: Vec<LocalRoot>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LocalRoot {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub exists: bool,
    pub last_opened_at: Option<u64>,
}

/// Every workspace on this machine (ADR-041 D4): each state directory with the
/// checkouts and worktrees from its `roots.json`, most recently opened first.
pub fn discover_workspaces() -> Result<Vec<LocalWorkspaceEntry>, WorkspaceError> {
    let base = storage::workspace_dir::popsicle_home()?.join("workspaces");
    let registry = crate::global_config::list_projects().unwrap_or_default();
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(&base) else {
        return Ok(out);
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let roots: Vec<RootEntry> = fs::read_to_string(dir.join(ROOTS_FILE))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let roots: Vec<LocalRoot> = roots
            .into_iter()
            .map(|r| {
                let reg = registry.projects.iter().find(|p| p.path == r.path);
                LocalRoot {
                    exists: Path::new(&r.path).join(".popsicle/project.yaml").is_file(),
                    last_opened_at: reg.and_then(|p| p.last_opened_at),
                    name: reg.map(|p| p.name.clone()).unwrap_or(r.name),
                    kind: r.kind,
                    path: r.path,
                }
            })
            .collect();
        let name = roots
            .iter()
            .find(|r| r.kind == "checkout" && r.exists)
            .or_else(|| roots.first())
            .map(|r| r.name.clone())
            .unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
        out.push(LocalWorkspaceEntry {
            workspace_id: entry.file_name().to_string_lossy().into_owned(),
            name,
            roots,
        });
    }
    let recent = |w: &LocalWorkspaceEntry| w.roots.iter().filter_map(|r| r.last_opened_at).max();
    out.sort_by(|a, b| recent(b).cmp(&recent(a)).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// Drop `roots.json` entries whose directory is gone (ADR-041 D4); the state
/// itself stays. Returns the removed paths.
pub fn prune_workspace_roots(workspace_id: &str) -> Result<Vec<String>, WorkspaceError> {
    if workspace_id.is_empty() || workspace_id.contains(['/', '\\', '.']) {
        return Err(WorkspaceError::InvalidState(format!(
            "invalid workspace id `{workspace_id}`"
        )));
    }
    let path = storage::workspace_dir::popsicle_home()?
        .join("workspaces")
        .join(workspace_id)
        .join(ROOTS_FILE);
    let roots: Vec<RootEntry> = fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or_else(|| WorkspaceError::NotFound(format!("workspace {workspace_id}")))?;
    let (gone, kept): (Vec<RootEntry>, Vec<RootEntry>) = roots
        .into_iter()
        .partition(|r| !Path::new(&r.path).join(".popsicle/project.yaml").is_file());
    if !gone.is_empty() {
        let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
        fs::write(&tmp, serde_json::to_string_pretty(&kept).map_err(io_err)?).map_err(io_err)?;
        fs::rename(&tmp, &path).map_err(io_err)?;
    }
    Ok(gone.into_iter().map(|r| r.path).collect())
}

/// Every check attempt the engine made during a run (passed or not), in order.
/// The run's base commit lives on the run row.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RunEvidence {
    pub run_id: String,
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
    fs::create_dir_all(workspace.runs_dir()).map_err(io_err)?;
    fs::write(evidence_path(workspace, &evidence.run_id), json).map_err(io_err)
}

/// Stage name of a topic's own evidence.
const JOINT_STAGE: &str = "joint";

/// What a stage completion records besides the status change.
struct StageCompletion {
    index: usize,
    head_sha: String,
    doc_ids: Vec<String>,
}

/// Persist `session`'s progress; `completed` marks the stage it just finished.
fn save_session(
    tx: &dyn StateWrite,
    session: &PipelineSession,
    completed: Option<StageCompletion>,
) -> Result<(), WorkspaceError> {
    let run_id = &session.run.id;
    let prev = tx.get_run_state(run_id)?;
    let prev_stage = |i: usize| prev.as_ref().and_then(|p| p.stages.get(i));
    let mut state = RunStateRow {
        run_status: run_status_to_str(session.run.status).into(),
        current_stage_index: session.run.current_stage_index,
        total_stages: session.run.total_stages,
        head_sha: prev
            .as_ref()
            .map(|p| p.head_sha.clone())
            .unwrap_or_default(),
        stages: session
            .stages
            .iter()
            .enumerate()
            .map(|(i, s)| StageRow {
                name: s.name.clone(),
                status: stage_status_to_str(s.status).into(),
                requires_approval: s.requires_approval,
                approved_at: s.approved_at,
                completed_at: prev_stage(i).and_then(|p| p.completed_at.clone()),
                head_sha: prev_stage(i).and_then(|p| p.head_sha.clone()),
                doc_ids: prev_stage(i).map(|p| p.doc_ids.clone()).unwrap_or_default(),
            })
            .collect(),
    };
    if let Some(c) = completed {
        if let Some(stage) = state.stages.get_mut(c.index) {
            stage.completed_at = Some(storage::time::now_rfc3339());
            stage.head_sha = Some(c.head_sha.clone());
            stage.doc_ids = c.doc_ids;
        }
        state.head_sha = c.head_sha;
    }
    if prev.is_some() {
        tx.put_run_state(run_id, &state)
    } else {
        Err(WorkspaceError::NotFound(format!("run {run_id}")))
    }
}

/// Initial state row for a freshly started session.
fn initial_run_state(session: &PipelineSession) -> RunStateRow {
    RunStateRow {
        run_status: run_status_to_str(session.run.status).into(),
        current_stage_index: session.run.current_stage_index,
        total_stages: session.run.total_stages,
        head_sha: String::new(),
        stages: session
            .stages
            .iter()
            .map(|s| StageRow {
                name: s.name.clone(),
                status: stage_status_to_str(s.status).into(),
                requires_approval: s.requires_approval,
                approved_at: s.approved_at,
                completed_at: None,
                head_sha: None,
                doc_ids: Vec::new(),
            })
            .collect(),
    }
}

/// `pipeline` with the stages a run without a lock was started with: the
/// ones added since are left out, along with what depends on them.
///
/// `cli-ux/pack#ContinueOldRun`.
fn as_started(
    mut pipeline: PipelineDef,
    run_id: &str,
    recorded: &[StageRow],
) -> Result<PipelineDef, WorkspaceError> {
    let mut stages = Vec::with_capacity(recorded.len());
    for row in recorded {
        let known = pipeline.stages.iter().position(|s| s.name == row.name);
        let Some(at) = known else {
            return Err(WorkspaceError::InvalidState(format!(
                "pipeline `{}` no longer has the stage `{}` that run `{run_id}` was started with",
                pipeline.name, row.name
            )));
        };
        stages.push(pipeline.stages.remove(at));
    }
    for stage in &mut stages {
        stage
            .depends_on
            .retain(|on| recorded.iter().any(|row| row.name == *on));
    }
    pipeline.stages = stages;
    Ok(pipeline)
}

pub(crate) fn load_session(
    db: &dyn StateRead,
    workspace: &Workspace,
    run_id: &str,
) -> Result<PipelineSession, WorkspaceError> {
    let not_found = || WorkspaceError::NotFound(format!("run {run_id}"));
    let run = db.get_run(run_id)?.ok_or_else(not_found)?;
    let state = db.get_run_state(run_id)?.ok_or_else(not_found)?;
    let pipeline = match packs::run_lock(workspace, run_id)? {
        Some(lock) => PipelineDef::parse(&lock.pipeline, &run.pipeline_name)
            .map_err(|e| WorkspaceError::Io(e.to_string()))?,
        None => {
            let pack = packs::selected(workspace, None)?;
            let now = load_pipeline_def(workspace, &pack, &run.pipeline_name)?.1;
            as_started(now, run_id, &state.stages)?
        }
    };
    let mut session = PipelineSession::new_pending(run_id, pipeline);
    if session.stages.len() != state.stages.len() {
        return Err(WorkspaceError::InvalidState(format!(
            "pipeline `{}` stage count changed since run `{run_id}` was created",
            run.pipeline_name
        )));
    }
    session.run.status = run_status_from_str(&state.run_status);
    session.run.current_stage_index = state.current_stage_index;
    session.run.total_stages = state.total_stages;
    for (stage, saved) in session.stages.iter_mut().zip(state.stages.iter()) {
        stage.status = stage_status_from_str(&saved.status);
        stage.requires_approval = saved.requires_approval;
        stage.approved_at = saved.approved_at;
    }
    Ok(session)
}

/// `blocked` | `ready` | `in_progress` | `completed` | `error`.
pub fn stage_status_name(s: StageStatus) -> &'static str {
    stage_status_to_str(s)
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

/// `<object>:<detail>` where `object` may be a URL (`http://host:port`).
fn split_object(rest: &str) -> (&str, &str) {
    let skip = ["https://", "http://"]
        .iter()
        .find(|p| rest.starts_with(*p))
        .map(|p| p.len())
        .unwrap_or(0);
    let after = &rest[skip..];
    // Inside a URL the authority may carry `:port`; the separator is the
    // first `:` after it.
    let authority_end = if skip > 0 {
        after.find('/').unwrap_or(after.len()).min(
            after
                .find(':')
                .map(|i| {
                    let digits = after[i + 1..]
                        .chars()
                        .take_while(|c| c.is_ascii_digit())
                        .count();
                    i + 1 + digits
                })
                .unwrap_or(after.len()),
        )
    } else {
        0
    };
    match after[authority_end..].find(':') {
        Some(i) => {
            let at = skip + authority_end + i;
            (&rest[..at], &rest[at + 1..])
        }
        None => (rest, ""),
    }
}

pub(crate) fn ws_err(e: storage::WorkspaceError) -> crate::CliError {
    let msg = e.to_string();
    // Team mode (ADR-042): `<kind>:<object>:<detail>`.
    for kind in [
        "team-unreachable",
        "team-auth",
        "team-schema",
        "team-busy",
        "team-import-required",
        "team-off",
        "sync-conflict",
    ] {
        if let Some(rest) = msg.strip_prefix(&format!("invalid state: {kind}:")) {
            let (object, detail) = split_object(rest);
            let next = match kind {
                "team-unreachable" => crate::team::unreachable_next(object),
                "team-busy" => "another machine is writing; rerun the command".to_string(),
                _ => detail.to_string(),
            };
            let message = match kind {
                "team-unreachable" => format!("team host {object} is unreachable: {detail}"),
                "sync-conflict" => format!("state files conflict: {object}"),
                _ => format!("{kind}: {object}"),
            };
            return crate::CliError::actionable(kind, object, next, message);
        }
    }
    if let Some(rest) = msg.strip_prefix("invalid state: check-pending:") {
        let mut parts = rest.splitn(3, ':');
        let (stage, run) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        return crate::CliError::actionable(
            "pending",
            stage,
            format!(
                "`popsicle queue wait <job>`, then `popsicle pipeline stage complete {stage} --run {run}`; or rerun it with --wait"
            ),
            format!(
                "background checks have no result yet: {}",
                parts.next().unwrap_or("")
            ),
        );
    }
    if let Some(rest) = msg.strip_prefix("invalid state: external-wait:") {
        let mut parts = rest.splitn(4, ':');
        let mut part = || parts.next().unwrap_or("");
        let (stage, run, check, why) = (part(), part(), part(), part());
        let target = if stage == JOINT_STAGE {
            "--topic"
        } else {
            "--run"
        };
        return crate::CliError::actionable(
            "pending",
            stage,
            format!("popsicle check delegate {check} {target} {run}"),
            format!("`{check}` is decided by a workflow and has no result that counts: {why}"),
        );
    }
    if let Some(message) = msg.strip_prefix("invalid state: decision:") {
        return crate::CliError::actionable(
            "decision",
            "decision",
            "popsicle decision list",
            message,
        );
    }
    if let Some(message) = msg.strip_prefix("invalid state: problem:") {
        return crate::CliError::actionable("problem", "--out", "popsicle guide commands", message);
    }
    if let Some(message) = msg.strip_prefix("invalid state: events:") {
        return crate::CliError::actionable("events", "--since", "popsicle events", message);
    }
    if let Some(message) = msg.strip_prefix("invalid state: external:") {
        return crate::CliError::actionable(
            "external",
            "check",
            "popsicle guide commands",
            message,
        );
    }
    if let Some(message) = msg.strip_prefix("invalid state: github:") {
        return crate::CliError::actionable("github", "gh", "gh auth status", message);
    }
    if let Some(message) = msg.strip_prefix("invalid state: product-map:") {
        return crate::CliError::actionable("intent", "product map", "popsicle doctor", message);
    }
    if let Some(rest) = msg.strip_prefix("invalid state: joint-wait:") {
        let mut parts = rest.splitn(3, ':');
        let (stage, topic) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        let missing = parts.next().unwrap_or("");
        return crate::CliError::actionable(
            "pending",
            stage,
            if missing.is_empty() {
                format!("popsicle topic verify {topic}")
            } else {
                "popsicle next".to_string()
            },
            if missing.is_empty() {
                format!("this issue is ready; all of {topic} is, so it can be verified once now")
            } else {
                format!("this issue is ready and waits for joint acceptance of {topic}; still to come: {missing}")
            },
        );
    }
    if let Some(message) = msg.strip_prefix("invalid state: topic:") {
        return crate::CliError::actionable("topic", "topic", "popsicle next", message);
    }
    if let Some(rest) = msg.strip_prefix("invalid state: directory:") {
        let (path, message) = rest.split_once(':').unwrap_or((rest, ""));
        return crate::CliError::actionable("directory", path, "popsicle next", message);
    }
    if let Some(message) = msg.strip_prefix("invalid state: pack:") {
        return crate::CliError::actionable("pack", "pack", "popsicle pack list", message);
    }
    if let Some(message) = msg.strip_prefix("invalid state: queue:") {
        return crate::CliError::actionable(
            "queue",
            "background check",
            "popsicle machine show",
            message,
        );
    }
    if let Some(message) = msg.strip_prefix("invalid state: spec-changes:") {
        return crate::CliError::actionable(
            "spec-changes",
            "requirements",
            "check the commits and `intent --version`; INTENT_BIN selects another intent-lang",
            message,
        );
    }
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
    /// The pack new runs use.
    pub pack: String,
}

/// Runtime workspace bootstrap (not IDD `project-init`): `.popsicle/`, the
/// pack, and `project.yaml` / `AGENTS.md` agent block.
fn init_next_step(
    outcome: &WorkspaceBootstrapOutcome,
    lang: crate::project_config::AgentLanguage,
) -> String {
    let hint = crate::i18n::init_issue_create_hint(lang);
    match lang {
        crate::project_config::AgentLanguage::ZhCn => {
            format!("{hint}（技能包 {}）", outcome.pack)
        }
        crate::project_config::AgentLanguage::En => format!("{hint} (pack {})", outcome.pack),
    }
}

pub fn bootstrap_workspace_at(root: &Path) -> Result<WorkspaceBootstrapOutcome, WorkspaceError> {
    let canon = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let created = !storage::workspace_dir::is_checkout_root(&canon);
    ensure_project_config(&canon)?;
    let workspace = Workspace::at(canon)?;
    workspace.ensure_layout()?;
    // A project that chose another pack still starts from a complete store.
    let pack = packs::selected(&workspace, None)?;
    let mut store =
        LocalWorkspace::open_at_workspace_with_source(workspace, WorkspaceSource::LazyBootstrap)?;
    store.init()?;
    Ok(WorkspaceBootstrapOutcome {
        created,
        pack: pack.lock.label(),
    })
}

impl WorkspaceDomain {
    pub fn open() -> Result<Self, crate::CliError> {
        Self::open_with(None)
    }

    /// Open the workspace; a command run with `POPSICLE_SESSION` also renews
    /// that session's heartbeat and claims (ADR-035).
    pub fn open_with(cli_project: Option<&str>) -> Result<Self, crate::CliError> {
        let mut store = LocalWorkspace::open_with(cli_project).map_err(ws_err)?;
        store.heartbeat().map_err(ws_err)?;
        Ok(Self { store })
    }

    /// Open for `popsicle init`: when no `.popsicle/` exists anywhere up the
    /// tree, bootstrap the current directory as a new workspace root.
    pub fn open_or_bootstrap() -> Result<Self, crate::CliError> {
        Self::open_or_bootstrap_with(None)
    }

    pub fn open_or_bootstrap_with(cli_project: Option<&str>) -> Result<Self, crate::CliError> {
        let resolved = resolve_init_root(cli_project).map_err(ws_err)?;
        ensure_project_config(&resolved.root).map_err(ws_err)?;
        LocalWorkspace::open_resolved(resolved)
            .map(|store| Self { store })
            .map_err(ws_err)
    }

    /// The underlying store (HTTP API reads that have no CLI command).
    pub fn store(&self) -> &LocalWorkspace {
        &self.store
    }

    pub fn store_mut(&mut self) -> &mut LocalWorkspace {
        &mut self.store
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

fn not_a_worktree(key: &str) -> crate::CliError {
    ws_err(WorkspaceError::Io(format!("{key} got no worktree")))
}

impl crate::CliDomain for WorkspaceDomain {
    fn after_command(&mut self) -> Result<(), crate::CliError> {
        self.store.team_push().map_err(ws_err)
    }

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
    fn init_workspace(&mut self, new_id: bool) -> Result<crate::InitResult, crate::CliError> {
        if new_id {
            crate::project_config::renew_workspace_id(&self.store.workspace.root)
                .map_err(ws_err)?;
        }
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
        linked_task_ids: &[&str],
        proposed_tasks: &[(String, Option<String>)],
        relations: &crate::IssueRelations,
    ) -> Result<crate::IssueCreateResult, crate::CliError> {
        let row = self
            .store
            .create_related_issue(
                issue_type,
                title,
                product_id,
                pipeline,
                priority,
                description,
                linked_task_ids,
                proposed_tasks,
                relations,
            )
            .map_err(ws_err)?;
        let overlaps = self.store.unrelated_overlaps(&row.key).map_err(ws_err)?;
        let agent_context = crate::project_config::agent_prompt_context(&self.store.workspace.root);
        Ok(crate::IssueCreateResult {
            key: row.key,
            product_id: row.product_id,
            pipeline: row.pipeline,
            agent_context,
            overlaps,
        })
    }

    fn list_issues(&self) -> Result<Vec<BTreeMap<String, String>>, crate::CliError> {
        let topics = crate::topics::list(&self.store).map_err(ws_err)?;
        let topic_of = |key: &str| {
            let mut open = topics.iter().filter(|t| !t.closed);
            let of = open.find(|t| t.member(key).is_some());
            of.map(|t| ("topic".to_string(), t.id.clone()))
        };
        self.store
            .list_issues()
            .map(|rows| {
                rows.into_iter()
                    .map(|issue| {
                        let topic = topic_of(&issue.key);
                        // Only an issue in progress can have one.
                        let active = (issue.status == "in_progress")
                            .then(|| self.store.active_run_id(&issue.key).ok().flatten())
                            .flatten()
                            .map(|run| ("active_run_id".to_string(), run));
                        let mut row: BTreeMap<String, String> = BTreeMap::from([
                            ("key".into(), issue.key),
                            ("type".into(), issue.issue_type),
                            ("priority".into(), issue.priority),
                            ("status".into(), issue.status),
                            ("title".into(), issue.title),
                            ("product".into(), issue.product_id),
                        ]);
                        row.extend(active);
                        row.extend(topic);
                        row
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
            (
                "scope".into(),
                serde_json::to_string(&issue.scope).unwrap_or_default(),
            ),
        ]);
        if let Some(p) = issue.pipeline {
            fields.insert("pipeline".into(), p);
        }
        let task_links = self.store.list_issue_tasks(key).map_err(ws_err)?;
        let tasks: Vec<serde_json::Value> = task_links
            .iter()
            .map(|l| {
                serde_json::json!({
                    "role": l.role,
                    "task_id": l.task_id,
                    "proposed_title": l.proposed_title,
                    "journey_stage": l.journey_stage,
                    "source": l.source,
                })
            })
            .collect();
        fields.insert("tasks".into(), serde_json::Value::from(tasks).to_string());
        let run_ids = self.store.run_ids_for_issue(key);
        let runs: Vec<serde_json::Value> = run_ids
            .iter()
            .map(|id| {
                let pack = packs::run_lock(&self.store.workspace, id).ok().flatten();
                serde_json::json!({
                    "id": id,
                    "pack": pack.map(|l| packs::describe(&l.pack)),
                })
            })
            .collect();
        fields.insert("runs".into(), serde_json::Value::from(runs).to_string());
        if let Some(active) = self.store.active_run_id(key).map_err(ws_err)? {
            fields.insert("active_run_id".into(), active);
        }
        if let Some(t) = crate::topics::of_issue(&self.store, key).map_err(ws_err)? {
            let topic = serde_json::json!({"id": t.id, "title": t.title, "branch": t.branch});
            fields.insert("topic".into(), topic.to_string());
        }
        let after = crate::topics::dependencies(&self.store, key).map_err(ws_err)?;
        if !after.is_empty() {
            fields.insert("depends_on".into(), serde_json::json!(after).to_string());
        }
        Ok(fields)
    }

    fn close_issue(
        &mut self,
        key: &str,
        no_run: Option<&str>,
    ) -> Result<BTreeMap<String, String>, crate::CliError> {
        let issue = self.store.close_issue(key, no_run).map_err(ws_err)?;
        let mut fields = BTreeMap::from([
            ("key".into(), issue.key.clone()),
            ("issue_status".into(), issue.status),
            ("title".into(), issue.title),
        ]);
        let worktrees: Vec<String> = self
            .store
            .read(|db| db.runs_for_issue(&issue.key))
            .map_err(ws_err)?
            .into_iter()
            .filter_map(|r| r.worktree_path)
            .filter(|p| Path::new(p).is_dir())
            .collect();
        if !worktrees.is_empty() {
            fields.insert(
                "worktree_cleanup".into(),
                worktrees
                    .iter()
                    .map(|p| format!("git worktree remove {p}"))
                    .collect::<Vec<_>>()
                    .join(" && "),
            );
        }
        Ok(fields)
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
        let in_topic = crate::topics::of_issue(&self.store, key).map_err(ws_err)?;
        let run = match in_topic {
            Some(_) => crate::topics::start(&mut self.store, key, pipeline, None),
            None => {
                let run = self.store.start_issue(key, spec_id, pipeline);
                run.map(|r| (r, None))
            }
        }
        .map_err(ws_err)?;
        let (run, place) = run;
        let agent_context = crate::project_config::agent_prompt_context(&self.store.workspace.root);
        Ok(crate::IssueStartResult {
            run_created: true,
            spec_locked: run.spec_locked,
            has_run_id: !run.run_id.is_empty(),
            run_id: run.run_id,
            agent_context,
            warnings: run.warnings.clone(),
            place: place.map(|p| (p.path.display().to_string(), p.branch)),
        })
    }

    fn edit_issue(
        &mut self,
        key: &str,
        edit: &crate::IssueEdit,
    ) -> Result<BTreeMap<String, String>, crate::CliError> {
        let issue = self.store.edit_issue(key, edit).map_err(ws_err)?;
        Ok(BTreeMap::from([
            ("key".into(), issue.key),
            ("title".into(), issue.title),
            ("priority".into(), issue.priority),
            ("description".into(), issue.description),
            (
                "scope".into(),
                serde_json::to_string(&issue.scope).unwrap_or_default(),
            ),
        ]))
    }

    fn read_step(
        &self,
        run_id: &str,
        skill: Option<&str>,
        doc: Option<&str>,
        section: Option<&str>,
    ) -> Result<String, crate::CliError> {
        self.store
            .read_step(run_id, skill, doc, section)
            .map_err(ws_err)
    }

    fn metrics_command(
        &self,
        action: &crate::metrics_cli::MetricsAction,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        crate::metrics_cli::run(&self.store, action).map_err(ws_err)
    }

    fn coordination_command(
        &mut self,
        action: &crate::coordination_cli::CoordinationAction,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        crate::coordination_cli::run(&mut self.store, action).map_err(ws_err)
    }

    fn product_traces(&self, product: &str) -> Result<crate::CommandResponse, crate::CliError> {
        let (root, state) = (&self.store.workspace.root, &self.store.workspace.state);
        let product =
            crate::workspace_readers::resolve_product_id(root, product).map_err(ws_err)?;
        let traces = crate::traces::of_product(root, state, &product).map_err(ws_err)?;
        Ok(crate::CommandResponse {
            status: "ok",
            next_step: None,
            fields: BTreeMap::from([("traces".into(), traces.to_string())]),
        })
    }

    fn check_command(
        &mut self,
        action: &crate::check_cli::CheckAction,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        crate::check_cli::run(&mut self.store, action).map_err(ws_err)
    }

    fn mainline(&mut self) -> Result<crate::CommandResponse, crate::CliError> {
        let host = crate::github::GitHub::open(&self.store.workspace.root).map_err(ws_err)?;
        let seen = crate::mainline::look(&host, &self.store).map_err(ws_err)?;
        Ok(crate::CommandResponse {
            status: "ok",
            next_step: None,
            fields: BTreeMap::from([("mainline".into(), seen.to_string())]),
        })
    }

    fn topic_command(
        &mut self,
        action: &crate::topic_cli::TopicAction,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        crate::topic_cli::run(&mut self.store, action).map_err(ws_err)
    }

    fn pack_command(
        &mut self,
        action: &packs::PackAction,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        if let packs::PackAction::Use {
            issue: Some(key), ..
        } = action
        {
            self.store.get_issue(key).map_err(ws_err)?;
        }
        if let packs::PackAction::Use {
            topic: Some(id), ..
        } = action
        {
            crate::topics::get(&self.store, id).map_err(ws_err)?;
        }
        packs::run(action, Some(&self.store.workspace)).map_err(ws_err)
    }

    fn product_map(
        &self,
        product: Option<&str>,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        let (root, state) = (&self.store.workspace.root, &self.store.workspace.state);
        let (key, value, next) = match product {
            Some(product) => {
                let product =
                    crate::workspace_readers::resolve_product_id(root, product).map_err(ws_err)?;
                let map = crate::product_map::map(root, state, &product).map_err(ws_err)?;
                ("map", map, format!("popsicle product changes {product}"))
            }
            None => {
                let all = crate::product_map::overview(root, state).map_err(ws_err)?;
                (
                    "products",
                    all.into(),
                    "popsicle product map <product>".into(),
                )
            }
        };
        Ok(crate::CommandResponse {
            status: "ok",
            next_step: Some(next),
            fields: BTreeMap::from([(key.into(), value.to_string())]),
        })
    }

    fn product_changes(
        &self,
        product: &str,
        base: Option<&str>,
        head: Option<&str>,
        run_id: Option<&str>,
        language: Option<&str>,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        let language = match language {
            None => self.project_language(),
            Some("en") => crate::project_config::AgentLanguage::En,
            Some("zh-cn") => crate::project_config::AgentLanguage::ZhCn,
            Some(other) => {
                return Err(crate::CliError::actionable(
                    "invalid-args",
                    "--lang",
                    "--lang en|zh-cn",
                    format!("unknown language `{other}`"),
                ))
            }
        };
        self.store
            .product_changes(product, base, head, run_id, language)
            .map_err(ws_err)
    }

    fn pin_product(
        &mut self,
        product: &str,
        sha: Option<&str>,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        let pin = self.store.pin_product(product, sha).map_err(ws_err)?;
        Ok(crate::CommandResponse {
            status: "ok",
            next_step: None,
            fields: BTreeMap::from([
                ("product".into(), pin.product_id),
                ("pinned_sha".into(), pin.pinned_sha),
                ("updated_at".into(), pin.updated_at),
            ]),
        })
    }

    fn start_issue_in_worktree(
        &mut self,
        key: &str,
        pipeline: &str,
        path: &str,
    ) -> Result<(crate::IssueStartResult, BTreeMap<String, String>), crate::CliError> {
        let (run, spec) =
            crate::topics::start(&mut self.store, key, pipeline, Some(path)).map_err(ws_err)?;
        let spec = spec.ok_or_else(|| not_a_worktree(key))?;
        let agent_context = crate::project_config::agent_prompt_context(&self.store.workspace.root);
        let fields = BTreeMap::from([
            ("worktree_path".into(), spec.path.display().to_string()),
            ("branch".into(), spec.branch),
        ]);
        Ok((
            crate::IssueStartResult {
                run_created: true,
                spec_locked: run.spec_locked,
                has_run_id: !run.run_id.is_empty(),
                run_id: run.run_id,
                agent_context,
                warnings: run.warnings.clone(),
                place: None,
            },
            fields,
        ))
    }

    fn session_command(
        &mut self,
        command: &crate::Command,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        use crate::Command;
        let store = &mut self.store;
        let (fields, next): (BTreeMap<String, String>, String) = match command {
            Command::SessionStart { label } => {
                let row = store.start_session(label).map_err(ws_err)?;
                (
                    BTreeMap::from([
                        ("session_id".into(), row.id.clone()),
                        ("label".into(), row.label),
                        ("owner".into(), row.owner),
                        ("host".into(), row.host),
                        ("started_at".into(), row.started_at),
                    ]),
                    format!("export POPSICLE_SESSION={}", row.id),
                )
            }
            Command::SessionList => {
                let (sessions, claims) = store.session_overview().map_err(ws_err)?;
                let mut fields = BTreeMap::from([("count".into(), sessions.len().to_string())]);
                for (i, s) in sessions.iter().enumerate() {
                    let held: Vec<String> = claims
                        .iter()
                        .filter(|c| c.session_id == s.id)
                        .map(|c| format!("{}:{}", c.run_id, c.stage))
                        .collect();
                    for (k, v) in [
                        ("id", s.id.clone()),
                        ("label", s.label.clone()),
                        ("owner", s.owner.clone()),
                        ("host", s.host.clone()),
                        ("last_seen_at", s.last_seen_at.clone()),
                        ("claims", held.join(",")),
                    ] {
                        fields.insert(format!("session_{i}_{k}"), v);
                    }
                }
                (
                    fields,
                    "popsicle pipeline claim --run <run_id> --stage <stage>".into(),
                )
            }
            Command::SessionEnd { session } => {
                let id = session.clone().or_else(current_session_id).ok_or_else(|| {
                    crate::CliError::actionable(
                        "invalid-args",
                        "session end",
                        "pass --session <id> or set POPSICLE_SESSION",
                        "no session to end",
                    )
                })?;
                store.end_session(&id).map_err(ws_err)?;
                (
                    BTreeMap::from([("ended".into(), id)]),
                    "unset POPSICLE_SESSION".into(),
                )
            }
            Command::StageClaim { run_id, stage } => {
                let claim = store.claim_stage(run_id, stage).map_err(ws_err)?;
                let notes = store.stage_notes(run_id, Some(stage), 5).map_err(ws_err)?;
                (
                    BTreeMap::from([
                        ("run_id".into(), claim.run_id),
                        ("stage".into(), claim.stage),
                        ("claimed_by".into(), claim.session_id),
                        ("lease_expires_at".into(), claim.expires_at),
                        ("notes".into(), notes_json(&notes)),
                    ]),
                    format!("popsicle pipeline next --run {run_id}"),
                )
            }
            Command::Context { product } => {
                let report = store.context_report(product.as_deref()).map_err(ws_err)?;
                (
                    BTreeMap::from([
                        ("markdown".into(), crate::progress::render_markdown(&report)),
                        (
                            "report".into(),
                            serde_json::to_string(&report).unwrap_or_default(),
                        ),
                    ]),
                    "popsicle issue list".into(),
                )
            }
            Command::RunNote { run_id, text } => {
                let note = store.add_run_note(run_id, text).map_err(ws_err)?;
                (
                    BTreeMap::from([
                        ("run_id".into(), note.run_id),
                        ("stage".into(), note.stage.unwrap_or_default()),
                        ("at".into(), note.at),
                    ]),
                    format!("popsicle pipeline next --run {run_id}"),
                )
            }
            Command::StageRelease { run_id, stage } => {
                store.release_stage(run_id, stage).map_err(ws_err)?;
                (
                    BTreeMap::from([
                        ("run_id".into(), run_id.clone()),
                        ("released".into(), stage.clone()),
                    ]),
                    format!("popsicle pipeline next --run {run_id}"),
                )
            }
            other => {
                return Err(crate::CliError::actionable(
                    "invalid-args",
                    "session",
                    "popsicle help",
                    format!("{other:?} is not a session command"),
                ))
            }
        };
        Ok(crate::CommandResponse {
            status: "ok",
            next_step: Some(next),
            fields,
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
                            (
                                "file_path".into(),
                                self.store
                                    .workspace
                                    .doc_path(&doc.file_path)
                                    .display()
                                    .to_string(),
                            ),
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
            (
                "file_path".into(),
                self.store
                    .workspace
                    .doc_path(&doc.file_path)
                    .display()
                    .to_string(),
            ),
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
        if let Some(run) = self.store.run_row(run_id).map_err(ws_err)? {
            fields.insert("base_sha".into(), run.base_sha);
        }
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
        no_reuse: bool,
        wait: bool,
    ) -> Result<crate::StageAdvanceResult, crate::CliError> {
        let (result, checks) = self
            .store
            .complete_stage_with(stage, run_id, confirm, no_reuse, wait)
            .map_err(ws_err)?;
        Ok(crate::StageAdvanceResult {
            previous_completed: true,
            downstream_ready: result.downstream_ready,
            status_reflects_state: true,
            current_stage: result.current_stage,
            reused_checks: checks
                .iter()
                .filter(|c| !c.reused_from.is_empty())
                .map(|c| format!("{}: {}", c.check, c.detail))
                .collect(),
            next: self.store.next_after_spec(run_id).map_err(ws_err)?,
        })
    }

    fn doctor(
        &self,
        _format: crate::OutputFormat,
    ) -> Result<crate::CommandResponse, crate::CliError> {
        let prov = binary_provenance_for(&self.store.workspace.root, self.store.workspace_source)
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
            ("storage_backend".into(), self.store.backend_description()),
            (
                "intent_cli".into(),
                match crate::intent_cli::require_intent(&self.store.workspace.root) {
                    Ok(bin) => crate::intent_cli::intent_version(&bin)
                        .map(|(v, _)| format!("{v} ({})", bin.display()))
                        .unwrap_or_default(),
                    Err(e) => format!("unusable: {e}"),
                },
            ),
            (
                "pipelines_ignored_local_copies".into(),
                packs::selected(&self.store.workspace, None)
                    .ok()
                    .and_then(|pack| {
                        let ignored = crate::intent_coder_resolve::ignored_local_pipelines(
                            &self.store.workspace.root,
                            &pack,
                        );
                        serde_json::to_string(&ignored).ok()
                    })
                    .unwrap_or_default(),
            ),
            (
                "checks_unbound".into(),
                serde_json::to_string(&unbound_checks(&self.store.workspace)).unwrap_or_default(),
            ),
            (
                "pack".into(),
                match packs::selected(&self.store.workspace, None) {
                    Ok(pack) => pack.lock.label(),
                    Err(e) => format!("unusable: {e}"),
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
        fields.insert("workspace_id".into(), self.store.workspace.workspace_id());
        fields.insert(
            "state_path".into(),
            self.store.workspace.state.display().to_string(),
        );
        let mut warnings = shared_id_warnings(&self.store.workspace);
        let forgotten = forget_missing_worktrees(&self.store.workspace).unwrap_or_default();
        if !forgotten.is_empty() {
            fields.insert("worktrees_forgotten".into(), forgotten.join(", "));
            // Deleted by hand (not `git worktree remove`): git still lists them.
            let listed = ProcessCommand::new("git")
                .args(["worktree", "list", "--porcelain"])
                .current_dir(&self.store.workspace.root)
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            let stale: Vec<&String> = forgotten
                .iter()
                .filter(|p| listed.lines().any(|l| l == format!("worktree {p}")))
                .collect();
            if !stale.is_empty() {
                warnings.push(format!(
                    "worktree-missing:{} deleted without `git worktree remove`; run `git worktree prune`",
                    stale.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
        }
        if !warnings.is_empty() {
            fields.insert("warnings".into(), warnings.join("; "));
        }
        let status = if trusted && warnings.is_empty() {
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
            let path = args.get("path").map(String::as_str).unwrap_or("products");
            let format = args.get("format").map(String::as_str).unwrap_or("json");
            let include_asis = matches!(
                args.get("include_asis").map(String::as_str),
                Some("true" | "1" | "yes")
            );
            let root = self.store.workspace.root.clone();
            let code = crate::intent_cli::validate(&root, path, format, include_asis)
                .map_err(|e| intent_tool_error(tool, e))?;
            return Ok(crate::ToolRunResult {
                exit_code: code,
                fields: BTreeMap::new(),
            });
        }
        let code = run_tool(&self.store.workspace, tool, args).map_err(|e| match e {
            WorkspaceError::NotFound(name) => crate::CliError::actionable(
                "not-found",
                tool,
                "use a pack that has it (`popsicle pack list`), or add .popsicle/tools/<name>/tool.yaml",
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

    fn admin_sync_project_config(&mut self) -> Result<crate::AdminResult, crate::CliError> {
        let root = &self.store.workspace.root;
        let config = load_project_config(root).map_err(ws_err)?;
        sync_agents_md(root, &config).map_err(ws_err)?;
        let details = BTreeMap::from([
            ("synced".into(), "true".into()),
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

    fn admin_checkpoint(&mut self, workspace: &str) -> Result<crate::AdminResult, crate::CliError> {
        let target = if workspace.is_empty() {
            self.store.workspace.clone()
        } else {
            let root = fs::canonicalize(workspace).unwrap_or_else(|_| PathBuf::from(workspace));
            Workspace::at(root).map_err(ws_err)?
        };
        let db = target.db_path();
        if db.is_file() {
            SqliteStateDb::open(&db)
                .map_err(ws_err)?
                .checkpoint()
                .map_err(ws_err)?;
        }
        Ok(crate::AdminResult {
            under_admin_tree: true,
            explicit_workspace: !workspace.is_empty(),
            workspace: target.root.display().to_string(),
            details: BTreeMap::from([
                ("state_dir".into(), target.state.display().to_string()),
                ("checkpointed".into(), db.is_file().to_string()),
            ]),
        })
    }
}
