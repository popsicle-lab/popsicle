//! Thin IO shell for the `cli-ux` slice (ADR-007 / ADR-009 Phase 1).

pub mod board;
pub mod cache;
pub mod check_cli;
pub mod check_reuse;
pub mod coordination_cli;
pub mod decisions;
pub mod delivery;
pub mod events;
pub mod exec;
pub mod external;
pub mod gate;
pub mod github;
pub mod global_config;
pub mod guide;
pub mod i18n;
pub mod intent_artifacts;
pub mod intent_cli;
mod intent_coder_bundle;
pub mod intent_coder_resolve;
pub mod machine;
pub mod mainline;
pub mod merge;
pub mod metrics;
pub mod metrics_cli;
pub mod next;
pub mod packs;
mod pipeline_gate;
mod pipeline_taxonomy;
pub mod problem;
pub mod process;
pub mod product_map;
pub mod progress;
pub mod project_config;
pub mod project_context;
pub mod quality;
pub mod queue;
pub mod reason;
mod records;
pub mod serve;
pub mod snapshot;
pub mod spec_changes;
pub mod specs;
pub mod ssh_view;
pub mod team;
mod telemetry_bridge;
#[doc(hidden)]
pub mod test_support;
pub mod topic_cli;
pub mod topics;
pub mod traces;
pub mod work_order;
pub mod workspace;
pub mod workspace_readers;
pub mod wrapup;

pub use global_config::WorkspaceSource;
pub use workspace::{
    binary_provenance_for, bootstrap_workspace_at, bundled_pipeline_names,
    list_installed_pipeline_names, load_evidence, run_tool, LocalWorkspace, RunEvidence,
    StateBackend, Workspace, WorkspaceBootstrapOutcome, WorkspaceDomain,
};

use std::collections::BTreeMap;

use artifact_system::Document;
use skill_runtime::{Issue, IssueType, PipelineDef, PipelineSession, PipelineStageDef};
use storage::{DocumentRow, MemoryDocumentStore};

/// The implemented workspace command surface (PROJ-17 re-adjudication of
/// PDR-001). Help must only advertise commands that `parse_args` accepts.
pub const TOP_LEVEL_COMMANDS: &[&str] = &[
    "init", "doctor", "issue", "pipeline", "doc", "run", "session", "product", "context", "tool",
    "admin", "project", "ui", "serve", "guide", "team", "machine", "queue", "pack", "topic",
    "next", "worktree", "check", "mainline", "decision", "events", "wrapup", "metrics", "problem",
    "cache",
];

/// Legacy commands PDR-001 marked "preserve" but that are not part of the
/// workspace MVP. They fail with an actionable error instead of a generic
/// "unknown command" so agents following stale docs get redirected.
pub const DEFERRED_TOP_LEVEL_COMMANDS: &[&str] = &[
    "module",
    "skill",
    "spec",
    "namespace",
    "prompt",
    "git",
    "memory",
    "registry",
    "completions",
];

pub const REMOVED_TOP_LEVEL_COMMANDS: &[&str] = &["checklist", "item", "sync"];

/// Corrections to an issue; `None` leaves a part as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueEdit {
    pub title: Option<String>,
    pub description: Option<String>,
    pub priority: Option<String>,
    pub scope: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    Doctor {
        format: OutputFormat,
    },
    /// `init [--new-id]`: `--new-id` replaces only the `workspace_id`.
    Init {
        new_id: bool,
    },
    IssueCreate {
        issue_type: String,
        title: String,
        product_id: String,
        pipeline: Option<String>,
        priority: String,
        description: String,
        linked_task_ids: Vec<String>,
        proposed_tasks: Vec<(String, Option<String>)>,
        /// `--scope <glob,...>`: paths the issue expects to write (ADR-036).
        relations: Box<IssueRelations>,
    },
    IssueList,
    IssueShow {
        key: String,
    },
    IssueClose {
        key: String,
        /// Why an issue with no completed run is closed (`--no-run <reason>`).
        no_run: Option<String>,
    },
    IssueLink {
        key: String,
        linked_task_ids: Vec<String>,
        replace: bool,
        drop_proposed: bool,
    },
    IssueStart {
        key: String,
        spec_id: String,
        pipeline: String,
        /// `--worktree [--path <dir>]`: `Some(path)`, path empty for the default.
        worktree: Option<String>,
    },
    SessionStart {
        label: String,
    },
    /// `team connect|status|sync|resolve|disconnect` (ADR-042).
    Team(crate::team::TeamAction),
    /// `machine register|list|show|rename|link|unlink|pause|resume|retire` (ADR-044).
    Machine(crate::machine::MachineAction),
    /// `cache` and `cache clean` (PDR-029).
    Cache(crate::cache::CacheAction),
    /// `queue list|show|log|wait|cancel|retry` (PDR-020).
    Queue(crate::queue::QueueAction),
    SessionList,
    SessionEnd {
        session: Option<String>,
    },
    StageClaim {
        run_id: String,
        stage: String,
    },
    ProductPin {
        product: String,
        sha: Option<String>,
    },
    /// `product changes <product>`: requirement changes between two commits
    /// (PDR-018). Without `base`, since the run started or the branch forked;
    /// without `head`, up to the working tree.
    /// `product map [<product>]` (PDR-024).
    ProductMap {
        product: Option<String>,
    },
    ProductChanges {
        product: String,
        base: Option<String>,
        head: Option<String>,
        run_id: Option<String>,
        /// `en` or `zh-cn`; default the project's language.
        language: Option<String>,
    },
    /// `context [--product <p>] [--format md|json]` (ADR-037).
    Context {
        product: Option<String>,
    },
    RunNote {
        run_id: String,
        text: String,
    },
    StageRelease {
        run_id: String,
        stage: String,
    },
    DocCreate {
        skill: String,
        title: String,
        run_id: String,
    },
    DocList {
        run_id: Option<String>,
    },
    DocShow {
        doc_id: String,
    },
    DocCheck {
        doc_id: String,
    },
    PipelineStatus {
        run_id: String,
    },
    /// `pipeline read`: more of the current stage's instructions (PDR-021).
    PipelineRead {
        run_id: String,
        skill: Option<String>,
        doc: Option<String>,
        section: Option<String>,
    },
    /// `pack …` (PDR-021).
    Pack(crate::packs::PackAction),
    /// `topic …`, `issue depend`, `next`, `worktree …` (PDR-023).
    Topic(crate::topic_cli::TopicAction),
    /// `decision …`, `events`, `wrapup` (PDR-026).
    Coordination(crate::coordination_cli::CoordinationAction),
    /// `product traces <product>` (PDR-026).
    ProductTraces {
        product: String,
    },
    /// `metrics …`, `problem` (PDR-027).
    Metrics(crate::metrics_cli::MetricsAction),
    /// `check run | delegate | results` (PDR-025).
    Check(crate::check_cli::CheckAction),
    /// The default branch and open pull requests (PDR-025).
    Mainline,
    /// `issue edit`: correct what was written; links and runs stay.
    IssueEdit {
        key: String,
        edit: IssueEdit,
    },
    PipelineNext {
        run_id: String,
    },
    StageComplete {
        stage: String,
        run_id: String,
        confirm: bool,
        no_reuse: bool,
        /// Stay until the stage's background checks are finished.
        wait: bool,
    },
    ToolRun {
        tool: String,
        args: BTreeMap<String, String>,
    },
    Admin(AdminCommand),
    ProjectList,
    ProjectAdd {
        path: String,
        name: Option<String>,
    },
    ProjectUse {
        target: String,
    },
    ProjectRemove {
        name: String,
        /// Also delete the project's state directory.
        purge: bool,
    },
    ProjectCurrent,
    Ui {
        project: Option<String>,
    },
    /// `guide [commands|pipelines|skills]` (PDR-010).
    Guide {
        topic: String,
    },
    /// `serve [--port <p>] [--open]`: the local HTTP API daemon (ADR-040).
    Serve {
        port: u16,
        open: bool,
    },
}

#[derive(Debug, Clone, Default)]
pub struct GlobalArgs {
    pub format: OutputFormat,
    pub project: Option<String>,
    /// `--server <url>`: send the command to an HTTP API instead of the local db.
    pub server: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ParsedCli {
    pub globals: GlobalArgs,
    pub command: Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    #[default]
    Text,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminCommand {
    SyncProjectConfig,
    /// Merge the state db's WAL into the main file (before copying the state directory).
    Checkpoint {
        workspace: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitResult {
    pub workspace_ready: bool,
    pub has_next_step: bool,
    pub next_step: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueLinkResult {
    pub links_updated: bool,
    pub linked_count: usize,
    pub task_link_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueStartResult {
    pub run_created: bool,
    pub spec_locked: bool,
    pub has_run_id: bool,
    pub run_id: String,
    /// Project preferences for agent prompts when `inject_on_run` is enabled.
    pub agent_context: String,
    /// Task / write-scope overlaps with other active runs (ADR-036).
    pub warnings: Vec<String>,
    /// `(path, branch)` of the topic's worktree the run is in.
    pub place: Option<(String, String)>,
}

/// What a new issue belongs to; all of it is recorded with the issue, or the
/// issue is not created (PDR-030).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssueRelations {
    pub topic: Option<String>,
    /// Issues it has to wait for.
    pub after: Vec<String>,
    pub scope: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueCreateResult {
    /// Open issues that write in the same place and are not related yet.
    pub overlaps: Vec<workspace::Overlap>,
    pub key: String,
    pub product_id: String,
    pub pipeline: Option<String>,
    /// Project preferences when `inject_on_run` is enabled (same as issue start).
    pub agent_context: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocCreateResult {
    pub artifact_file_exists: bool,
    pub document_row_exists: bool,
    pub has_doc_id: bool,
    pub doc_id: String,
    pub file_path: String,
    /// Project preferences for agent prompts when `inject_on_run` is enabled.
    /// Surfaced in the CLI response, not the artifact frontmatter.
    pub agent_context: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageAdvanceResult {
    pub previous_completed: bool,
    pub downstream_ready: bool,
    pub status_reflects_state: bool,
    pub current_stage: String,
    /// Checks whose earlier result was taken over, one line each.
    pub reused_checks: Vec<String>,
    /// What to do next, when it is not to look at the run's status.
    pub next: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminResult {
    pub under_admin_tree: bool,
    pub explicit_workspace: bool,
    pub workspace: String,
    /// Backend-specific extras (e.g. `migrated`, `storage_backend`).
    pub details: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRunResult {
    pub exit_code: i32,
    pub fields: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResponse {
    pub status: &'static str,
    pub next_step: Option<String>,
    pub fields: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    pub category: &'static str,
    pub object_ref: String,
    pub next_step: String,
    pub message: String,
}

impl CliError {
    pub fn actionable(
        category: &'static str,
        object_ref: impl Into<String>,
        next_step: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            category,
            object_ref: object_ref.into(),
            next_step: next_step.into(),
            message: message.into(),
        }
    }

    pub fn has_category_object_and_next_step(&self) -> bool {
        !self.category.is_empty() && !self.object_ref.is_empty() && !self.next_step.is_empty()
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}] {}: {}. next: {}",
            self.category, self.object_ref, self.message, self.next_step
        )
    }
}

impl std::error::Error for CliError {}

pub trait CliDomain {
    fn workspace_root(&self) -> Result<&std::path::Path, CliError> {
        Err(not_workspace("workspace"))
    }

    /// Runs after every command (team mode pushes state files).
    fn after_command(&mut self) -> Result<(), CliError> {
        Ok(())
    }
    fn init_workspace(&mut self, new_id: bool) -> Result<InitResult, CliError>;
    /// `issue edit` (PDR-021).
    fn edit_issue(
        &mut self,
        key: &str,
        edit: &IssueEdit,
    ) -> Result<BTreeMap<String, String>, CliError> {
        let _ = (key, edit);
        Err(not_workspace("issue edit"))
    }
    /// `pipeline read` (PDR-021).
    fn read_step(
        &self,
        run_id: &str,
        skill: Option<&str>,
        doc: Option<&str>,
        section: Option<&str>,
    ) -> Result<String, CliError> {
        let _ = (run_id, skill, doc, section);
        Err(not_workspace("pipeline read"))
    }
    /// `topic …`, `issue depend`, `next`, `worktree …` (PDR-023).
    fn topic_command(
        &mut self,
        action: &crate::topic_cli::TopicAction,
    ) -> Result<CommandResponse, CliError> {
        let _ = action;
        Err(not_workspace("topic"))
    }
    /// `decision …`, `events`, `wrapup` (PDR-026).
    fn coordination_command(
        &mut self,
        action: &crate::coordination_cli::CoordinationAction,
    ) -> Result<CommandResponse, CliError> {
        let _ = action;
        Err(not_workspace("decision"))
    }
    /// `product traces <product>` (PDR-026).
    fn product_traces(&self, product: &str) -> Result<CommandResponse, CliError> {
        let _ = product;
        Err(not_workspace("product traces"))
    }
    /// `metrics …`, `problem` (PDR-027).
    fn metrics_command(
        &self,
        action: &crate::metrics_cli::MetricsAction,
    ) -> Result<CommandResponse, CliError> {
        let _ = action;
        Err(not_workspace("metrics"))
    }
    /// `check delegate | results` (PDR-025).
    fn check_command(
        &mut self,
        action: &crate::check_cli::CheckAction,
    ) -> Result<CommandResponse, CliError> {
        let _ = action;
        Err(not_workspace("check"))
    }
    /// `mainline` (PDR-025).
    fn mainline(&mut self) -> Result<CommandResponse, CliError> {
        Err(not_workspace("mainline"))
    }
    /// `pack …` (PDR-021).
    fn pack_command(
        &mut self,
        action: &crate::packs::PackAction,
    ) -> Result<CommandResponse, CliError> {
        let _ = action;
        Err(not_workspace("pack"))
    }
    /// `product map [<product>]` (PDR-024).
    fn product_map(&self, product: Option<&str>) -> Result<CommandResponse, CliError> {
        let _ = product;
        Err(not_workspace("product map"))
    }
    /// `product changes` (PDR-018).
    fn product_changes(
        &self,
        product: &str,
        base: Option<&str>,
        head: Option<&str>,
        run_id: Option<&str>,
        language: Option<&str>,
    ) -> Result<CommandResponse, CliError> {
        let _ = (product, base, head, run_id, language);
        Err(not_workspace("product changes"))
    }
    /// `product pin <product> [--sha <commit>]` (ADR-036).
    fn pin_product(
        &mut self,
        product: &str,
        sha: Option<&str>,
    ) -> Result<CommandResponse, CliError> {
        let _ = (product, sha);
        Err(not_workspace("product pin"))
    }
    #[allow(clippy::too_many_arguments)]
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
        relations: &IssueRelations,
    ) -> Result<IssueCreateResult, CliError> {
        let _ = (
            issue_type,
            title,
            product_id,
            pipeline,
            priority,
            description,
            linked_task_ids,
            proposed_tasks,
            relations,
        );
        Err(not_workspace("issue create"))
    }
    fn list_issues(&self) -> Result<Vec<BTreeMap<String, String>>, CliError> {
        Err(not_workspace("issue list"))
    }
    fn show_issue(&self, key: &str) -> Result<BTreeMap<String, String>, CliError> {
        let _ = key;
        Err(not_workspace("issue show"))
    }
    fn close_issue(
        &mut self,
        key: &str,
        no_run: Option<&str>,
    ) -> Result<BTreeMap<String, String>, CliError> {
        let _ = (key, no_run);
        Err(not_workspace("issue close"))
    }
    fn link_issue_tasks(
        &mut self,
        key: &str,
        task_ids: &[&str],
        replace: bool,
        drop_proposed: bool,
    ) -> Result<IssueLinkResult, CliError> {
        let _ = (key, task_ids, replace, drop_proposed);
        Err(not_workspace("issue link"))
    }
    fn start_issue(
        &mut self,
        key: &str,
        spec_id: &str,
        pipeline: &str,
    ) -> Result<IssueStartResult, CliError>;
    /// `issue start --worktree`: fields include `worktree_path` and `branch`.
    fn start_issue_in_worktree(
        &mut self,
        key: &str,
        pipeline: &str,
        path: &str,
    ) -> Result<(IssueStartResult, BTreeMap<String, String>), CliError> {
        let _ = (key, pipeline, path);
        Err(not_workspace("issue start --worktree"))
    }
    /// Session and claim commands (ADR-035); each returns response fields.
    fn session_command(&mut self, command: &Command) -> Result<CommandResponse, CliError> {
        let _ = command;
        Err(not_workspace("session"))
    }
    fn create_doc(
        &mut self,
        skill: &str,
        title: &str,
        run_id: &str,
    ) -> Result<DocCreateResult, CliError>;
    fn list_docs(&self, run_id: Option<&str>) -> Result<Vec<BTreeMap<String, String>>, CliError> {
        let _ = run_id;
        Err(not_workspace("doc list"))
    }
    fn show_doc(&self, doc_id: &str) -> Result<BTreeMap<String, String>, CliError> {
        let _ = doc_id;
        Err(not_workspace("doc show"))
    }
    fn check_doc(&self, doc_id: &str) -> Result<BTreeMap<String, String>, CliError> {
        let _ = doc_id;
        Err(not_workspace("doc check"))
    }
    fn pipeline_status(&self, run_id: &str) -> Result<BTreeMap<String, String>, CliError> {
        let _ = run_id;
        Err(not_workspace("pipeline status"))
    }
    fn pipeline_next(&self, run_id: &str) -> Result<String, CliError> {
        let _ = run_id;
        Err(not_workspace("pipeline next"))
    }
    /// What the current stage needs: skill, guide, templates, upstream
    /// documents, and the checks the engine will run at completion.
    fn stage_work_package(&self, run_id: &str) -> Result<BTreeMap<String, String>, CliError> {
        let _ = run_id;
        Ok(BTreeMap::new())
    }
    fn complete_stage(
        &mut self,
        stage: &str,
        run_id: &str,
        confirm: bool,
        no_reuse: bool,
        wait: bool,
    ) -> Result<StageAdvanceResult, CliError>;
    fn doctor(&self, format: OutputFormat) -> Result<CommandResponse, CliError> {
        let _ = format;
        Err(not_workspace("doctor"))
    }
    fn tool_run(
        &self,
        tool: &str,
        args: &BTreeMap<String, String>,
    ) -> Result<ToolRunResult, CliError> {
        let _ = (tool, args);
        Err(not_workspace("tool run"))
    }
    fn project_language(&self) -> project_config::AgentLanguage {
        project_config::detect_default_language()
    }
    fn admin_sync_project_config(&mut self) -> Result<AdminResult, CliError>;
    fn admin_checkpoint(&mut self, workspace: &str) -> Result<AdminResult, CliError>;
    fn current_workspace(&self) -> Result<BTreeMap<String, String>, CliError> {
        Err(not_workspace("project current"))
    }
}

fn not_workspace(command: &str) -> CliError {
    CliError::actionable(
        "workspace",
        command,
        "run ./target/debug/popsicle from popsicle-new",
        "command requires workspace-backed domain",
    )
}

pub fn parse_cli<I, S>(args: I) -> Result<ParsedCli, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args: Vec<String> = args.into_iter().map(Into::into).collect();
    let globals = strip_global_flags(&mut args);
    let command = parse_command(&args, globals.format)?;
    Ok(ParsedCli { globals, command })
}

pub fn parse_args<I, S>(args: I) -> Result<Command, CliError>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    parse_cli(args).map(|p| p.command)
}

fn strip_global_flags(args: &mut Vec<String>) -> GlobalArgs {
    let format = parse_format_flag(args);
    drain_flag(args, "--format");
    let project = optional_flag_value(args, "--project");
    drain_flag(args, "--project");
    let server = optional_flag_value(args, "--server");
    drain_flag(args, "--server");
    GlobalArgs {
        format,
        project,
        server,
    }
}

fn drain_flag(args: &mut Vec<String>, flag: &str) {
    if let Some(idx) = args.iter().position(|a| a == flag) {
        let end = if args.get(idx + 1).is_some_and(|v| !v.starts_with("--")) {
            idx + 2
        } else {
            idx + 1
        };
        args.drain(idx..end);
    }
}

fn parse_command(args: &[String], format: OutputFormat) -> Result<Command, CliError> {
    if args.is_empty() || args == ["--help"] || args == ["help"] {
        return Ok(Command::Help);
    }

    // `--version` / `-V` and `--help` / `-h` take precedence over required-arg
    // validation and subcommand routing so they work in any position (e.g.
    // `issue create --help`, `pipeline --help`, `issue --version`). Without
    // this, `--help` is swallowed by the missing-argument check for the
    // subcommand and never prints usage.
    if args.iter().any(|a| a == "--version" || a == "-V") || args == ["version"] {
        return Ok(Command::Version);
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(Command::Help);
    }

    if REMOVED_TOP_LEVEL_COMMANDS.contains(&args[0].as_str()) {
        return Err(CliError::actionable(
            "invalid-args",
            args[0].clone(),
            removed_command_next_step(&args[0]),
            "top-level command is not part of the IDD MVP",
        ));
    }

    if DEFERRED_TOP_LEVEL_COMMANDS.contains(&args[0].as_str()) {
        return Err(CliError::actionable(
            "deferred",
            args[0].clone(),
            "run `popsicle --help` for the implemented workspace surface",
            "command is deferred from the workspace MVP (PROJ-17 re-adjudication of PDR-001)",
        ));
    }

    match args[0].as_str() {
        "doctor" => Ok(Command::Doctor { format }),
        "init" if args.len() == 1 => Ok(Command::Init { new_id: false }),
        "init" if args.len() == 2 && args[1] == "--new-id" => Ok(Command::Init { new_id: true }),
        "issue" if args.get(1).map(String::as_str) == Some("create") => {
            let pipeline = optional_flag_value(args, "--pipeline");
            if optional_flag_value(args, "--spec").is_some() {
                return Err(missing(
                    "product",
                    "issue create --product <products-dir-name> (`--spec` was removed)",
                ));
            }
            let product = optional_flag_value(args, "--product");
            // `migration-bootstrap` is the one pipeline whose first stage
            // (project-init) *creates* the products, so at Day-1 there is no
            // product to name yet. Accept a missing --product for it instead
            // of blocking bootstrap on a chicken-and-egg error (feedback #3).
            let product = match product {
                Some(p) => p,
                None if pipeline
                    .as_deref()
                    .is_some_and(pipeline_taxonomy::is_migration_bootstrap) =>
                {
                    String::new()
                }
                None => {
                    return Err(missing(
                        "product",
                        "issue create --product <products-dir-name> (omit only for --pipeline migration-bootstrap)",
                    ))
                }
            };
            Ok(Command::IssueCreate {
                issue_type: flag_value(args, "--type")?,
                title: flag_value(args, "--title")?,
                product_id: product,
                pipeline,
                priority: flag_value_or(args, "--priority", "medium"),
                description: flag_value_or(args, "--description", ""),
                linked_task_ids: parse_tasks_flag(args),
                proposed_tasks: parse_proposed_task_flags(args),
                relations: Box::new(IssueRelations {
                    topic: optional_flag_value(args, "--topic"),
                    after: parse_list_flag(args, "--after"),
                    scope: parse_list_flag(args, "--scope"),
                }),
            })
        }
        "issue" if args.get(1).map(String::as_str) == Some("list") && args.len() == 2 => {
            Ok(Command::IssueList)
        }
        "issue" if args.get(1).map(String::as_str) == Some("show") => {
            let key = args
                .get(2)
                .ok_or_else(|| missing("issue-key", "issue show"))?;
            Ok(Command::IssueShow { key: key.clone() })
        }
        "issue" if args.get(1).map(String::as_str) == Some("close") => {
            let key = args
                .get(2)
                .ok_or_else(|| missing("issue-key", "issue close"))?;
            Ok(Command::IssueClose {
                key: key.clone(),
                no_run: optional_flag_value(args, "--no-run"),
            })
        }
        "issue" if args.get(1).map(String::as_str) == Some("link") => {
            let key = args
                .get(2)
                .ok_or_else(|| missing("issue-key", "issue link"))?;
            let linked_task_ids = parse_tasks_flag(args);
            if linked_task_ids.is_empty() {
                return Err(missing("tasks", "issue link --tasks T1,T2"));
            }
            Ok(Command::IssueLink {
                key: key.clone(),
                linked_task_ids,
                replace: args.iter().any(|a| a == "--replace"),
                drop_proposed: args.iter().any(|a| a == "--drop-proposed"),
            })
        }
        "topic" | "next" | "worktree" => crate::topic_cli::parse(args).map(Command::Topic),
        "decision" | "events" | "wrapup" => {
            crate::coordination_cli::parse(args).map(Command::Coordination)
        }
        "metrics" | "problem" => crate::metrics_cli::parse(args).map(Command::Metrics),
        "check" => crate::check_cli::parse(args).map(Command::Check),
        "mainline" => match args.get(1) {
            None => Ok(Command::Mainline),
            Some(extra) => Err(CliError::actionable(
                "invalid-args",
                extra,
                "popsicle mainline",
                format!("mainline takes no arguments, not `{extra}`"),
            )),
        },
        "issue" if args.get(1).map(String::as_str) == Some("depend") => {
            crate::topic_cli::parse(args).map(Command::Topic)
        }
        "issue" if args.get(1).map(String::as_str) == Some("edit") => {
            let key = args
                .get(2)
                .filter(|a| !a.starts_with("--"))
                .ok_or_else(|| missing("issue-key", "issue edit"))?;
            let edit = IssueEdit {
                title: optional_flag_value(args, "--title"),
                description: optional_flag_value(args, "--description"),
                priority: optional_flag_value(args, "--priority"),
                scope: optional_flag_value(args, "--scope").map(|v| machine::split_list(&v)),
            };
            if edit == IssueEdit::default()
                || edit.title.as_ref().is_some_and(|t| t.trim().is_empty())
            {
                return Err(missing(
                    "change",
                    "issue edit <KEY> with --title, --description, --priority or --scope (a title is not empty)",
                ));
            }
            Ok(Command::IssueEdit {
                key: key.clone(),
                edit,
            })
        }
        "issue" if args.get(1).map(String::as_str) == Some("start") => {
            let key = args
                .get(2)
                .ok_or_else(|| missing("issue-key", "issue start"))?;
            Ok(Command::IssueStart {
                key: key.clone(),
                spec_id: String::new(),
                pipeline: flag_value_or(args, "--pipeline", ""),
                worktree: args
                    .iter()
                    .any(|a| a == "--worktree")
                    .then(|| flag_value_or(args, "--path", "")),
            })
        }
        "team" => parse_team(args),
        "machine" => crate::machine::parse(args).map(Command::Machine),
        "queue" => crate::queue::parse(args).map(Command::Queue),
        "cache" => crate::cache::parse(args).map(Command::Cache),
        "pack" => crate::packs::parse(args).map(Command::Pack),
        "session" if args.get(1).map(String::as_str) == Some("start") => {
            Ok(Command::SessionStart {
                label: flag_value_or(args, "--label", ""),
            })
        }
        "session" if args.get(1).map(String::as_str) == Some("list") && args.len() == 2 => {
            Ok(Command::SessionList)
        }
        "session" if args.get(1).map(String::as_str) == Some("end") => Ok(Command::SessionEnd {
            session: optional_flag_value(args, "--session"),
        }),
        "serve" => Ok(Command::Serve {
            port: match optional_flag_value(args, "--port") {
                Some(p) => p.parse().map_err(|_| {
                    CliError::actionable(
                        "invalid-args",
                        "--port",
                        "popsicle serve --port <1-65535>",
                        format!("invalid port `{p}`"),
                    )
                })?,
                None => 0,
            },
            open: args.iter().any(|a| a == "--open"),
        }),
        "context" => Ok(Command::Context {
            product: optional_flag_value(args, "--product"),
        }),
        "run" if args.get(1).map(String::as_str) == Some("note") => {
            let run_id = flag_value(args, "--run")?;
            let mut rest = args[2..].iter();
            let mut text = Vec::new();
            while let Some(a) = rest.next() {
                if a == "--run" {
                    rest.next();
                } else {
                    text.push(a.as_str());
                }
            }
            Ok(Command::RunNote {
                run_id,
                text: text.join(" "),
            })
        }
        "product" if args.get(1).map(String::as_str) == Some("pin") => {
            let product = args
                .get(2)
                .ok_or_else(|| missing("product", "product pin"))?;
            Ok(Command::ProductPin {
                product: product.clone(),
                sha: optional_flag_value(args, "--sha"),
            })
        }
        "product" if args.get(1).map(String::as_str) == Some("traces") => {
            match (args.get(2), args.get(3)) {
                (Some(product), None) => Ok(Command::ProductTraces {
                    product: product.clone(),
                }),
                _ => Err(missing("product", "product traces <product>")),
            }
        }
        "product" if args.get(1).map(String::as_str) == Some("map") => {
            if let Some(extra) = args.get(3) {
                return Err(CliError::actionable(
                    "invalid-args",
                    extra,
                    "popsicle product map [<product>]",
                    format!("product map takes one product, not `{extra}`"),
                ));
            }
            Ok(Command::ProductMap {
                product: args.get(2).cloned(),
            })
        }
        "product" if args.get(1).map(String::as_str) == Some("changes") => {
            let product = args
                .get(2)
                .filter(|a| !a.starts_with("--"))
                .ok_or_else(|| missing("product", "product changes <product>"))?;
            Ok(Command::ProductChanges {
                product: product.clone(),
                base: optional_flag_value(args, "--base"),
                head: optional_flag_value(args, "--head"),
                run_id: optional_flag_value(args, "--run"),
                language: optional_flag_value(args, "--lang"),
            })
        }
        "pipeline" if args.get(1).map(String::as_str) == Some("claim") => Ok(Command::StageClaim {
            run_id: flag_value(args, "--run")?,
            stage: flag_value(args, "--stage")?,
        }),
        "pipeline" if args.get(1).map(String::as_str) == Some("release") => {
            Ok(Command::StageRelease {
                run_id: flag_value(args, "--run")?,
                stage: flag_value(args, "--stage")?,
            })
        }
        "doc" if args.get(1).map(String::as_str) == Some("create") => {
            let skill = args.get(2).ok_or_else(|| missing("skill", "doc create"))?;
            Ok(Command::DocCreate {
                skill: skill.clone(),
                title: flag_value(args, "--title")?,
                run_id: flag_value(args, "--run")?,
            })
        }
        "doc" if args.get(1).map(String::as_str) == Some("list") => Ok(Command::DocList {
            run_id: optional_flag_value(args, "--run"),
        }),
        "doc" if args.get(1).map(String::as_str) == Some("show") => {
            let doc_id = args.get(2).ok_or_else(|| missing("doc-id", "doc show"))?;
            Ok(Command::DocShow {
                doc_id: doc_id.clone(),
            })
        }
        "doc" if args.get(1).map(String::as_str) == Some("check") => {
            let doc_id = args.get(2).ok_or_else(|| missing("doc-id", "doc check"))?;
            Ok(Command::DocCheck {
                doc_id: doc_id.clone(),
            })
        }
        "pipeline" if args.get(1).map(String::as_str) == Some("status") => {
            Ok(Command::PipelineStatus {
                run_id: flag_value(args, "--run")?,
            })
        }
        "pipeline" if args.get(1).map(String::as_str) == Some("read") => {
            Ok(Command::PipelineRead {
                run_id: flag_value(args, "--run")?,
                skill: optional_flag_value(args, "--skill"),
                doc: optional_flag_value(args, "--doc"),
                section: optional_flag_value(args, "--section"),
            })
        }
        "pipeline" if args.get(1).map(String::as_str) == Some("next") => {
            Ok(Command::PipelineNext {
                run_id: flag_value(args, "--run")?,
            })
        }
        "pipeline"
            if args.get(1).map(String::as_str) == Some("stage")
                && args.get(2).map(String::as_str) == Some("complete") =>
        {
            let stage = args
                .get(3)
                .ok_or_else(|| missing("stage", "stage complete"))?;
            Ok(Command::StageComplete {
                stage: stage.clone(),
                run_id: flag_value(args, "--run")?,
                confirm: args.iter().any(|a| a == "--confirm"),
                no_reuse: args.iter().any(|a| a == "--no-reuse"),
                wait: args.iter().any(|a| a == "--wait"),
            })
        }
        "tool" if args.get(1).map(String::as_str) == Some("run") => {
            let tool = args.get(2).ok_or_else(|| missing("tool", "tool run"))?;
            Ok(Command::ToolRun {
                tool: tool.clone(),
                args: parse_kv_args(&args[3..]),
            })
        }
        "admin"
            if args.get(1).map(String::as_str) == Some("sync-project-config")
                && args.len() == 2 =>
        {
            Ok(Command::Admin(AdminCommand::SyncProjectConfig))
        }
        "admin" if args.get(1).map(String::as_str) == Some("checkpoint") => {
            Ok(Command::Admin(AdminCommand::Checkpoint {
                workspace: flag_value_or(args, "--workspace", ""),
            }))
        }
        "project" if args.get(1).map(String::as_str) == Some("list") && args.len() == 2 => {
            Ok(Command::ProjectList)
        }
        "project" if args.get(1).map(String::as_str) == Some("add") => {
            let path = args
                .get(2)
                .ok_or_else(|| missing("path", "project add <path>"))?;
            Ok(Command::ProjectAdd {
                path: path.clone(),
                name: optional_flag_value(args, "--name"),
            })
        }
        "project" if args.get(1).map(String::as_str) == Some("use") => {
            let target = args
                .get(2)
                .ok_or_else(|| missing("name-or-path", "project use <name|path>"))?;
            Ok(Command::ProjectUse {
                target: target.clone(),
            })
        }
        "project" if args.get(1).map(String::as_str) == Some("remove") => {
            let name = args
                .get(2)
                .ok_or_else(|| missing("name", "project remove <name>"))?;
            Ok(Command::ProjectRemove {
                name: name.clone(),
                purge: args.iter().any(|a| a == "--purge"),
            })
        }
        "project" if args.get(1).map(String::as_str) == Some("current") && args.len() == 2 => {
            Ok(Command::ProjectCurrent)
        }
        "guide" => Ok(Command::Guide {
            topic: args
                .get(1)
                .filter(|a| !a.starts_with("--"))
                .cloned()
                .unwrap_or_default(),
        }),
        "ui" => Ok(Command::Ui {
            project: optional_flag_value(args, "--project"),
        }),
        other => Err(CliError::actionable(
            "invalid-args",
            other,
            "run `popsicle --help`",
            "unknown or incomplete command",
        )),
    }
}

/// Commands that do not require an open workspace (global project registry only).
pub fn run_command_stateless(command: Command) -> Result<CommandResponse, CliError> {
    match command {
        Command::Version => Ok(version_response()),
        Command::ProjectList => project_list_response(),
        Command::ProjectAdd { path, name } => project_add_response(&path, name.as_deref()),
        Command::ProjectUse { target } => project_use_response(&target),
        Command::ProjectRemove { name, purge } => project_remove_response(&name, purge),
        other => Err(CliError::actionable(
            "invalid-args",
            "command",
            "open a workspace first",
            format!("{other:?} requires a workspace-backed domain"),
        )),
    }
}

fn project_list_response() -> Result<CommandResponse, CliError> {
    let cfg = global_config::list_projects().map_err(global_err)?;
    let mut fields = BTreeMap::new();
    fields.insert("count".into(), cfg.projects.len().to_string());
    if let Some(d) = &cfg.default_project {
        fields.insert("default_project".into(), d.clone());
    }
    let projects: Vec<serde_json::Value> = cfg
        .projects
        .iter()
        .map(|p| serde_json::json!({"name": p.name, "path": p.path}))
        .collect();
    fields.insert(
        "projects".into(),
        serde_json::Value::from(projects).to_string(),
    );
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle project use <name>".into()),
        fields,
    })
}

fn project_add_response(path: &str, name: Option<&str>) -> Result<CommandResponse, CliError> {
    let entry = global_config::add_project_or_bootstrap(path, name).map_err(global_err)?;
    Ok(CommandResponse {
        status: "ok",
        next_step: Some(format!("popsicle project use {}", entry.name)),
        fields: BTreeMap::from([("name".into(), entry.name), ("path".into(), entry.path)]),
    })
}

fn project_use_response(target: &str) -> Result<CommandResponse, CliError> {
    let entry = global_config::set_default_project(target).map_err(global_err)?;
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle issue list".into()),
        fields: BTreeMap::from([
            ("default_project".into(), entry.path),
            ("name".into(), entry.name),
        ]),
    })
}

fn project_remove_response(name: &str, purge: bool) -> Result<CommandResponse, CliError> {
    let entry = global_config::remove_project(name).map_err(global_err)?;
    let mut fields = BTreeMap::from([("removed".into(), name.to_string())]);
    if purge {
        let state = global_config::purge_state_dir(&entry).map_err(global_err)?;
        machine::forget_project(&storage::remote::config::workspace_id_of(&state))?;
        fields.insert("purged_state_dir".into(), state.display().to_string());
    }
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle project list".into()),
        fields,
    })
}

pub fn run_command<D: CliDomain>(
    domain: &mut D,
    command: Command,
) -> Result<CommandResponse, CliError> {
    let result = run_command_inner(domain, command);
    // Team mode: upload the state files the command wrote, even when it
    // failed (a failed gate still records evidence).
    let synced = domain.after_command();
    let response = result?;
    synced?;
    Ok(response)
}

fn run_command_inner<D: CliDomain>(
    domain: &mut D,
    command: Command,
) -> Result<CommandResponse, CliError> {
    match command {
        Command::Help => Ok(help_response()),
        Command::Version => Ok(version_response()),
        Command::Guide { topic } => crate::guide::guide_response(&topic, None),
        Command::Team(action) => {
            let root = domain.workspace_root()?.display().to_string();
            crate::team::execute(&action, Some(&root))
        }
        Command::Machine(action) => {
            let root = domain.workspace_root()?.display().to_string();
            crate::machine::execute(&action, Some(&root))
        }
        Command::Queue(action) => crate::queue::execute(&action),
        Command::Cache(action) => crate::cache::execute(&action),
        Command::Doctor { format } => domain.doctor(format),
        Command::Init { new_id } => {
            let result = domain.init_workspace(new_id)?;
            let mut fields = BTreeMap::new();
            fields.insert("workspace_ready".into(), result.workspace_ready.to_string());
            fields.insert("has_next_step".into(), result.has_next_step.to_string());
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(result.next_step),
                fields,
            })
        }
        Command::IssueCreate {
            issue_type,
            title,
            product_id,
            pipeline,
            priority,
            description,
            linked_task_ids,
            proposed_tasks,
            relations,
        } => {
            let linked_refs: Vec<&str> = linked_task_ids.iter().map(String::as_str).collect();
            let result = domain.create_issue(
                &issue_type,
                &title,
                &product_id,
                pipeline.as_deref(),
                &priority,
                &description,
                &linked_refs,
                &proposed_tasks,
                &relations,
            )?;
            let mut fields = BTreeMap::new();
            if !relations.scope.is_empty() {
                fields.insert("scope".into(), relations.scope.join(","));
            }
            if let Some(topic) = relations.topic {
                fields.insert("topic".into(), topic);
            }
            if !relations.after.is_empty() {
                fields.insert("depends_on".into(), relations.after.join(","));
            }
            if !result.overlaps.is_empty() {
                let list = serde_json::json!(result.overlaps).to_string();
                fields.insert("overlaps".into(), list);
                let advice = i18n::relate_overlaps(&result.key, &result.overlaps);
                fields.insert("relate".into(), advice);
            }
            fields.insert("key".into(), result.key.clone());
            fields.insert("product".into(), result.product_id);
            if let Some(p) = result.pipeline {
                fields.insert("pipeline".into(), p);
            }
            if !result.agent_context.is_empty() {
                fields.insert("agent_context".into(), result.agent_context);
            }
            let lang = domain.project_language();
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(i18n::issue_create_next(lang, &result.key)),
                fields,
            })
        }
        Command::IssueList => {
            let rows = domain.list_issues()?;
            let mut fields = BTreeMap::new();
            fields.insert("count".into(), rows.len().to_string());
            fields.insert("issues".into(), serde_json::json!(rows).to_string());
            let lang = domain.project_language();
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(i18n::issue_list_next(lang).into()),
                fields,
            })
        }
        Command::IssueShow { key } => {
            let fields = domain.show_issue(&key)?;
            let lang = domain.project_language();
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(i18n::issue_show_next(lang, &key)),
                fields,
            })
        }
        Command::IssueLink {
            key,
            linked_task_ids,
            replace,
            drop_proposed,
        } => {
            let refs: Vec<&str> = linked_task_ids.iter().map(String::as_str).collect();
            let result = domain.link_issue_tasks(&key, &refs, replace, drop_proposed)?;
            let mut fields = BTreeMap::new();
            fields.insert("key".into(), key.clone());
            fields.insert("links_updated".into(), result.links_updated.to_string());
            fields.insert("linked_count".into(), result.linked_count.to_string());
            fields.insert("task_link_count".into(), result.task_link_count.to_string());
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(format!("popsicle issue show {key} --format json")),
                fields,
            })
        }
        Command::IssueStart {
            key,
            spec_id,
            pipeline,
            worktree,
        } => {
            let (result, mut fields) = match &worktree {
                Some(path) => domain.start_issue_in_worktree(&key, &pipeline, path)?,
                None => (
                    domain.start_issue(&key, &spec_id, &pipeline)?,
                    BTreeMap::new(),
                ),
            };
            if let Some((path, branch)) = result.place {
                fields.insert("worktree_path".into(), path);
                fields.insert("branch".into(), branch);
            }
            fields.insert("key".into(), key);
            fields.insert("run_id".into(), result.run_id);
            fields.insert("run_created".into(), result.run_created.to_string());
            fields.insert("spec_locked".into(), result.spec_locked.to_string());
            fields.insert("has_run_id".into(), result.has_run_id.to_string());
            if !result.agent_context.is_empty() {
                fields.insert("agent_context".into(), result.agent_context);
            }
            if !result.warnings.is_empty() {
                fields.insert("scope_warnings".into(), result.warnings.join("; "));
            }
            let next = match fields.get("worktree_path") {
                Some(path) => format!("cd {path} && popsicle pipeline next --run <run_id>"),
                None => "popsicle pipeline next --run <run_id>".into(),
            };
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(next),
                fields,
            })
        }
        Command::SessionStart { .. }
        | Command::SessionList
        | Command::SessionEnd { .. }
        | Command::StageClaim { .. }
        | Command::StageRelease { .. } => domain.session_command(&command),
        Command::ProductPin { product, sha } => domain.pin_product(&product, sha.as_deref()),
        Command::ProductMap { product } => domain.product_map(product.as_deref()),
        Command::ProductChanges {
            product,
            base,
            head,
            run_id,
            language,
        } => domain.product_changes(
            &product,
            base.as_deref(),
            head.as_deref(),
            run_id.as_deref(),
            language.as_deref(),
        ),
        Command::Context { .. } | Command::RunNote { .. } => domain.session_command(&command),
        Command::DocCreate {
            skill,
            title,
            run_id,
        } => {
            let result = domain.create_doc(&skill, &title, &run_id)?;
            let mut fields = BTreeMap::new();
            fields.insert("id".into(), result.doc_id.clone());
            fields.insert("file_path".into(), result.file_path);
            fields.insert(
                "artifact_file_exists".into(),
                result.artifact_file_exists.to_string(),
            );
            fields.insert(
                "document_row_exists".into(),
                result.document_row_exists.to_string(),
            );
            fields.insert("has_doc_id".into(), result.has_doc_id.to_string());
            if !result.agent_context.is_empty() {
                fields.insert("agent_context".into(), result.agent_context);
            }
            let doc_id = result.doc_id;
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(format!("popsicle doc show {doc_id}")),
                fields,
            })
        }
        Command::DocList { run_id } => {
            let rows = domain.list_docs(run_id.as_deref())?;
            let mut fields = BTreeMap::new();
            fields.insert("count".into(), rows.len().to_string());
            fields.insert("docs".into(), serde_json::json!(rows).to_string());
            Ok(CommandResponse {
                status: "ok",
                next_step: Some("popsicle doc show <id>".into()),
                fields,
            })
        }
        Command::DocShow { doc_id } => Ok(CommandResponse {
            status: "ok",
            next_step: None,
            fields: domain.show_doc(&doc_id)?,
        }),
        Command::DocCheck { doc_id } => {
            let fields = domain.check_doc(&doc_id)?;
            let passed = fields.get("passed").map(String::as_str) == Some("true");
            Ok(CommandResponse {
                status: if passed { "ok" } else { "failed" },
                next_step: if passed {
                    None
                } else {
                    Some(format!(
                        "fill real content into the document and rerun `popsicle doc check {doc_id}`"
                    ))
                },
                fields,
            })
        }
        Command::PipelineStatus { run_id } => Ok(CommandResponse {
            status: "ok",
            next_step: Some("popsicle pipeline next --run <run_id>".into()),
            fields: domain.pipeline_status(&run_id)?,
        }),
        Command::Pack(action) => domain.pack_command(&action),
        Command::Topic(action) => domain.topic_command(&action),
        Command::Check(action) => domain.check_command(&action),
        Command::Mainline => domain.mainline(),
        Command::Metrics(action) => domain.metrics_command(&action),
        Command::Coordination(action) => domain.coordination_command(&action),
        Command::ProductTraces { product } => domain.product_traces(&product),
        Command::IssueEdit { key, edit } => Ok(CommandResponse {
            status: "ok",
            next_step: Some(format!("popsicle issue show {key} --format json")),
            fields: domain.edit_issue(&key, &edit)?,
        }),
        Command::PipelineRead {
            run_id,
            skill,
            doc,
            section,
        } => Ok(CommandResponse {
            status: "ok",
            next_step: None,
            fields: BTreeMap::from([(
                "markdown".into(),
                domain.read_step(
                    &run_id,
                    skill.as_deref(),
                    doc.as_deref(),
                    section.as_deref(),
                )?,
            )]),
        }),
        Command::PipelineNext { run_id } => {
            let next = domain.pipeline_next(&run_id)?;
            let mut fields = domain.stage_work_package(&run_id)?;
            fields.insert("run_id".into(), run_id);
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(next),
                fields,
            })
        }
        Command::StageComplete {
            stage,
            run_id,
            confirm,
            no_reuse,
            wait,
        } => {
            let result = domain.complete_stage(&stage, &run_id, confirm, no_reuse, wait)?;
            let mut fields = BTreeMap::new();
            fields.insert("stage".into(), stage);
            fields.insert("current_stage".into(), result.current_stage);
            fields.insert(
                "previous_completed".into(),
                result.previous_completed.to_string(),
            );
            fields.insert(
                "downstream_ready".into(),
                result.downstream_ready.to_string(),
            );
            fields.insert(
                "status_reflects_state".into(),
                result.status_reflects_state.to_string(),
            );
            if !result.reused_checks.is_empty() {
                fields.insert("reused_checks".into(), result.reused_checks.join("; "));
            }
            Ok(CommandResponse {
                status: "ok",
                next_step: Some(
                    result
                        .next
                        .unwrap_or_else(|| format!("popsicle pipeline status --run {run_id}")),
                ),
                fields,
            })
        }
        Command::IssueClose { key, no_run } => {
            let fields = domain.close_issue(&key, no_run.as_deref())?;
            Ok(CommandResponse {
                status: "ok",
                next_step: Some("popsicle issue list".into()),
                fields,
            })
        }
        Command::ToolRun { tool, args } => {
            let result = domain.tool_run(&tool, &args)?;
            let mut fields = result.fields;
            fields.insert("exit_code".into(), result.exit_code.to_string());
            fields.insert("tool".into(), tool.clone());
            let status: &'static str = if tool == "telemetry" {
                match fields.get("telemetry_outcome").map(String::as_str) {
                    Some("degraded") => "degraded",
                    _ => "ok",
                }
            } else if result.exit_code == 0 {
                "ok"
            } else {
                "failed"
            };
            Ok(CommandResponse {
                status,
                next_step: None,
                fields,
            })
        }
        Command::Admin(AdminCommand::SyncProjectConfig) => {
            admin_response(domain.admin_sync_project_config()?)
        }
        Command::Admin(AdminCommand::Checkpoint { workspace }) => {
            admin_response(domain.admin_checkpoint(&workspace)?)
        }
        Command::ProjectList
        | Command::ProjectAdd { .. }
        | Command::ProjectUse { .. }
        | Command::ProjectRemove { .. } => run_command_stateless(command),
        Command::ProjectCurrent => Ok(CommandResponse {
            status: "ok",
            next_step: None,
            fields: domain.current_workspace()?,
        }),
        Command::Ui { .. } | Command::Serve { .. } => Err(CliError::actionable(
            "invalid-args",
            "command",
            "run `popsicle ui` / `popsicle serve` directly",
            "long-running commands are launched from main, not run_command",
        )),
    }
}

fn global_err(e: storage::WorkspaceError) -> CliError {
    let msg = e.to_string();
    let (category, next) = match &e {
        storage::WorkspaceError::NotFound(id) => ("not-found", format!("check `{id}` exists")),
        storage::WorkspaceError::InvalidState(_) => (
            "invalid-args",
            "run `popsicle project add <path>` or open the folder in the UI to auto-bootstrap"
                .into(),
        ),
        storage::WorkspaceError::Io(_) => ("io", msg.clone()),
    };
    CliError::actionable(category, "project", next, msg)
}

pub fn top_level_help() -> String {
    TOP_LEVEL_COMMANDS.join("\n")
}

pub fn contains_removed_top_level_command(help: &str) -> bool {
    REMOVED_TOP_LEVEL_COMMANDS
        .iter()
        .any(|cmd| help.lines().any(|line| line.trim() == *cmd))
}

pub fn create_document_artifact(
    store: &mut MemoryDocumentStore,
    id: &str,
    skill: &str,
    title: &str,
    run_id: &str,
) -> Result<DocCreateResult, CliError> {
    let mut doc = Document::new(id, skill, title);
    doc.extra_frontmatter
        .insert("pipeline_run_id".into(), run_id.to_string());
    doc.body = format!("# {title}\n");
    let file_path = format!(".popsicle/artifacts/{run_id}/{id}.{skill}.md");
    let row = DocumentRow::from_document(&doc, file_path.clone());
    store.insert(row).map_err(|e| {
        CliError::actionable("storage", id, "choose a new document id", e.to_string())
    })?;

    Ok(DocCreateResult {
        artifact_file_exists: !doc.to_file_content().is_empty(),
        document_row_exists: store.get(id).is_ok(),
        has_doc_id: !id.is_empty(),
        doc_id: id.to_string(),
        file_path,
        agent_context: String::new(),
    })
}

pub fn start_issue_run(
    key: &str,
    spec_id: &str,
    pipeline: &str,
    run_id: &str,
) -> Result<IssueStartResult, CliError> {
    let issue = Issue {
        key: key.to_string(),
        title: "cli-ux delivery".into(),
        description: String::new(),
        issue_type: IssueType::Product,
        pipeline: Some(pipeline.to_string()),
        spec_id: spec_id.to_string(),
    };
    let resolved = issue.resolved_pipeline().ok_or_else(|| {
        CliError::actionable(
            "invalid-args",
            key,
            "pass --pipeline <name>",
            "issue has no resolvable pipeline",
        )
    })?;
    let pipeline_def = one_stage_pipeline(resolved);
    let mut session = PipelineSession::new_pending(run_id, pipeline_def);
    session.start().map_err(|e| {
        CliError::actionable(
            "pipeline",
            run_id,
            "inspect pipeline definition",
            format!("{e:?}"),
        )
    })?;

    Ok(IssueStartResult {
        run_created: true,
        spec_locked: issue.spec_id == spec_id,
        has_run_id: !session.run.id.is_empty(),
        run_id: session.run.id,
        agent_context: String::new(),
        warnings: Vec::new(),
        place: None,
    })
}

pub fn complete_pipeline_stage(
    stage: &str,
    run_id: &str,
    confirm: bool,
) -> Result<StageAdvanceResult, CliError> {
    if !confirm {
        return Err(CliError::actionable(
            "lock",
            stage,
            format!("rerun `popsicle pipeline stage complete {stage} --run {run_id} --confirm`"),
            "stage requires explicit approval",
        ));
    }

    let pipeline = two_stage_pipeline();
    let mut session = PipelineSession::new_pending(run_id, pipeline);
    session.start().map_err(|e| {
        CliError::actionable("pipeline", run_id, "start the run first", format!("{e:?}"))
    })?;
    session.approve_current(1).map_err(|e| {
        CliError::actionable(
            "pipeline",
            run_id,
            "confirm the current stage",
            format!("{e:?}"),
        )
    })?;
    session.complete_current().map_err(|e| {
        CliError::actionable(
            "pipeline",
            run_id,
            "inspect current stage",
            format!("{e:?}"),
        )
    })?;
    let snap = session.snapshot();

    Ok(StageAdvanceResult {
        previous_completed: true,
        downstream_ready: snap.current_stage_name() == Some("next"),
        status_reflects_state: snap.current_stage_index == 1,
        current_stage: snap.current_stage_name().unwrap_or("done").to_string(),
        reused_checks: Vec::new(),
        next: None,
    })
}

fn flag_value(args: &[String], flag: &str) -> Result<String, CliError> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|idx| args.get(idx + 1))
        .cloned()
        .filter(|v| !v.starts_with("--"))
        .ok_or_else(|| missing(flag, args.first().map(String::as_str).unwrap_or("command")))
}

fn flag_value_or(args: &[String], flag: &str, default: &str) -> String {
    flag_value(args, flag).unwrap_or_else(|_| default.to_string())
}

fn optional_flag_value(args: &[String], flag: &str) -> Option<String> {
    flag_value(args, flag).ok()
}

/// `team connect <url> [--token <t>] | status | sync | resolve <path> --keep mine|theirs | disconnect`.
fn parse_team(args: &[String]) -> Result<Command, CliError> {
    use crate::team::TeamAction;
    let usage = "popsicle team connect <url> [--token <t>] | status | sync | resolve <path> --keep mine|theirs | disconnect";
    let positional = |i: usize| args.get(i).filter(|a| !a.starts_with("--")).cloned();
    let action = match args.get(1).map(String::as_str) {
        Some("connect") => TeamAction::Connect {
            url: positional(2).ok_or_else(|| missing("url", "team connect"))?,
            token: optional_flag_value(args, "--token"),
        },
        Some("status") => TeamAction::Status,
        Some("sync") => TeamAction::Sync,
        Some("disconnect") => TeamAction::Disconnect,
        Some("resolve") => TeamAction::Resolve {
            path: positional(2).ok_or_else(|| missing("path", "team resolve"))?,
            keep_mine: match flag_value(args, "--keep")?.as_str() {
                "mine" => true,
                "theirs" => false,
                other => {
                    return Err(CliError::actionable(
                        "invalid-args",
                        "--keep",
                        usage,
                        format!("--keep must be mine or theirs, not `{other}`"),
                    ))
                }
            },
        },
        _ => {
            return Err(CliError::actionable(
                "invalid-args",
                "team",
                usage,
                "unknown team subcommand",
            ))
        }
    };
    Ok(Command::Team(action))
}

fn collect_flag_values(args: &[String], flag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut idx = 0;
    while idx < args.len() {
        if args[idx] == flag {
            if let Some(v) = args.get(idx + 1).filter(|v| !v.starts_with("--")) {
                out.push(v.clone());
                idx += 2;
                continue;
            }
        }
        idx += 1;
    }
    out
}

fn parse_tasks_flag(args: &[String]) -> Vec<String> {
    parse_list_flag(args, "--tasks")
}

/// Comma-separated flag value → trimmed, non-empty items.
fn parse_list_flag(args: &[String], flag: &str) -> Vec<String> {
    optional_flag_value(args, flag)
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_proposed_task_flags(args: &[String]) -> Vec<(String, Option<String>)> {
    collect_flag_values(args, "--proposed-task")
        .into_iter()
        .map(|raw| {
            if let Some((title, journey)) = raw.split_once('|') {
                let title = title.trim().to_string();
                let journey = journey.trim();
                (
                    title,
                    if journey.is_empty() {
                        None
                    } else {
                        Some(journey.to_string())
                    },
                )
            } else {
                (raw.trim().to_string(), None)
            }
        })
        .filter(|(title, _)| !title.is_empty())
        .collect()
}

/// Resolve `--format <text|json>` from a raw argument list. Used both by
/// per-command parsing and by the binary to pick the global output format.
pub fn parse_format_flag(args: &[String]) -> OutputFormat {
    match flag_value_or(args, "--format", "text").as_str() {
        "json" => OutputFormat::Json,
        _ => OutputFormat::Text,
    }
}

fn parse_kv_args(args: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for arg in args {
        if let Some((k, v)) = arg.split_once('=') {
            out.insert(k.to_string(), v.to_string());
        }
    }
    out
}

fn missing(object_ref: &str, command: &str) -> CliError {
    CliError::actionable(
        "invalid-args",
        object_ref,
        format!("run `popsicle {command} --help`"),
        "required argument missing",
    )
}

fn removed_command_next_step(command: &str) -> &'static str {
    match command {
        "checklist" => "use `popsicle doc check`",
        "item" => "use the task_chunk/doc path",
        "sync" => "sync is deferred outside the IDD MVP",
        _ => "run `popsicle --help`",
    }
}

/// Full syntax of every implemented subcommand, one per line. All commands
/// accept `--format json` for machine-readable output.
pub const COMMAND_USAGE: &[&str] = &[
    "init",
    "doctor [--format json]",
    "issue create --type <product|technical|bug|idea> --title <t> --product <products-dir-name> [--pipeline <name>] [--tasks T1,T2] [--proposed-task <title|journey>] [--priority <p>] [--description <d>] [--scope <glob,...>]",
    "issue list",
    "issue show <key>",
    "issue start <key> [--spec <spec-id>] [--pipeline <name>] [--worktree [--path <dir>]]",
    "issue close <key>",
    "issue link <key> --tasks T1,T2 [--replace] [--drop-proposed]",
    "pipeline status --run <run_id>",
    "pipeline next --run <run_id>",
    "pipeline stage complete <stage> --run <run_id> [--confirm] [--no-reuse] [--wait]",
    "doc create <skill> --title <t> --run <run_id>",
    "doc list [--run <run_id>]",
    "doc show <doc_id>",
    "doc check <doc_id>",
    "tool run <name> key=value ...  # intent-validate path=products; telemetry action=guide; mermaid-diagram action=guide",
    "admin sync-project-config",
    "admin checkpoint [--workspace <path>]",
    "session start [--label <name>]",
    "session list",
    "session end [--session <id>]",
    "pipeline claim --run <run_id> --stage <stage>",
    "product pin <product> [--sha <commit>]",
    "product map [<product>]",
    "product traces <product>",
    "product changes <product> [--base <commit>] [--head <commit>] [--run <run_id>] [--lang en|zh-cn]",
    "context [--product <p>] [--format md|json]",
    "serve [--port <p>] [--open]",
    "team connect <url> [--token <t>] | status | sync | resolve <path> --keep mine|theirs | disconnect",
    "machine register [--name <n>] | list [--local|--cached] | add|remove --ssh <alias> | confirm --ssh <alias> --identity <id> | show | rename <new-name> | link | unlink | pause [--reason <r>] | resume | retire [--reason <r>] | configure [--slots <n>] [--role <a,b>] [--tool <a,b>] | executor add|remove <name> | pool add|remove <pool> | fit <check>",
    "pack list | install <directory|git-url> [--ref <r>] | install --built-in | use <pack>[@<version>] [--issue <KEY>] | use --built-in | update <pack> | remove <pack>@<version>",
    "issue edit <KEY> [--title <t>] [--description <d>] [--priority <p>] [--scope <glob,...>]",
    "pipeline read --run <run_id> [--skill <s>] [--doc <file>] [--section <title>]",
    "check run <check> --out <dir> [--product <p>] [--base <commit>] | delegate|results <check> --run <run_id> | --topic <topic>",
    "mainline",
    "decision ask <question> [--issue A,B] [--option <text>]... | list | show|resume <id> | answer <id> --option <n>|--other <text> --by <who> | shelve <id> --reason <text> --until <text>|--until-issue <KEY>",
    "events [--since <n>] [--wait <seconds>] [--mainline]",
    "wrapup <KEY|topic>",
    "metrics [--days <n>] [--product <p>] | metrics packs",
    "problem <run_id> --check <check> --out <dir>",
    "topic create <title> [--issues A,B] | list | show <topic> | add|remove <topic> --issue <KEY> | verify <topic> [--wait] | close <topic>",
    "issue depend <KEY> --on A,B [--remove]",
    "next [--topic <topic>] [--product <p>]",
    "worktree list | take --run <run_id>",
    "queue list [--limit <n>] [--local|--cached] | show <job> | log <job> [--attempt <n>] [--bytes <n>] | wait <job> [--timeout <seconds>] | cancel <job> | retry <job>",
    "cache | cache clean [--dry-run]",
    "run note --run <run_id> <text>",
    "pipeline release --run <run_id> --stage <stage>",
    "project list",
    "project add <path> [--name <n>]",
    "project use <name|path>",
    "project remove <name> [--purge]",
    "project current",
    "ui [--project <path>]",
    "guide [commands|pipelines|skills]",
];

/// Report the CLI package version. Workspace-free so `popsicle --version`
/// works from any directory (installed binary, no `.popsicle/` required).
pub fn version_response() -> CommandResponse {
    let mut fields = BTreeMap::new();
    fields.insert("name".into(), "popsicle".into());
    fields.insert("version".into(), env!("CARGO_PKG_VERSION").into());
    CommandResponse {
        status: "ok",
        next_step: None,
        fields,
    }
}

pub fn help_response() -> CommandResponse {
    help_response_for(project_config::detect_default_language())
}

pub fn help_response_for(lang: project_config::AgentLanguage) -> CommandResponse {
    let mut fields = BTreeMap::new();
    fields.insert("commands".into(), top_level_help());
    fields.insert("usage".into(), i18n::command_usage(lang).join("\n"));
    fields.insert("global_flags".into(), i18n::global_flags(lang).into());
    fields.insert("locale".into(), lang.as_str().into());
    fields.insert(
        "deferred_commands".into(),
        DEFERRED_TOP_LEVEL_COMMANDS.join(", "),
    );
    CommandResponse {
        status: "ok",
        next_step: Some(i18n::help_next(lang).into()),
        fields,
    }
}

fn admin_response(result: AdminResult) -> Result<CommandResponse, CliError> {
    let mut fields = BTreeMap::new();
    fields.insert(
        "under_admin_tree".into(),
        result.under_admin_tree.to_string(),
    );
    fields.insert(
        "explicit_workspace".into(),
        result.explicit_workspace.to_string(),
    );
    fields.insert("workspace".into(), result.workspace);
    fields.extend(result.details);
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle pipeline status --run <run_id>".into()),
        fields,
    })
}

fn one_stage_pipeline(name: &str) -> PipelineDef {
    PipelineDef {
        name: name.to_string(),
        description: "cli-ux issue start".into(),
        stages: vec![PipelineStageDef {
            name: "start".into(),
            skill: Some("shadow-implementer".into()),
            skills: vec![],
            description: "start run".into(),
            depends_on: vec![],
            requires_approval: false,
            gate: vec![],
            promotes: false,
            guide: None,
        }],
        keywords: vec![],
        scale: None,
        boundary: None,
    }
}

fn two_stage_pipeline() -> PipelineDef {
    PipelineDef {
        name: "cli-ux-stage".into(),
        description: "stage advance".into(),
        stages: vec![
            PipelineStageDef {
                name: "current".into(),
                skill: Some("shadow-implementer".into()),
                skills: vec![],
                description: "current".into(),
                depends_on: vec![],
                requires_approval: true,
                gate: vec![],
                promotes: false,
                guide: None,
            },
            PipelineStageDef {
                name: "next".into(),
                skill: Some("equivalence-baseline".into()),
                skills: vec![],
                description: "next".into(),
                depends_on: vec!["current".into()],
                requires_approval: false,
                gate: vec![],
                promotes: false,
                guide: None,
            },
        ],
        keywords: vec![],
        scale: None,
        boundary: None,
    }
}
