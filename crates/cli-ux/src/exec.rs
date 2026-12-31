//! One execution path for a parsed [`Command`]: used by the CLI (`main`) and
//! by the HTTP API (`popsicle serve`), so the two cannot diverge (ADR-040
//! Decision 1, CollabI13).

use crate::{
    help_response_for, run_command, run_command_stateless, CliError, Command, CommandResponse,
    WorkspaceDomain,
};

/// Commands that read or write a workspace (everything else is stateless).
pub fn needs_workspace(command: &Command) -> bool {
    !matches!(
        command,
        Command::Help
            | Command::Version
            | Command::ProjectList
            | Command::ProjectAdd { .. }
            | Command::ProjectUse { .. }
            | Command::ProjectRemove { .. }
            | Command::Ui { .. }
            | Command::Serve { .. }
            | Command::Guide { .. }
            | Command::Team(_)
            | Command::Machine(_)
            | Command::Queue(_)
            | Command::Cache(_)
    )
}

/// Run `command` against the workspace `project` resolves to (`--project`
/// semantics; `None` = default resolution).
pub fn execute(command: Command, project: Option<&str>) -> Result<CommandResponse, CliError> {
    if matches!(command, Command::Help) {
        let lang = WorkspaceDomain::open_with(project)
            .map(|d| d.project_language())
            .unwrap_or_else(|_| crate::project_config::detect_default_language());
        return Ok(help_response_for(lang));
    }
    if let Command::Guide { topic } = &command {
        let root = WorkspaceDomain::open_with(project)
            .ok()
            .map(|d| d.workspace_root().to_path_buf());
        return crate::guide::guide_response(topic, root.as_deref());
    }
    if let Command::Team(action) = &command {
        return crate::team::execute(action, project);
    }
    if let Command::Machine(action) = &command {
        let response = crate::machine::execute(action, project)?;
        if action.changes_what_can_run() {
            crate::queue::wake();
        }
        return Ok(response);
    }
    // A workflow has the repository, and no workspace.
    if let Command::Check(crate::check_cli::CheckAction::Run {
        check,
        out,
        product,
        base,
    }) = &command
    {
        return crate::check_cli::run_here(check, out, product, base)
            .map_err(crate::workspace::ws_err);
    }
    if let Command::Queue(action) = &command {
        return crate::queue::execute(action);
    }
    if let Command::Cache(action) = &command {
        return crate::cache::execute(action);
    }
    // What is installed is the machine's; only choosing needs a project.
    if let Command::Pack(action) = &command {
        if !matches!(action, crate::packs::PackAction::Use { .. }) {
            let workspace = WorkspaceDomain::open_with(project).ok();
            return crate::packs::run(action, workspace.as_ref().map(|d| &d.store().workspace))
                .map_err(crate::workspace::ws_err);
        }
    }
    if !needs_workspace(&command) {
        return run_command_stateless(command);
    }
    let mut domain = match &command {
        Command::Init { .. } => WorkspaceDomain::open_or_bootstrap_with(project)?,
        _ => WorkspaceDomain::open_with(project)?,
    };
    run_command(&mut domain, command)
}

/// The CLI `--format json` object of a response.
pub fn response_json(response: &CommandResponse) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    obj.insert("status".into(), response.status.into());
    if let Some(next) = &response.next_step {
        obj.insert("next".into(), next.clone().into());
    }
    for (k, v) in &response.fields {
        // Structured fields travel as JSON text; emit them as JSON.
        let structured = (v.starts_with('[') || v.starts_with('{'))
            .then(|| serde_json::from_str::<serde_json::Value>(v).ok())
            .flatten();
        obj.insert(k.clone(), structured.unwrap_or_else(|| v.clone().into()));
    }
    serde_json::Value::Object(obj)
}

/// The CLI `--format json` object of an error.
pub fn error_json(err: &CliError) -> serde_json::Value {
    serde_json::json!({
        "status": "error",
        "category": err.category,
        "object": err.object_ref,
        "message": err.message,
        "next": err.next_step,
    })
}
