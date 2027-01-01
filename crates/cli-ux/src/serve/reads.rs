//! Handlers for [`Read`] endpoints: the reads the desktop UI did through IPC
//! without a CLI command, served from the same store and readers.

use serde_json::{json, Value};

use super::routes::{bad_request, capabilities, Read};
use crate::project_config::{load_project_config, save_project_config, sync_agents_md};
use crate::workspace_readers::{
    guidance_for_issue, list_products, read_intent_file, read_task, scan_product_health,
    scan_product_tasks, scan_tasks, task_graph_mermaid,
};
use crate::{CliError, WorkspaceDomain};
use storage::WorkspaceStore;

fn err(e: impl std::fmt::Display) -> CliError {
    CliError::actionable("pipeline", "workspace", "check the request", e.to_string())
}

fn ok(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.entry("status").or_insert_with(|| "ok".into());
        return v;
    }
    json!({ "status": "ok", "data": v })
}

fn to_value(v: impl serde::Serialize) -> Result<Value, CliError> {
    serde_json::to_value(v).map_err(err)
}

pub fn handle(read: Read, project: Option<&str>) -> Result<Value, CliError> {
    match &read {
        Read::Capabilities => return Ok(capabilities()),
        Read::ViewProjects => return super::views::projects().map(ok),
        Read::ViewWorkspaces => {
            let list = crate::workspace::discover_workspaces().map_err(err)?;
            return Ok(ok(json!({ "workspaces": to_value(list)? })));
        }
        Read::OpenProject { path } => {
            let entry = crate::global_config::open_project(path, None).map_err(err)?;
            return Ok(ok(
                json!({"name": entry.name, "path": entry.path, "last_opened_at": entry.last_opened_at}),
            ));
        }
        Read::PruneWorkspace { workspace_id } => {
            let removed = crate::workspace::prune_workspace_roots(workspace_id).map_err(err)?;
            return Ok(ok(json!({ "removed": removed })));
        }
        Read::InitProject { path, name } => {
            crate::bootstrap_workspace_at(std::path::Path::new(path)).map_err(err)?;
            let entry = crate::global_config::add_project(path, name.as_deref()).map_err(err)?;
            return Ok(ok(json!({"name": entry.name, "path": entry.path})));
        }
        _ => {}
    }
    let mut domain = WorkspaceDomain::open_with(project)?;
    let root = domain.workspace_root().to_path_buf();
    let v = match read {
        Read::Capabilities
        | Read::ViewProjects
        | Read::ViewWorkspaces
        | Read::PruneWorkspace { .. }
        | Read::OpenProject { .. }
        | Read::InitProject { .. } => unreachable!(),
        Read::ViewInbox => json!({ "items": to_value(domain.store().inbox().map_err(err)?)? }),
        Read::ViewWorkspace => super::views::workspace(&domain)?,
        Read::ViewIssues => super::views::issues(domain.store())?,
        Read::ViewIssue { key } => {
            let row = domain.store().get_issue(&key).map_err(err)?;
            super::views::issue(domain.store(), row)?
        }
        Read::ViewRun { run_id } => super::views::run(domain.store(), &run_id)?,
        Read::ViewRunDocs { run_id } => super::views::run_docs(domain.store(), &run_id)?,
        Read::ViewSessions => super::views::sessions(domain.store())?,
        Read::IssueGuidance { key } => {
            let store = domain.store();
            let issue = store.get_issue(&key).map_err(err)?;
            let stage = store
                .active_run_id(&issue.key)
                .ok()
                .flatten()
                .and_then(|run| store.pipeline_status(&run).ok())
                .map(|s| s.current_stage);
            let links = store.list_issue_tasks(&issue.key).map_err(err)?;
            to_value(
                guidance_for_issue(
                    &root,
                    &issue.product_id,
                    &issue.issue_type,
                    &issue.status,
                    stage.as_deref(),
                    &links,
                )
                .map_err(err)?,
            )?
        }
        Read::IssueForm => {
            let store = domain.store();
            let cfg = load_project_config(&root).unwrap_or_default();
            let mut products = list_products(&root).map_err(err)?;
            for p in store
                .list_issues()
                .map_err(err)?
                .into_iter()
                .map(|i| i.product_id)
                .filter(|p| !p.is_empty())
            {
                if !products.contains(&p) {
                    products.push(p);
                }
            }
            products.sort();
            products.dedup();
            let default_product = crate::workspace_readers::resolve_default_product(
                &root,
                &cfg.paths.default_product,
            )
            .or_else(|| products.first().cloned())
            .unwrap_or_default();
            let tasks = scan_product_tasks(&root, &default_product)
                .map(|g| {
                    g.nodes
                        .into_iter()
                        .map(|n| json!({"task_id": n.task_id, "title": n.title, "journey_stage": n.journey_stage}))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            json!({
                "default_product": default_product,
                "product_options": products,
                "pipeline_options": crate::workspace::list_installed_pipeline_names(&store.workspace),
                "default_pipeline_by_type": default_pipelines(&store.workspace, cfg.workflow.profile),
                "workflow_profile": cfg.workflow.profile.as_str(),
                "task_options": tasks,
            })
        }
        Read::RunNotes { run_id } => {
            let notes = domain
                .store()
                .stage_notes(&run_id, None, 100)
                .map_err(err)?;
            json!({ "run_id": run_id, "notes": notes.iter().map(|n| json!({
                "at": n.at, "stage": n.stage, "session": n.session_id, "body": n.body
            })).collect::<Vec<_>>() })
        }
        Read::DocContent { doc_id } => {
            let store = domain.store();
            let row = store.get_doc(&doc_id).map_err(err)?;
            let path = store.workspace.doc_path(&row.file_path);
            json!({
                "check_passed": store.check_doc(&doc_id).map(|c| c.passed).unwrap_or(false),
                "id": row.id, "title": row.title, "doc_type": row.doc_type, "status": row.status,
                "file_path": path.display().to_string(),
                "body": std::fs::read_to_string(&path).unwrap_or_default(),
            })
        }
        Read::SessionHeartbeat { id } => {
            let s = domain.store_mut().heartbeat_session(&id).map_err(err)?;
            json!({ "session_id": s.id, "label": s.label, "last_seen_at": s.last_seen_at })
        }
        Read::Activity { run, issue, limit } => {
            let rows = domain
                .store()
                .activity(run.as_deref(), issue.as_deref(), limit)
                .map_err(err)?;
            json!({ "activity": rows.iter().map(|a| json!({
                "id": a.id, "at": a.at, "actor": a.actor, "issue_key": a.issue_key,
                "run_id": a.run_id, "stage": a.stage, "action": a.action, "payload": a.payload,
            })).collect::<Vec<_>>() })
        }
        Read::Products => json!({ "products": list_products(&root).map_err(err)? }),
        Read::ProductHealth { product } => {
            to_value(scan_product_health(&root, &product).map_err(err)?)?
        }
        Read::ProjectConfig => {
            json!({ "config": to_value(load_project_config(&root).map_err(err)?)? })
        }
        Read::SaveProjectConfig { patch } => {
            let mut cfg = to_value(load_project_config(&root).map_err(err)?)?;
            merge(&mut cfg, &patch);
            let cfg: crate::project_config::ProjectConfig = serde_json::from_value(cfg)
                .map_err(|e| bad_request("config", format!("invalid project config: {e}")))?;
            save_project_config(&root, &cfg).map_err(err)?;
            if cfg.workflow.sync_agents_md {
                sync_agents_md(&root, &cfg).map_err(err)?;
            }
            json!({ "config": to_value(&cfg)? })
        }
        Read::ProjectContext => {
            let path = crate::project_context::project_context_path(&root);
            json!({
                "path": path.display().to_string(),
                "exists": path.is_file(),
                "content": crate::project_context::load_project_context(&root).unwrap_or_default(),
            })
        }
        Read::TaskGraph { product, mermaid } => {
            let graph = match &product {
                Some(p) => scan_product_tasks(&root, p).map_err(err)?,
                None => scan_tasks(&root.join("products")).map_err(err)?,
            };
            if mermaid {
                json!({ "mermaid": task_graph_mermaid(&graph) })
            } else {
                to_value(graph)?
            }
        }
        Read::ViewProducts => json!({
            "products": crate::product_map::overview(&root, &domain.store().workspace.state)
                .map_err(err)?,
        }),
        Read::TaskFile { id, product } => {
            to_value(read_task(&root, &id, product.as_deref()).map_err(err)?)?
        }
        Read::IntentFile { product, file } => {
            to_value(read_intent_file(&root, &product, &file).map_err(err)?)?
        }
        Read::SpecSearch { query, limit } => {
            to_value(crate::specs::find(&root, &query, limit).map_err(crate::workspace::ws_err)?)?
        }
        Read::Records { product } => json!({
            "records": to_value(crate::specs::records(&root, &product).map_err(crate::workspace::ws_err)?)?,
        }),
        Read::RecordFiles { product, id } => json!({
            "records": to_value(crate::specs::open_source(&root, &product, &id).map_err(crate::workspace::ws_err)?)?,
        }),
        Read::TelemetryRun { run_id } => json!({
            "report": to_value(telemetry::report_run(&root, &run_id))?,
            "spans": to_value(telemetry::read_wal_lines(&root, &run_id))?,
        }),
    };
    Ok(ok(v))
}

/// Shallow-recursive JSON merge (`PUT /v1/project/config` patches).
fn merge(base: &mut Value, patch: &Value) {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                merge(b.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
        (b, p) => *b = p.clone(),
    }
}

/// Per issue type: the pack's own default, else the workflow profile's when
/// the pack has that pipeline.
fn default_pipelines(
    workspace: &crate::Workspace,
    profile: crate::project_config::WorkflowProfile,
) -> std::collections::BTreeMap<String, String> {
    let known = crate::workspace::list_installed_pipeline_names(workspace);
    let mut out = crate::project_config::default_pipelines_by_type(profile);
    if let Ok(manifest) = crate::packs::selected(workspace, None).and_then(|p| p.manifest()) {
        out.extend(manifest.default_pipelines);
    }
    out.retain(|_, name| known.contains(name));
    out
}
