//! UI views (`/v1/views/...`): the structured shapes the web UI pages render,
//! built from the same store (formerly the desktop IPC DTOs).

use serde_json::{json, Value};
use storage::WorkspaceStore;

use crate::workspace::LocalWorkspace;
use crate::{CliError, WorkspaceDomain};

fn err(e: impl std::fmt::Display) -> CliError {
    CliError::actionable("pipeline", "workspace", "check the request", e.to_string())
}

/// What one issue has to do with others.
fn relations(store: &LocalWorkspace) -> Result<impl Fn(&str) -> (Value, Value), CliError> {
    let topics = crate::topics::list(store).map_err(err)?;
    let dependencies = store.read(|db| db.list_issue_dependencies()).map_err(err)?;
    Ok(move |key: &str| {
        let mut open = topics.iter().filter(|t| !t.closed);
        let topic = open
            .find(|t| t.member(key).is_some())
            .map(|t| json!({"id": t.id, "title": t.title}));
        let after = dependencies.iter().find(|d| d.issue == key);
        (json!(topic), json!(after.map_or(&[][..], |d| &d.on)))
    })
}

fn issue_json(
    store: &LocalWorkspace,
    row: &storage::IssueRow,
    links: &[storage::IssueTaskLink],
    (topic, after): (Value, Value),
) -> Value {
    let links: Vec<Value> = links
        .iter()
        .map(|l| {
            json!({"role": l.role, "task_id": l.task_id, "proposed_title": l.proposed_title,
                   "journey_stage": l.journey_stage, "source": l.source})
        })
        .collect();
    json!({
        "key": row.key, "title": row.title, "issue_type": row.issue_type, "priority": row.priority,
        "status": row.status, "product_id": row.product_id, "pipeline": row.pipeline,
        "description": row.description, "scope": row.scope,
        "task_links": links, "topic": topic, "depends_on": after,
        "active_run_id": store.active_run_id(&row.key).ok().flatten(),
        "run_ids": store.run_ids_for_issue(&row.key),
    })
}

pub fn issue(store: &LocalWorkspace, row: storage::IssueRow) -> Result<Value, CliError> {
    let links = store.list_issue_tasks(&row.key).map_err(err)?;
    Ok(issue_json(store, &row, &links, relations(store)?(&row.key)))
}

pub fn issues(store: &LocalWorkspace) -> Result<Value, CliError> {
    let rows = store.list_issues().map_err(err)?;
    // By issue, so each one's are together.
    let links = store.read(|db| db.all_issue_tasks()).map_err(err)?;
    let related = relations(store)?;
    let places = crate::board::place(store).map_err(err)?;
    let list: Vec<Value> = rows
        .iter()
        .map(|r| {
            let from = links.partition_point(|l| l.issue_key < r.key);
            let mine = &links[from..];
            let to = mine.partition_point(|l| l.issue_key == r.key);
            let mut issue = issue_json(store, r, &mine[..to], related(&r.key));
            if let Some(place) = places.get(&r.key) {
                issue["column"] = json!(place.column);
                issue["waits_for"] = json!(place.waits_for);
            }
            issue
        })
        .collect();
    Ok(json!({ "issues": list }))
}

fn doc(d: &storage::DocumentRow, store: &LocalWorkspace) -> Value {
    json!({"id": d.id, "doc_type": d.doc_type, "title": d.title, "status": d.status,
           "file_path": store.workspace.doc_path(&d.file_path).display().to_string()})
}

pub fn run_docs(store: &LocalWorkspace, run_id: &str) -> Result<Value, CliError> {
    let docs = store.list_docs(Some(run_id)).map_err(err)?;
    Ok(json!({ "docs": docs.iter().map(|d| doc(d, store)).collect::<Vec<_>>() }))
}

pub fn run(store: &LocalWorkspace, run_id: &str) -> Result<Value, CliError> {
    let snap = store.pipeline_status(run_id).map_err(err)?;
    let session = store.load_run_session(run_id).map_err(err)?;
    let docs = store.list_docs(Some(run_id)).map_err(err)?;
    let run_row = store.run_row(run_id).map_err(err)?;
    let evidence = crate::workspace::load_evidence(&store.workspace, run_id);
    let stages: Vec<Value> = session
        .pipeline
        .stages
        .iter()
        .enumerate()
        .map(|(i, def)| {
            let state = session
                .stages
                .get(i)
                .map(|s| crate::workspace::stage_status_name(s.status))
                .unwrap_or("blocked");
            let skills: Vec<String> = def.skill_names().into_iter().map(str::to_string).collect();
            let stage_docs: Vec<Value> = docs
                .iter()
                .filter(|d| skills.contains(&d.doc_type))
                .map(|d| doc(d, store))
                .collect();
            let claim = store.stage_claim(run_id, &def.name).ok().flatten();
            let checks: Vec<Value> = evidence
                .checks
                .iter()
                .filter(|c| c.stage == def.name)
                .map(|c| serde_json::to_value(c).unwrap_or(Value::Null))
                .collect();
            json!({
                "name": def.name, "state": state, "skills": skills, "description": def.description,
                "depends_on": def.depends_on, "documents": stage_docs,
                "requires_approval": def.requires_approval, "promotes": def.promotes,
                "checks": checks,
                "gates": def.gate.iter().filter_map(|g| g.check_name()).collect::<Vec<_>>(),
                "claimed_by": claim.as_ref().map(|(c, _)| c.session_id.clone()),
                "claimed_by_label": claim.as_ref().map(|(_, l)| l.clone()),
                "lease_expires_at": claim.map(|(c, _)| c.expires_at),
            })
        })
        .collect();
    Ok(json!({
        "id": run_id,
        "pipeline_name": snap.pipeline_name,
        "issue_key": store.issue_key_for_run(run_id).unwrap_or_default(),
        "run_status": snap.run_status,
        "current_stage": snap.current_stage,
        "worktree_path": run_row.as_ref().and_then(|r| r.worktree_path.clone()),
        "branch": run_row.as_ref().and_then(|r| r.branch.clone()),
        "base_sha": run_row.map(|r| r.base_sha),
        "stages": stages,
    }))
}

pub fn projects() -> Result<Value, CliError> {
    let cfg = crate::global_config::list_projects().map_err(err)?;
    let default = cfg.default_project.clone();
    let mut list: Vec<Value> = cfg
        .projects
        .into_iter()
        .map(|e| {
            json!({
                "is_default": default.as_deref() == Some(e.path.as_str()),
                "is_valid": crate::global_config::is_valid_workspace_path(&e.path),
                "name": e.name, "path": e.path, "last_opened_at": e.last_opened_at,
            })
        })
        .collect();
    list.sort_by(|a, b| {
        b["last_opened_at"]
            .as_i64()
            .cmp(&a["last_opened_at"].as_i64())
            .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
    });
    Ok(json!({
        "projects": list,
        "default_path": default,
        "global_config_path": crate::global_config::global_config_path().map_err(err)?.display().to_string(),
    }))
}

pub fn workspace(domain: &WorkspaceDomain) -> Result<Value, CliError> {
    let root = domain.workspace_root();
    let store = domain.store();
    let prov =
        crate::workspace::binary_provenance_for(root, domain.workspace_source()).map_err(err)?;
    let name = crate::global_config::list_projects()
        .ok()
        .and_then(|c| {
            c.projects
                .into_iter()
                .find(|p| p.path == root.display().to_string())
        })
        .map(|p| p.name)
        .unwrap_or_else(|| crate::global_config::derive_project_name(root));
    Ok(json!({
        "root": root.display().to_string(),
        "project_name": name,
        "workspace_id": store.workspace.workspace_id(),
        "state_path": store.workspace.state.display().to_string(),
        "storage_backend": store.backend_description(),
        "binary_match": prov.current_workspace_binary_match,
        "executable_path": prov.executable_path,
        "team": store.remote().map(|r| json!({
            "url": r.base(),
            "latency_ms": r.latency().map(|d| d.as_millis() as u64),
        })),
        "cli_version": env!("CARGO_PKG_VERSION"),
    }))
}

/// Active sessions page (ADR-038 Decision 9): sessions with their claims and
/// heartbeat, plus the active runs with worktree and claim, what was closed
/// lately and the last acceptance.
pub fn sessions(store: &LocalWorkspace) -> Result<Value, CliError> {
    let (sessions, claims) = store.session_overview().map_err(err)?;
    let report = store.context_report(None).map_err(err)?;
    let list: Vec<Value> = sessions
        .iter()
        .map(|s| {
            let held: Vec<Value> = claims
                .iter()
                .filter(|c| c.session_id == s.id)
                .map(|c| json!({"run_id": c.run_id, "stage": c.stage, "claimed_at": c.claimed_at, "expires_at": c.expires_at}))
                .collect();
            json!({"id": s.id, "label": s.label, "owner": s.owner, "host": s.host, "pid": s.pid,
                   "started_at": s.started_at, "last_seen_at": s.last_seen_at, "claims": held})
        })
        .collect();
    Ok(json!({
        "sessions": list,
        "active_runs": serde_json::to_value(report.active).map_err(err)?,
        "recently_closed": serde_json::to_value(report.recently_closed).map_err(err)?,
        "acceptance": serde_json::to_value(report.acceptance).map_err(err)?,
    }))
}
