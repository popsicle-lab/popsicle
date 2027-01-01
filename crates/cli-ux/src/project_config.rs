//! Per-workspace agent preferences at `.popsicle/project.yaml`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use storage::WorkspaceError;

pub const PROJECT_CONFIG_FILE: &str = "project.yaml";
const AGENTS_MD: &str = "AGENTS.md";
const MARKER_START: &str = "<!-- popsicle:project-config:start -->";
const MARKER_END: &str = "<!-- popsicle:project-config:end -->";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentLanguage {
    #[serde(alias = "zh-CN", alias = "zh_CN", alias = "chinese")]
    ZhCn,
    #[serde(alias = "en-US", alias = "english")]
    En,
}

impl AgentLanguage {
    pub fn as_str(self) -> &'static str {
        self.label_code()
    }

    fn label_code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::En => "English",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh_cn" | "chinese" => Self::ZhCn,
            _ => Self::En,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConfig {
    #[serde(default = "default_language")]
    pub language: AgentLanguage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathConfig {
    #[serde(default = "default_products_dir")]
    pub products_dir: String,
    /// Default product for new issues (`products/<name>/`).
    #[serde(default)]
    pub default_product: String,
}

/// Workflow persona: adjusts default pipelines and UI emphasis (not RBAC).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkflowProfile {
    /// Daily bugfix / incremental delivery on existing spec.
    #[default]
    DailyDev,
    /// Large migration: spec chain before implement.
    Migration,
    /// PM / spec authoring; de-emphasize implement stages.
    PmSpecOnly,
    /// End-to-end OPC with delegated approvals.
    OpcFull,
}

impl WorkflowProfile {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DailyDev => "daily-dev",
            Self::Migration => "migration",
            Self::PmSpecOnly => "pm-spec-only",
            Self::OpcFull => "opc-full",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "migration" | "migrate" => Self::Migration,
            "pm" | "pm-spec-only" | "pm_spec_only" | "product-manager" => Self::PmSpecOnly,
            "opc" | "opc-full" | "opc_full" | "full" => Self::OpcFull,
            _ => Self::DailyDev,
        }
    }

    pub fn label(self, lang: AgentLanguage) -> &'static str {
        match (self, lang) {
            (Self::DailyDev, AgentLanguage::ZhCn) => "日常开发",
            (Self::Migration, AgentLanguage::ZhCn) => "大型迁移",
            (Self::PmSpecOnly, AgentLanguage::ZhCn) => "产品经理 / Spec",
            (Self::OpcFull, AgentLanguage::ZhCn) => "OPC 全流程",
            (Self::DailyDev, AgentLanguage::En) => "Daily development",
            (Self::Migration, AgentLanguage::En) => "Large migration",
            (Self::PmSpecOnly, AgentLanguage::En) => "PM / spec authoring",
            (Self::OpcFull, AgentLanguage::En) => "OPC full pipeline",
        }
    }

    /// Default pipeline for `issue create` given issue type (ADR-029 taxonomy).
    pub fn default_pipeline(self, issue_type: &str) -> &'static str {
        if issue_type == "bug" {
            return "fix-regression";
        }
        match self {
            Self::DailyDev => match issue_type {
                "technical" => "feature-delivery",
                "product" => "product-greenfield-spec",
                _ => "arch-decision",
            },
            Self::Migration => match issue_type {
                "technical" => "migration-slice-spec",
                "product" => "product-greenfield-spec",
                _ => "arch-decision",
            },
            Self::PmSpecOnly => match issue_type {
                "technical" => "feature-spec",
                "product" => "product-greenfield-spec",
                _ => "feature-spec",
            },
            Self::OpcFull => "product-greenfield-spec",
        }
    }

    pub fn suggested_approval_mode(self) -> ApprovalMode {
        match self {
            Self::DailyDev => ApprovalMode::DelegateDangerous,
            Self::Migration | Self::PmSpecOnly => ApprovalMode::Manual,
            Self::OpcFull => ApprovalMode::Auto,
        }
    }
}

/// Pipeline stage completion policy for `requires_approval` gates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApprovalMode {
    /// Every `requires_approval` stage needs explicit human `--confirm` (default).
    #[serde(alias = "required")]
    #[default]
    Manual,
    /// Agent may complete all stages; `--confirm` is implied when needed.
    #[serde(alias = "automatic", alias = "full")]
    Auto,
    /// Non-dangerous `requires_approval` stages may be delegated; dangerous ones still need human confirm.
    #[serde(alias = "delegate", alias = "dangerous-only")]
    DelegateDangerous,
}

impl ApprovalMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Auto => "auto",
            Self::DelegateDangerous => "delegate-dangerous",
        }
    }

    pub fn label_zh(self) -> &'static str {
        self.label(AgentLanguage::ZhCn)
    }

    pub fn label(self, lang: AgentLanguage) -> &'static str {
        match (self, lang) {
            (Self::Manual, AgentLanguage::ZhCn) => "必须人工审批",
            (Self::Auto, AgentLanguage::ZhCn) => "全自动",
            (Self::DelegateDangerous, AgentLanguage::ZhCn) => "危险操作需审批（其余代批）",
            (Self::Manual, AgentLanguage::En) => "Manual approval required",
            (Self::Auto, AgentLanguage::En) => "Fully automatic",
            (Self::DelegateDangerous, AgentLanguage::En) => {
                "Dangerous stages need approval (delegate others)"
            }
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "automatic" | "full" => Self::Auto,
            "delegate" | "delegate-dangerous" | "delegate_dangerous" | "dangerous-only"
            | "dangerous_only" => Self::DelegateDangerous,
            _ => Self::Manual,
        }
    }
}

/// Stages that remain human-gated under [`ApprovalMode::DelegateDangerous`].
pub const DANGEROUS_STAGES: &[&str] = &["cutover", "living-docs"];

pub fn is_dangerous_stage(stage: &str) -> bool {
    DANGEROUS_STAGES.contains(&stage)
}

/// Whether CLI/UI must collect explicit `--confirm` before completing this stage.
pub fn stage_needs_explicit_confirm(
    mode: ApprovalMode,
    stage: &str,
    requires_approval: bool,
) -> bool {
    if !requires_approval {
        return false;
    }
    match mode {
        ApprovalMode::Manual => true,
        ApprovalMode::Auto => false,
        ApprovalMode::DelegateDangerous => is_dangerous_stage(stage),
    }
}

/// What makes work delivered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DeliveryPolicy {
    /// Pushed, and its pull request merged.
    #[default]
    PullRequest,
    /// Every commit is on a remote.
    Push,
    /// Committed.
    Local,
}

impl DeliveryPolicy {
    pub fn asks_push(self) -> bool {
        self != Self::Local
    }

    pub fn asks_pull(self) -> bool {
        self == Self::PullRequest
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowConfig {
    #[serde(default)]
    pub profile: WorkflowProfile,
    #[serde(default = "default_true")]
    pub sync_agents_md: bool,
    #[serde(default = "default_true")]
    pub inject_on_run: bool,
    #[serde(default)]
    pub approval_mode: ApprovalMode,
    /// Bundled pipelines this project deliberately overrides with its own
    /// copy in `.popsicle/pipelines/`. A copy there that is not listed is
    /// ignored (and reported by `doctor`), so upgrading the module always
    /// takes effect.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pipeline_overrides: Vec<String>,
    /// Stage claim lease in minutes (ADR-035); renewed by every command the
    /// claiming session runs.
    #[serde(default = "default_claim_ttl_minutes")]
    pub claim_ttl_minutes: u32,
    /// `issue start` when its tasks or write scope overlap another active run
    /// (ADR-036): `warn` (default) or `reject`.
    #[serde(default = "default_scope_conflict")]
    pub scope_conflict: String,
    /// Changes to these paths (globs) are verified on their own before the
    /// topic is: protocols, database schemas, security decisions (PDR-023).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verify_alone: Vec<String>,
    /// How work leaves this project (PDR-032); without it a project with a
    /// remote repository delivers by pull request, one without by commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<DeliveryPolicy>,
    /// `topic close` only after the pull request is merged.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub close_after_merge: bool,
    /// A delivery needs an approval by somebody who wrote none of it, as the
    /// hosting service has it (PDR-026).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub independent_review: bool,
}

fn default_scope_conflict() -> String {
    "warn".into()
}

fn default_claim_ttl_minutes() -> u32 {
    30
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// How a named check (`gate: - check: <name>`) runs in this project.
///
/// ```yaml
/// checks:
///   unit:   {run: "dagger call unit"}
///   accept:
///     run: "dagger call accept --product {product} --out {evidence_dir}"
///     evidence: "{evidence_dir}/acceptance-report.json"
///     assert: {field: gate.verdict, op: "!=", value: fail}
///     reuse: same-commit
///     scope: "tools/affected-products {base_sha}"
///     environment: "uname -sm && rustc --version"
///     resources: {slots: 3, tools: [docker], exclusive: [cargo-target]}
///   e2e:    {skip: "no e2e environment on this machine"}
/// ```
///
/// Placeholders: `{run_id}`, `{product}`, `{stage}`, `{base_sha}`,
/// `{evidence_dir}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CheckBinding {
    /// Shell command run in the workspace root; the check fails unless it exits 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// File the command must produce; its digest goes into the run record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
    /// A field of the evidence file (JSON or YAML) that must satisfy `op value`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assert: Option<CheckAssert>,
    /// The project deliberately does not run this check; the reason is recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip: Option<String>,
    /// Take over an earlier passed result instead of running (PDR-015). Off by
    /// default: a check that depends on something outside the repository can
    /// turn out differently on the same commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse: Option<ReusePolicy>,
    /// Quick command printing the units this run verifies, one per line; a
    /// result is reused only when every unit has passed on the same commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// Quick command printing what the result depends on besides the commit
    /// (tool versions, platform). A result is reused only where it prints the
    /// same; without it, only on the machine that executed the check (PDR-017).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// What it needs from a machine and how much of it (PDR-019).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resources: Option<storage::resources::Needs>,
    /// What to do when clauses that earlier runs verified are not shown to
    /// hold any more (PDR-022): `report` (default) or `no-loss`.
    #[serde(default, skip_serializing_if = "is_default")]
    pub coverage: crate::quality::CoveragePolicy,
    /// Run once for a topic instead of for each of its issues (PDR-023);
    /// default: only `accept`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<bool>,
    /// A GitHub workflow whose results count for this check (PDR-025); none
    /// does without this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external: Option<crate::external::ExternalSource>,
    /// Run it from the local queue instead of inside `stage complete`
    /// (PDR-020).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background: bool,
    /// Background only: end the check after this long.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_minutes: Option<u32>,
    /// Background only: further attempts after environment failures and
    /// interruptions (default 1). A check that says no is never retried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<u32>,
    /// Background only: command that has to succeed first; when it does not,
    /// the machine is at fault, not the code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preflight: Option<String>,
}

/// When an earlier result of a check still holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReusePolicy {
    SameCommit,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckAssert {
    pub field: String,
    pub op: String,
    pub value: serde_yaml::Value,
}

/// Paths a pipeline boundary forbids, in addition to the defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoundaryConfig {
    /// Extra globs delivery runs may not change.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivery_forbid: Vec<String>,
    /// Extra globs spec runs may not change (e.g. acceptance wiring code).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spec_forbid: Vec<String>,
}

/// The requirements toolchain this project expects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct IntentConfig {
    /// Minimum `intent` CLI version (`major.minor[.patch]`), checked by `doctor` and
    /// `intent-validate`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Products whose requirements are checked with `--strict` and whose
    /// acceptance gate is strict.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strict_products: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    /// Names the state directory `$POPSICLE_HOME/workspaces/<workspace_id>/`
    /// (ADR-034). Generated by `popsicle init`; every checkout of the
    /// repository shares it.
    #[serde(default)]
    pub workspace_id: String,
    #[serde(default)]
    pub agent: AgentConfig,
    #[serde(default)]
    pub paths: PathConfig,
    #[serde(default)]
    pub workflow: WorkflowConfig,
    #[serde(default, skip_serializing_if = "is_default_intent")]
    pub intent: IntentConfig,
    #[serde(default, skip_serializing_if = "is_default_boundaries")]
    pub boundaries: BoundaryConfig,
    /// Named checks referenced by pipeline gates.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub checks: BTreeMap<String, CheckBinding>,
}

fn is_default_boundaries(c: &BoundaryConfig) -> bool {
    *c == BoundaryConfig::default()
}

fn is_default_intent(c: &IntentConfig) -> bool {
    *c == IntentConfig::default()
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            version: 1,
            workspace_id: String::new(),
            agent: AgentConfig::default(),
            paths: PathConfig::default(),
            workflow: WorkflowConfig::default(),
            intent: IntentConfig::default(),
            boundaries: BoundaryConfig::default(),
            checks: BTreeMap::new(),
        }
    }
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            language: detect_default_language(),
        }
    }
}

impl Default for PathConfig {
    fn default() -> Self {
        Self {
            products_dir: default_products_dir(),
            default_product: String::new(),
        }
    }
}

impl Default for WorkflowConfig {
    fn default() -> Self {
        Self {
            profile: WorkflowProfile::default(),
            sync_agents_md: true,
            inject_on_run: true,
            approval_mode: ApprovalMode::default(),
            pipeline_overrides: Vec::new(),
            claim_ttl_minutes: default_claim_ttl_minutes(),
            scope_conflict: default_scope_conflict(),
            verify_alone: Vec::new(),
            delivery: None,
            close_after_merge: false,
            independent_review: false,
        }
    }
}

/// Resolve default pipeline map for issue-create UI / CLI hints.
pub fn default_pipelines_by_type(profile: WorkflowProfile) -> BTreeMap<String, String> {
    ["product", "technical", "bug", "idea"]
        .into_iter()
        .map(|t| (t.to_string(), profile.default_pipeline(t).to_string()))
        .collect()
}

fn default_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

fn default_products_dir() -> String {
    "products".into()
}

fn default_language() -> AgentLanguage {
    detect_default_language()
}

pub fn detect_default_language() -> AgentLanguage {
    let lang = std::env::var("LANG").unwrap_or_default();
    if lang.to_ascii_lowercase().starts_with("zh") {
        AgentLanguage::ZhCn
    } else {
        AgentLanguage::En
    }
}

pub fn products_dir_path(workspace_root: &Path) -> PathBuf {
    let rel = load_project_config(workspace_root)
        .map(|c| c.paths.products_dir)
        .unwrap_or_else(|_| default_products_dir());
    workspace_root.join(rel)
}

pub fn project_config_path(workspace_root: &Path) -> PathBuf {
    workspace_root.join(".popsicle").join(PROJECT_CONFIG_FILE)
}

pub fn load_project_config(workspace_root: &Path) -> Result<ProjectConfig, WorkspaceError> {
    let path = project_config_path(workspace_root);
    if !path.is_file() {
        return Ok(ProjectConfig::default());
    }
    let content = fs::read_to_string(&path).map_err(io_err)?;
    serde_yaml::from_str(&content)
        .map_err(|e| WorkspaceError::InvalidState(format!("invalid project config: {e}")))
}

pub fn save_project_config(
    workspace_root: &Path,
    config: &ProjectConfig,
) -> Result<(), WorkspaceError> {
    let path = project_config_path(workspace_root);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    let content = serde_yaml::to_string(config).map_err(|e| io_err(e.to_string()))?;
    fs::write(&path, content).map_err(io_err)
}

/// Write default `project.yaml` when missing (or give it a `workspace_id`);
/// optionally sync `AGENTS.md`.
pub fn ensure_project_config(workspace_root: &Path) -> Result<ProjectConfig, WorkspaceError> {
    let path = project_config_path(workspace_root);
    let mut config = if path.is_file() {
        load_project_config(workspace_root)?
    } else {
        ProjectConfig::default()
    };
    if !path.is_file() || config.workspace_id.is_empty() {
        if config.workspace_id.is_empty() {
            config.workspace_id = new_workspace_id();
        }
        save_project_config(workspace_root, &config)?;
    }
    if config.workflow.sync_agents_md {
        sync_agents_md(workspace_root, &config)?;
    }
    Ok(config)
}

/// A fresh `workspace_id` (ULID).
pub fn new_workspace_id() -> String {
    ulid::Ulid::generate().to_string()
}

/// Give the checkout a new `workspace_id` (`popsicle init --new-id`), for a
/// project created by copying another one.
pub fn renew_workspace_id(workspace_root: &Path) -> Result<ProjectConfig, WorkspaceError> {
    let mut config = load_project_config(workspace_root)?;
    config.workspace_id = new_workspace_id();
    save_project_config(workspace_root, &config)?;
    Ok(config)
}

/// Remind agents to match project language when filling `--title` / `--description`.
pub fn authoring_language_guidance(lang: AgentLanguage) -> &'static str {
    match lang {
        AgentLanguage::ZhCn => {
            "创建或更新 Issue / 文档时，`--title` 与 `--description` 使用简体中文（除非用户明确要求英文）。"
        }
        AgentLanguage::En => {
            "When creating issues or docs, write `--title` and `--description` in English unless the user asks otherwise."
        }
    }
}

pub fn approval_mode_guidance(mode: ApprovalMode, lang: AgentLanguage) -> &'static str {
    match (mode, lang) {
        (ApprovalMode::Manual, AgentLanguage::En) => {
            "STOP after each stage; wait for the user before `pipeline stage complete`. \
             `requires_approval` stages need human `--confirm`."
        }
        (ApprovalMode::Auto, AgentLanguage::En) => {
            "After `doc check` passes, you may run `pipeline stage complete` without waiting; \
             `--confirm` is implied for `requires_approval` stages. \
             Completing a stage is all you approve: never answer a pause point or give a confirmation for the user."
        }
        (ApprovalMode::DelegateDangerous, AgentLanguage::En) => {
            "You may auto-complete non-dangerous `requires_approval` stages. \
             Dangerous stages (`cutover`, `living-docs`) still need explicit human `--confirm`. \
             Completing a stage is all you approve: never answer a pause point or give a confirmation for the user."
        }
        (ApprovalMode::Manual, AgentLanguage::ZhCn) => {
            "每完成一个 stage 的文档后暂停，向用户汇报并等待确认后再执行 `pipeline stage complete`；\
             带 `requires_approval` 的阶段必须由用户亲自 `--confirm`。"
        }
        (ApprovalMode::Auto, AgentLanguage::ZhCn) => {
            "文档通过 `doc check` 后可直接 `pipeline stage complete`；\
             `requires_approval` 阶段由系统自动代批（无需 `--confirm`）。\
             代批只针对阶段完成，不代替用户回答暂停点或给出确认。"
        }
        (ApprovalMode::DelegateDangerous, AgentLanguage::ZhCn) => {
            "非危险 `requires_approval` 阶段可由 agent 代批完成；\
             危险阶段（`cutover`、`living-docs`）仍需用户显式 `--confirm`。\
             代批只针对阶段完成，不代替用户回答暂停点或给出确认。"
        }
    }
}

/// Inject into CLI JSON / artifact frontmatter when `workflow.inject_on_run` is enabled.
pub fn agent_prompt_context(workspace_root: &Path) -> String {
    let Some(config) = load_project_config(workspace_root)
        .ok()
        .filter(|c| c.workflow.inject_on_run)
    else {
        return String::new();
    };
    let mut out = prompt_context_block(&config);
    out.push_str(&crate::project_context::project_context_injection_block(
        workspace_root,
        crate::project_context::DEFAULT_INJECTION_MAX_BYTES,
    ));
    out
}

pub fn prompt_context_block(config: &ProjectConfig) -> String {
    let lang = config.agent.language;
    let mode = config.workflow.approval_mode;
    let product_line = if config.paths.default_product.is_empty() {
        String::new()
    } else {
        match lang {
            AgentLanguage::ZhCn => {
                format!("\n- 默认产品：`{}`", config.paths.default_product)
            }
            AgentLanguage::En => {
                format!("\n- Default product: `{}`", config.paths.default_product)
            }
        }
    };
    let authoring = authoring_language_guidance(lang);
    match lang {
        AgentLanguage::ZhCn => format!(
            "[Project preferences]\n- 界面 / Agent 语言：{}\n- 产品目录：`{}/`\n- ADR：`{}/<product>/decisions/adr/`\n- PDR：`{}/<product>/decisions/pdr/`\n- Pipeline 审批：{}（{}）{product_line}\n- {}\n- {}",
            lang.label(),
            config.paths.products_dir,
            config.paths.products_dir,
            config.paths.products_dir,
            mode.as_str(),
            mode.label(lang),
            authoring,
            approval_mode_guidance(mode, lang),
        ),
        AgentLanguage::En => format!(
            "[Project preferences]\n- UI / agent language: {}\n- Products directory: `{}/`\n- ADRs: `{}/<product>/decisions/adr/`\n- PDRs: `{}/<product>/decisions/pdr/`\n- Pipeline approval: {} ({}){product_line}\n- {}\n- {}",
            lang.label(),
            config.paths.products_dir,
            config.paths.products_dir,
            config.paths.products_dir,
            mode.as_str(),
            mode.label(lang),
            authoring,
            approval_mode_guidance(mode, lang),
        ),
    }
}

pub fn agents_md_section(config: &ProjectConfig) -> String {
    let lang = config.agent.language;
    let product_line = if config.paths.default_product.is_empty() {
        String::new()
    } else {
        match lang {
            AgentLanguage::ZhCn => {
                format!("\n- **默认产品**：`{}`", config.paths.default_product)
            }
            AgentLanguage::En => {
                format!(
                    "\n- **Default product**: `{}`",
                    config.paths.default_product
                )
            }
        }
    };
    let mode = config.workflow.approval_mode;
    let authoring = authoring_language_guidance(lang);
    match lang {
        AgentLanguage::ZhCn => format!(
            "{MARKER_START}\n## 本项目偏好\n\n- **界面 / Agent 语言**：{}\n- **产品文档目录**：`{}/`\n- **决策记录**：`{}/<product>/decisions/{{adr,pdr}}/`{product_line}\n- **Pipeline 审批模式**：`{}`（{}）\n- **Issue / 文档文案**：{}\n\n### 阶段完成策略\n\n{}\n{MARKER_END}",
            lang.label(),
            config.paths.products_dir,
            config.paths.products_dir,
            mode.as_str(),
            mode.label(lang),
            authoring,
            approval_mode_guidance(mode, lang),
        ),
        AgentLanguage::En => format!(
            "{MARKER_START}\n## Project preferences\n\n- **UI / agent language**: {}\n- **Products directory**: `{}/`\n- **Decisions**: `{}/<product>/decisions/{{adr,pdr}}/`{product_line}\n- **Pipeline approval**: `{}` ({})\n- **Issue / doc copy**: {}\n\n### Stage completion\n\n{}\n{MARKER_END}",
            lang.label(),
            config.paths.products_dir,
            config.paths.products_dir,
            mode.as_str(),
            mode.label(lang),
            authoring,
            approval_mode_guidance(mode, lang),
        ),
    }
}

const AGENTS_START: &str = "<!-- popsicle:agents:start -->";
const AGENTS_END: &str = "<!-- popsicle:agents:end -->";

/// The managed AGENTS.md block (PDR-010): the workspace's live
/// `intent-coder/templates/AGENTS.md` when present (popsicle's own repo), else
/// the template embedded in the binary.
fn agents_md_template(workspace_root: &Path) -> String {
    fs::read_to_string(workspace_root.join("intent-coder/templates/AGENTS.md"))
        .ok()
        .or_else(|| crate::intent_coder_bundle::embedded_agents_md_template().map(str::to_string))
        .map(|t| t.trim().to_string())
        .unwrap_or_else(|| format!("{AGENTS_START}\n# Agent Instructions\n{AGENTS_END}"))
}

/// Write the managed block and the project-preference block into `AGENTS.md`
/// (AgentsMdManagedRegionSynced): both are replaced wholesale, everything
/// outside them is kept. A file without the managed block gets it at the top.
pub fn sync_agents_md(workspace_root: &Path, config: &ProjectConfig) -> Result<(), WorkspaceError> {
    let agents_path = workspace_root.join(AGENTS_MD);
    let existing = if agents_path.is_file() {
        fs::read_to_string(&agents_path).map_err(io_err)?
    } else {
        String::new()
    };
    let managed = agents_md_template(workspace_root);
    let with_managed = if existing.contains(AGENTS_START) && existing.contains(AGENTS_END) {
        upsert_marked_block(&existing, AGENTS_START, AGENTS_END, &managed)
    } else if existing.trim().is_empty() {
        format!("{managed}\n")
    } else {
        format!("{managed}\n\n{}", existing.trim_start())
    };
    let section = agents_md_section(config);
    let content = if with_managed.contains(MARKER_START) && with_managed.contains(MARKER_END) {
        upsert_marked_section(&with_managed, &section)
    } else {
        // Preferences go right after the managed block.
        let end = with_managed
            .find(AGENTS_END)
            .map(|i| i + AGENTS_END.len())
            .unwrap_or(0);
        format!(
            "{}\n\n{section}\n\n{}",
            &with_managed[..end],
            with_managed[end..].trim_start_matches('\n').trim_end()
        )
        .trim_end()
        .to_string()
            + "\n"
    };
    fs::write(&agents_path, content).map_err(io_err)
}

fn upsert_marked_section(existing: &str, section: &str) -> String {
    upsert_marked_block(existing, MARKER_START, MARKER_END, section)
}

fn upsert_marked_block(existing: &str, start: &str, end: &str, section: &str) -> String {
    if let (Some(start_idx), Some(end_idx)) = (existing.find(start), existing.find(end)) {
        let before = &existing[..start_idx];
        let after = &existing[end_idx + end.len()..];
        let mut out = String::new();
        out.push_str(before.trim_end());
        if !before.trim().is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(section);
        out.push_str(after);
        out
    } else if existing.trim().is_empty() {
        format!("{section}\n")
    } else {
        format!("{}\n\n{section}\n", existing.trim_end())
    }
}

fn io_err(e: impl ToString) -> WorkspaceError {
    WorkspaceError::Io(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_replaces_existing_marker_block() {
        let existing = "preamble\n\n<!-- popsicle:project-config:start -->\nold\n<!-- popsicle:project-config:end -->\nfooter";
        let section =
            "<!-- popsicle:project-config:start -->\nnew\n<!-- popsicle:project-config:end -->";
        let out = upsert_marked_section(existing, section);
        assert!(out.contains("preamble"));
        assert!(out.contains("new"));
        assert!(!out.contains("old"));
    }

    #[test]
    fn roundtrip_yaml() {
        let cfg = ProjectConfig::default();
        let yaml = serde_yaml::to_string(&cfg).unwrap();
        let parsed: ProjectConfig = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(parsed.version, 1);
        assert_eq!(parsed.paths.products_dir, "products");
        assert_eq!(parsed.workflow.approval_mode, ApprovalMode::Manual);
    }

    #[test]
    fn workflow_profile_default_pipelines() {
        assert_eq!(
            WorkflowProfile::DailyDev.default_pipeline("bug"),
            "fix-regression"
        );
        assert_eq!(
            WorkflowProfile::DailyDev.default_pipeline("technical"),
            "feature-delivery"
        );
        assert_eq!(
            WorkflowProfile::Migration.default_pipeline("technical"),
            "migration-slice-spec"
        );
        assert_eq!(
            WorkflowProfile::PmSpecOnly.default_pipeline("technical"),
            "feature-spec"
        );
        let map = default_pipelines_by_type(WorkflowProfile::OpcFull);
        assert_eq!(map.get("bug").map(String::as_str), Some("fix-regression"));
    }

    #[test]
    fn approval_mode_policy() {
        assert!(stage_needs_explicit_confirm(
            ApprovalMode::Manual,
            "review",
            true
        ));
        assert!(!stage_needs_explicit_confirm(
            ApprovalMode::Auto,
            "review",
            true
        ));
        assert!(!stage_needs_explicit_confirm(
            ApprovalMode::DelegateDangerous,
            "review",
            true
        ));
        assert!(stage_needs_explicit_confirm(
            ApprovalMode::DelegateDangerous,
            "cutover",
            true
        ));
        assert!(!stage_needs_explicit_confirm(
            ApprovalMode::DelegateDangerous,
            "implement",
            false
        ));
    }
}
