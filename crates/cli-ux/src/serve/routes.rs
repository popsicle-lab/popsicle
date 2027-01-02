//! HTTP API v1 routes (RFC-0002 endpoint table).
//!
//! A request becomes either a CLI [`Command`] (run through the same
//! `exec::execute` as the CLI, CollabI13) or a [`Read`] for the reads the
//! desktop UI did without a CLI command. [`request_for`] is the inverse used by
//! `--server` client mode.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use storage::machines::Acceptance;
use storage::resources::ExecutorKind;

use crate::cache::CacheAction;
use crate::check_cli::{CheckAction, For};
use crate::coordination_cli::{Choice, CoordinationAction};
use crate::machine::MachineAction;
use crate::metrics_cli::MetricsAction;
use crate::packs::PackAction;
use crate::queue::QueueAction;
use crate::ssh_view::Ssh;
use crate::topic_cli::TopicAction;
use crate::IssueEdit;
use crate::{AdminCommand, CliError, Command, OutputFormat};

/// Every route: `(method, path template)`; `openapi.yaml` must list exactly these.
pub const ROUTES: &[(&str, &str)] = &[
    ("GET", "/v1/capabilities"),
    ("GET", "/v1/doctor"),
    ("GET", "/v1/project"),
    ("GET", "/v1/projects"),
    ("POST", "/v1/projects"),
    ("DELETE", "/v1/projects/{name}"),
    ("POST", "/v1/projects/default"),
    ("GET", "/v1/machines"),
    ("POST", "/v1/machines"),
    ("GET", "/v1/machines/{id}"),
    ("POST", "/v1/machines/{id}/name"),
    ("POST", "/v1/machines/{id}/acceptance"),
    ("POST", "/v1/machines/{id}/project"),
    ("DELETE", "/v1/machines/{id}/project"),
    ("POST", "/v1/machines/{id}/capacity"),
    ("POST", "/v1/machines/{id}/executors"),
    ("DELETE", "/v1/machines/{id}/executors/{name}"),
    ("POST", "/v1/machines/{id}/pools/{pool}"),
    ("DELETE", "/v1/machines/{id}/pools/{pool}"),
    ("GET", "/v1/checks/{name}/machines"),
    ("GET", "/v1/queue"),
    ("GET", "/v1/cache"),
    ("POST", "/v1/cache/clean"),
    ("GET", "/v1/packs"),
    ("GET", "/v1/next"),
    ("GET", "/v1/mainline"),
    ("GET", "/v1/metrics"),
    ("GET", "/v1/metrics/packs"),
    ("GET", "/v1/decisions"),
    ("POST", "/v1/decisions"),
    ("GET", "/v1/decisions/{id}"),
    ("POST", "/v1/decisions/{id}/answer"),
    ("POST", "/v1/decisions/{id}/shelve"),
    ("POST", "/v1/decisions/{id}/resume"),
    ("GET", "/v1/events"),
    ("GET", "/v1/wrapup/{target}"),
    ("GET", "/v1/products/{id}/traces"),
    ("GET", "/v1/checks/{name}/external"),
    ("POST", "/v1/checks/{name}/external"),
    ("GET", "/v1/topics"),
    ("POST", "/v1/topics"),
    ("GET", "/v1/topics/{id}"),
    ("POST", "/v1/topics/{id}/close"),
    ("POST", "/v1/topics/{id}/verify"),
    ("POST", "/v1/topics/{id}/issues/{key}"),
    ("DELETE", "/v1/topics/{id}/issues/{key}"),
    ("POST", "/v1/issues/{key}/dependencies"),
    ("GET", "/v1/worktrees"),
    ("POST", "/v1/worktrees/holder"),
    ("POST", "/v1/packs"),
    ("DELETE", "/v1/packs/{id}"),
    ("POST", "/v1/packs/{id}/update"),
    ("POST", "/v1/pack-choice"),
    ("PATCH", "/v1/issues/{key}"),
    ("GET", "/v1/runs/{id}/step"),
    ("GET", "/v1/queue/{id}"),
    ("GET", "/v1/queue/{id}/log"),
    ("GET", "/v1/queue/{id}/result"),
    ("POST", "/v1/queue/{id}/cancel"),
    ("POST", "/v1/queue/{id}/retry"),
    ("GET", "/v1/issues"),
    ("POST", "/v1/issues"),
    ("GET", "/v1/issues/{key}"),
    ("GET", "/v1/issues/{key}/guidance"),
    ("POST", "/v1/issues/{key}/start"),
    ("POST", "/v1/issues/{key}/close"),
    ("POST", "/v1/issues/{key}/tasks"),
    ("GET", "/v1/issue-form"),
    ("GET", "/v1/runs/{id}"),
    ("GET", "/v1/runs/{id}/next"),
    ("POST", "/v1/runs/{id}/stages/{stage}/claim"),
    ("DELETE", "/v1/runs/{id}/stages/{stage}/claim"),
    ("POST", "/v1/runs/{id}/stages/{stage}/complete"),
    ("GET", "/v1/runs/{id}/notes"),
    ("POST", "/v1/runs/{id}/notes"),
    ("GET", "/v1/runs/{id}/docs"),
    ("GET", "/v1/docs"),
    ("POST", "/v1/docs"),
    ("GET", "/v1/docs/{id}"),
    ("GET", "/v1/docs/{id}/content"),
    ("POST", "/v1/docs/{id}/check"),
    ("GET", "/v1/sessions"),
    ("POST", "/v1/sessions"),
    ("DELETE", "/v1/sessions/{id}"),
    ("POST", "/v1/sessions/{id}/heartbeat"),
    ("GET", "/v1/activity"),
    ("GET", "/v1/products"),
    ("GET", "/v1/products/{id}/health"),
    ("POST", "/v1/products/{id}/pin"),
    ("GET", "/v1/products/{id}/changes"),
    ("GET", "/v1/project/config"),
    ("PUT", "/v1/project/config"),
    ("GET", "/v1/project/context"),
    ("GET", "/v1/context"),
    ("GET", "/v1/graph/tasks"),
    ("GET", "/v1/views/products"),
    ("GET", "/v1/products/{id}/map"),
    ("GET", "/v1/products/{id}/records"),
    ("GET", "/v1/specs/search"),
    ("GET", "/v1/files/task"),
    ("GET", "/v1/files/intent"),
    ("GET", "/v1/files/records"),
    ("POST", "/v1/telemetry/events"),
    ("GET", "/v1/telemetry/runs/{id}"),
    ("POST", "/v1/tools/{tool}"),
    ("GET", "/v1/ws"),
    ("GET", "/v1/views/workspace"),
    ("GET", "/v1/views/projects"),
    ("GET", "/v1/views/issues"),
    ("GET", "/v1/views/issues/{key}"),
    ("GET", "/v1/views/runs/{id}"),
    ("GET", "/v1/views/runs/{id}/docs"),
    ("GET", "/v1/views/sessions"),
    ("GET", "/v1/views/inbox"),
    ("GET", "/v1/views/workspaces"),
    ("POST", "/v1/workspaces/{id}/prune"),
];

fn check_for(run: Option<String>, topic: Option<String>) -> Result<For, CliError> {
    match (run, topic) {
        (Some(run), None) => Ok(For::Run(run)),
        (None, Some(topic)) => Ok(For::Topic(topic)),
        _ => Err(bad_request("run", "give either `run` or `topic`")),
    }
}

/// Reads with no CLI command (former desktop IPC reads), served from the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    Capabilities,
    IssueGuidance {
        key: String,
    },
    IssueForm,
    RunNotes {
        run_id: String,
    },
    DocContent {
        doc_id: String,
    },
    SessionHeartbeat {
        id: String,
    },
    Activity {
        run: Option<String>,
        issue: Option<String>,
        limit: usize,
    },
    Products,
    ProductHealth {
        product: String,
    },
    ProjectConfig,
    SaveProjectConfig {
        patch: Value,
    },
    ProjectContext,
    TaskGraph {
        product: Option<String>,
        mermaid: bool,
    },
    ViewProducts,
    TaskFile {
        id: String,
        product: Option<String>,
    },
    IntentFile {
        product: String,
        file: String,
    },
    SpecSearch {
        query: String,
        limit: usize,
    },
    Records {
        product: String,
    },
    RecordFiles {
        product: String,
        id: String,
    },
    TelemetryRun {
        run_id: String,
    },
    /// `POST /v1/projects` with `init: true`: bootstrap the directory, then register it.
    InitProject {
        path: String,
        name: Option<String>,
    },
    /// `POST /v1/projects` with `open: true`: register (if needed) and record it as
    /// opened now — the web workspace switcher (ADR-041 D4).
    OpenProject {
        path: String,
    },
    ViewWorkspace,
    ViewProjects,
    ViewIssues,
    ViewIssue {
        key: String,
    },
    ViewRun {
        run_id: String,
    },
    ViewRunDocs {
        run_id: String,
    },
    ViewSessions,
    ViewInbox,
    ViewWorkspaces,
    PruneWorkspace {
        workspace_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Command(Command),
    Read(Read),
}

pub(crate) fn bad_request(object: &str, message: impl Into<String>) -> CliError {
    CliError::actionable(
        "invalid-args",
        object,
        "see GET /v1/capabilities and RFC-0002",
        message,
    )
}

/// For a command that `--server` cannot send.
fn here_only() -> CliError {
    CliError::actionable(
        "invalid-args",
        "--server",
        "run this command without --server (it acts on the local machine)",
        "this command has no HTTP API equivalent",
    )
}

fn ssh(value: Option<String>) -> Result<Ssh, CliError> {
    Ssh::of_query(value.as_deref())
        .ok_or_else(|| bad_request("ssh", "`ssh` is `look`, `cached` or `none`"))
}

fn not_found(method: &str, path: &str) -> CliError {
    CliError::actionable(
        "not-found",
        path,
        "see the endpoint table in crates/api-spec/openapi.yaml",
        format!("no route {method} {path}"),
    )
}

fn s(body: &Value, key: &str) -> Option<String> {
    body.get(key).and_then(|v| v.as_str()).map(str::to_string)
}

fn req(body: &Value, key: &str) -> Result<String, CliError> {
    s(body, key)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| bad_request(key, format!("body field `{key}` is required")))
}

fn b(body: &Value, key: &str) -> bool {
    body.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn list(body: &Value, key: &str) -> Vec<String> {
    body.get(key)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Resolve one request to an endpoint.
pub fn resolve(
    method: &str,
    path: &str,
    query: &BTreeMap<String, String>,
    body: &Value,
) -> Result<Endpoint, CliError> {
    use Endpoint::{Command as C, Read as R};
    let owned: Vec<String> = path
        .trim_end_matches('/')
        .split('/')
        .skip(1)
        .map(urldecode)
        .collect();
    let seg: Vec<&str> = owned.iter().map(String::as_str).collect();
    let q = |k: &str| query.get(k).filter(|v| !v.is_empty()).cloned();
    let mermaid = q("format").as_deref() == Some("mermaid");
    let ep = match (method, seg.as_slice()) {
        ("GET", ["v1", "capabilities"]) => R(Read::Capabilities),
        ("GET", ["v1", "doctor"]) => C(Command::Doctor {
            format: OutputFormat::Json,
        }),
        ("GET", ["v1", "project"]) => C(Command::ProjectCurrent),
        ("GET", ["v1", "projects"]) => C(Command::ProjectList),
        ("POST", ["v1", "projects"]) if b(body, "open") => R(Read::OpenProject {
            path: req(body, "path")?,
        }),
        ("POST", ["v1", "projects"]) if b(body, "init") => R(Read::InitProject {
            path: req(body, "path")?,
            name: s(body, "name"),
        }),
        ("GET", ["v1", "views", "workspace"]) => R(Read::ViewWorkspace),
        ("GET", ["v1", "views", "projects"]) => R(Read::ViewProjects),
        ("GET", ["v1", "views", "issues"]) => R(Read::ViewIssues),
        ("GET", ["v1", "views", "issues", key]) => R(Read::ViewIssue {
            key: key.to_string(),
        }),
        ("GET", ["v1", "views", "runs", id]) => R(Read::ViewRun {
            run_id: id.to_string(),
        }),
        ("GET", ["v1", "views", "runs", id, "docs"]) => R(Read::ViewRunDocs {
            run_id: id.to_string(),
        }),
        ("GET", ["v1", "views", "sessions"]) => R(Read::ViewSessions),
        ("GET", ["v1", "views", "inbox"]) => R(Read::ViewInbox),
        ("GET", ["v1", "views", "workspaces"]) => R(Read::ViewWorkspaces),
        ("POST", ["v1", "workspaces", id, "prune"]) => R(Read::PruneWorkspace {
            workspace_id: id.to_string(),
        }),
        ("POST", ["v1", "projects"]) => C(Command::ProjectAdd {
            path: req(body, "path")?,
            name: s(body, "name"),
        }),
        ("POST", ["v1", "projects", "default"]) => C(Command::ProjectUse {
            target: req(body, "target")?,
        }),
        ("DELETE", ["v1", "projects", name]) => C(Command::ProjectRemove {
            name: name.to_string(),
            purge: q("purge").as_deref() == Some("true"),
        }),
        ("GET", ["v1", "machines"]) => C(Command::Machine(MachineAction::List {
            ssh: ssh(q("ssh"))?,
        })),
        ("POST", ["v1", "machines"]) => C(Command::Machine(MachineAction::Register {
            name: s(body, "name"),
        })),
        ("GET", ["v1", "machines", id]) => C(Command::Machine(MachineAction::Show {
            machine: Some(id.to_string()),
        })),
        ("POST", ["v1", "machines", id, "name"]) => C(Command::Machine(MachineAction::Rename {
            machine: Some(id.to_string()),
            name: req(body, "name")?,
        })),
        ("POST", ["v1", "machines", id, "acceptance"]) => {
            let state = req(body, "state")?;
            C(Command::Machine(MachineAction::SetAcceptance {
                machine: Some(id.to_string()),
                acceptance: Acceptance::parse(&state).ok_or_else(|| {
                    bad_request("state", "`state` is accepting, paused or retired")
                })?,
                reason: s(body, "reason"),
            }))
        }
        ("POST", ["v1", "machines", id, "project"]) => C(Command::Machine(MachineAction::Link {
            machine: Some(id.to_string()),
        })),
        ("DELETE", ["v1", "machines", id, "project"]) => {
            C(Command::Machine(MachineAction::Unlink {
                machine: Some(id.to_string()),
            }))
        }
        ("POST", ["v1", "machines", id, "capacity"]) => {
            let names = |key: &str| {
                body.get(key)
                    .filter(|v| v.is_array())
                    .map(|_| list(body, key))
            };
            C(Command::Machine(MachineAction::Configure {
                machine: Some(id.to_string()),
                slots: match body.get("slots").filter(|v| !v.is_null()) {
                    None => None,
                    Some(v) => Some(
                        v.as_u64()
                            .and_then(|n| u32::try_from(n).ok())
                            .filter(|n| *n > 0)
                            .ok_or_else(|| bad_request("slots", "`slots` is a number from 1"))?,
                    ),
                },
                roles: names("roles"),
                tools: names("tools"),
            }))
        }
        ("POST", ["v1", "machines", id, "executors"]) => {
            let kind = s(body, "kind").unwrap_or_else(|| "local".into());
            C(Command::Machine(MachineAction::AddExecutor {
                machine: Some(id.to_string()),
                name: req(body, "name")?,
                kind: ExecutorKind::parse(&kind)
                    .ok_or_else(|| bad_request("kind", "`kind` is local or github-actions"))?,
            }))
        }
        ("DELETE", ["v1", "machines", id, "executors", name]) => {
            C(Command::Machine(MachineAction::RemoveExecutor {
                machine: Some(id.to_string()),
                name: name.to_string(),
            }))
        }
        ("POST", ["v1", "machines", id, "pools", pool]) => {
            C(Command::Machine(MachineAction::AddToPool {
                machine: Some(id.to_string()),
                pool: pool.to_string(),
            }))
        }
        ("DELETE", ["v1", "machines", id, "pools", pool]) => {
            C(Command::Machine(MachineAction::RemoveFromPool {
                machine: Some(id.to_string()),
                pool: pool.to_string(),
            }))
        }
        ("GET", ["v1", "mainline"]) => C(Command::Mainline),
        ("GET", ["v1", "metrics"]) => {
            let days = q("days").map(|t| {
                t.parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| bad_request("days", "`days` is a number of days"))
            });
            C(Command::Metrics(MetricsAction::Report {
                days: days.transpose()?,
                product: q("product"),
            }))
        }
        ("GET", ["v1", "metrics", "packs"]) => C(Command::Metrics(MetricsAction::Packs)),
        ("GET", ["v1", "decisions"]) => C(Command::Coordination(CoordinationAction::Decisions)),
        ("POST", ["v1", "decisions"]) => C(Command::Coordination(CoordinationAction::Ask {
            question: req(body, "question")?,
            context: s(body, "context").unwrap_or_default(),
            options: list(body, "options"),
            issues: list(body, "issues"),
            topic: s(body, "topic"),
            not_blocking: b(body, "not_blocking"),
            supersedes: s(body, "supersedes"),
        })),
        ("GET", ["v1", "decisions", id]) => {
            C(Command::Coordination(CoordinationAction::Decision {
                id: id.to_string(),
            }))
        }
        ("POST", ["v1", "decisions", id, "answer"]) => {
            let option = body["option"].as_u64().and_then(|n| u32::try_from(n).ok());
            C(Command::Coordination(CoordinationAction::Answer {
                id: id.to_string(),
                choice: match (option, s(body, "other")) {
                    (Some(n), None) => Choice::Option(n),
                    (None, Some(text)) => Choice::Other(text),
                    _ => return Err(bad_request("option", "give either `option` or `other`")),
                },
                by: req(body, "by")?,
                reason: s(body, "reason").unwrap_or_default(),
            }))
        }
        ("POST", ["v1", "decisions", id, "shelve"]) => {
            C(Command::Coordination(CoordinationAction::Shelve {
                id: id.to_string(),
                reason: s(body, "reason").unwrap_or_default(),
                until: s(body, "until").unwrap_or_default(),
                until_issue: s(body, "until_issue"),
            }))
        }
        ("POST", ["v1", "decisions", id, "resume"]) => {
            C(Command::Coordination(CoordinationAction::Resume {
                id: id.to_string(),
            }))
        }
        ("GET", ["v1", "events"]) => {
            let number = |key: &str| -> Result<u64, CliError> {
                q(key).map_or(Ok(0), |t| {
                    t.parse()
                        .map_err(|_| bad_request(key, format!("`{key}` is a number")))
                })
            };
            C(Command::Coordination(CoordinationAction::Events {
                since: number("since")?,
                // A request does not keep the server busy for long.
                wait_secs: number("wait")?.min(25),
                mainline: q("mainline").as_deref() == Some("true"),
            }))
        }
        ("GET", ["v1", "wrapup", target]) => C(Command::Coordination(CoordinationAction::Wrapup {
            target: target.to_string(),
        })),
        ("GET", ["v1", "products", id, "traces"]) => C(Command::ProductTraces {
            product: id.to_string(),
        }),
        ("GET", ["v1", "checks", name, "external"]) => C(Command::Check(CheckAction::Results {
            check: name.to_string(),
            of: check_for(q("run"), q("topic"))?,
        })),
        ("POST", ["v1", "checks", name, "external"]) => C(Command::Check(CheckAction::Delegate {
            check: name.to_string(),
            of: check_for(s(body, "run"), s(body, "topic"))?,
        })),
        ("GET", ["v1", "next"]) => C(Command::Topic(TopicAction::Next {
            topic: q("topic"),
            product: q("product"),
        })),
        ("GET", ["v1", "topics"]) => C(Command::Topic(TopicAction::List)),
        ("POST", ["v1", "topics"]) => C(Command::Topic(TopicAction::Create {
            title: req(body, "title")?,
            description: s(body, "description").unwrap_or_default(),
            issues: list(body, "issues"),
        })),
        ("GET", ["v1", "topics", id]) => C(Command::Topic(TopicAction::Show {
            topic: id.to_string(),
        })),
        ("POST", ["v1", "topics", id, "close"]) => C(Command::Topic(TopicAction::Close {
            topic: id.to_string(),
        })),
        ("POST", ["v1", "topics", id, "verify"]) => C(Command::Topic(TopicAction::Verify {
            topic: id.to_string(),
            wait: b(body, "wait"),
        })),
        ("POST", ["v1", "topics", id, "issues", key]) => C(Command::Topic(TopicAction::Add {
            topic: id.to_string(),
            issue: key.to_string(),
            alone: b(body, "alone"),
        })),
        ("DELETE", ["v1", "topics", id, "issues", key]) => C(Command::Topic(TopicAction::Remove {
            topic: id.to_string(),
            issue: key.to_string(),
        })),
        ("POST", ["v1", "issues", key, "dependencies"]) => C(Command::Topic(TopicAction::Depend {
            issue: key.to_string(),
            on: list(body, "on"),
            remove: b(body, "remove"),
        })),
        ("GET", ["v1", "worktrees"]) => C(Command::Topic(TopicAction::Worktrees)),
        ("POST", ["v1", "worktrees", "holder"]) => C(Command::Topic(TopicAction::Take {
            run: req(body, "run")?,
        })),
        ("GET", ["v1", "packs"]) => C(Command::Pack(PackAction::List)),
        ("POST", ["v1", "packs"]) => C(Command::Pack(PackAction::Install {
            source: s(body, "source"),
            reference: s(body, "ref"),
        })),
        ("DELETE", ["v1", "packs", id]) => C(Command::Pack(PackAction::Remove {
            pack: id.to_string(),
        })),
        ("POST", ["v1", "packs", id, "update"]) => C(Command::Pack(PackAction::Update {
            name: id.to_string(),
        })),
        ("POST", ["v1", "pack-choice"]) => C(Command::Pack(PackAction::Use {
            pack: s(body, "pack"),
            issue: s(body, "issue"),
            topic: s(body, "topic"),
        })),
        ("PATCH", ["v1", "issues", key]) => {
            let edit = IssueEdit {
                title: s(body, "title"),
                description: s(body, "description"),
                priority: s(body, "priority"),
                scope: body
                    .get("scope")
                    .filter(|v| v.is_array())
                    .map(|_| list(body, "scope")),
            };
            if edit == IssueEdit::default()
                || edit.title.as_ref().is_some_and(|t| t.trim().is_empty())
            {
                return Err(bad_request(
                    "issue",
                    "give `title` (not empty), `description`, `priority` or `scope`",
                ));
            }
            C(Command::IssueEdit {
                key: key.to_string(),
                edit,
            })
        }
        ("GET", ["v1", "runs", id, "step"]) => C(Command::PipelineRead {
            run_id: id.to_string(),
            skill: q("skill"),
            doc: q("doc"),
            section: q("section"),
        }),
        ("GET", ["v1", "cache"]) => C(Command::Cache(CacheAction::Show)),
        ("POST", ["v1", "cache", "clean"]) => C(Command::Cache(CacheAction::Clean {
            dry_run: b(body, "dry_run"),
        })),
        ("GET", ["v1", "queue"]) => C(Command::Queue(QueueAction::List {
            limit: q("limit").and_then(|v| v.parse().ok()).unwrap_or(10),
            ssh: ssh(q("ssh"))?,
        })),
        ("GET", ["v1", "queue", id]) => C(Command::Queue(QueueAction::Show {
            job: id.to_string(),
        })),
        ("GET", ["v1", "queue", id, "log"]) => C(Command::Queue(QueueAction::Log {
            job: id.to_string(),
            attempt: q("attempt").and_then(|v| v.parse().ok()),
            bytes: crate::queue::log_bytes(q("bytes").and_then(|v| v.parse().ok())),
        })),
        ("GET", ["v1", "queue", id, "result"]) => C(Command::Queue(QueueAction::Wait {
            job: id.to_string(),
            timeout_secs: q("timeout").and_then(|v| v.parse().ok()),
        })),
        ("POST", ["v1", "queue", id, "cancel"]) => C(Command::Queue(QueueAction::Cancel {
            job: id.to_string(),
        })),
        ("POST", ["v1", "queue", id, "retry"]) => C(Command::Queue(QueueAction::Retry {
            job: id.to_string(),
        })),
        ("GET", ["v1", "checks", name, "machines"]) => C(Command::Machine(MachineAction::Fit {
            check: name.to_string(),
        })),
        ("GET", ["v1", "issues"]) => C(Command::IssueList),
        ("POST", ["v1", "issues"]) => C(Command::IssueCreate {
            issue_type: req(body, "type")?,
            title: req(body, "title")?,
            product_id: s(body, "product").unwrap_or_default(),
            pipeline: s(body, "pipeline"),
            priority: s(body, "priority").unwrap_or_else(|| "medium".into()),
            description: s(body, "description").unwrap_or_default(),
            linked_task_ids: list(body, "tasks"),
            proposed_tasks: body
                .get("proposed_tasks")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|t| Some((s(t, "title")?, s(t, "journey"))))
                        .collect()
                })
                .unwrap_or_default(),
            relations: Box::new(crate::IssueRelations {
                topic: s(body, "topic"),
                after: list(body, "after"),
                scope: list(body, "scope"),
            }),
        }),
        ("GET", ["v1", "issues", key]) => C(Command::IssueShow {
            key: key.to_string(),
        }),
        ("GET", ["v1", "issues", key, "guidance"]) => R(Read::IssueGuidance {
            key: key.to_string(),
        }),
        ("POST", ["v1", "issues", key, "start"]) => C(Command::IssueStart {
            key: key.to_string(),
            spec_id: String::new(),
            pipeline: s(body, "pipeline").unwrap_or_default(),
            worktree: b(body, "worktree").then(|| s(body, "path").unwrap_or_default()),
        }),
        ("POST", ["v1", "issues", key, "close"]) => C(Command::IssueClose {
            key: key.to_string(),
            no_run: s(body, "no_run"),
        }),
        ("POST", ["v1", "issues", key, "tasks"]) => C(Command::IssueLink {
            key: key.to_string(),
            linked_task_ids: list(body, "tasks"),
            replace: b(body, "replace"),
            drop_proposed: b(body, "drop_proposed"),
        }),
        ("GET", ["v1", "issue-form"]) => R(Read::IssueForm),
        ("GET", ["v1", "runs", id]) => C(Command::PipelineStatus {
            run_id: id.to_string(),
        }),
        ("GET", ["v1", "runs", id, "next"]) => C(Command::PipelineNext {
            run_id: id.to_string(),
        }),
        ("POST", ["v1", "runs", id, "stages", stage, "claim"]) => C(Command::StageClaim {
            run_id: id.to_string(),
            stage: stage.to_string(),
        }),
        ("DELETE", ["v1", "runs", id, "stages", stage, "claim"]) => C(Command::StageRelease {
            run_id: id.to_string(),
            stage: stage.to_string(),
        }),
        ("POST", ["v1", "runs", id, "stages", stage, "complete"]) => C(Command::StageComplete {
            stage: stage.to_string(),
            run_id: id.to_string(),
            confirm: b(body, "confirm"),
            no_reuse: b(body, "no_reuse"),
            wait: b(body, "wait"),
        }),
        ("GET", ["v1", "runs", id, "notes"]) => R(Read::RunNotes {
            run_id: id.to_string(),
        }),
        ("POST", ["v1", "runs", id, "notes"]) => C(Command::RunNote {
            run_id: id.to_string(),
            text: req(body, "text")?,
        }),
        ("GET", ["v1", "runs", id, "docs"]) => C(Command::DocList {
            run_id: Some(id.to_string()),
        }),
        ("GET", ["v1", "docs"]) => C(Command::DocList { run_id: q("run") }),
        ("POST", ["v1", "docs"]) => C(Command::DocCreate {
            skill: req(body, "skill")?,
            title: req(body, "title")?,
            run_id: req(body, "run")?,
        }),
        ("GET", ["v1", "docs", id]) => C(Command::DocShow {
            doc_id: id.to_string(),
        }),
        ("GET", ["v1", "docs", id, "content"]) => R(Read::DocContent {
            doc_id: id.to_string(),
        }),
        ("POST", ["v1", "docs", id, "check"]) => C(Command::DocCheck {
            doc_id: id.to_string(),
        }),
        ("GET", ["v1", "sessions"]) => C(Command::SessionList),
        ("POST", ["v1", "sessions"]) => C(Command::SessionStart {
            label: s(body, "label").unwrap_or_default(),
        }),
        ("DELETE", ["v1", "sessions", id]) => C(Command::SessionEnd {
            session: Some(id.to_string()),
        }),
        ("POST", ["v1", "sessions", id, "heartbeat"]) => {
            R(Read::SessionHeartbeat { id: id.to_string() })
        }
        ("GET", ["v1", "activity"]) => R(Read::Activity {
            run: q("run"),
            issue: q("issue"),
            limit: q("limit").and_then(|l| l.parse().ok()).unwrap_or(50),
        }),
        ("GET", ["v1", "products"]) => R(Read::Products),
        ("GET", ["v1", "products", id, "health"]) => R(Read::ProductHealth {
            product: id.to_string(),
        }),
        ("POST", ["v1", "products", id, "pin"]) => C(Command::ProductPin {
            product: id.to_string(),
            sha: s(body, "sha"),
        }),
        ("GET", ["v1", "products", id, "map"]) => C(Command::ProductMap {
            product: Some(id.to_string()),
        }),
        ("GET", ["v1", "products", id, "changes"]) => C(Command::ProductChanges {
            product: id.to_string(),
            base: q("base"),
            head: q("head"),
            run_id: q("run"),
            language: q("lang"),
        }),
        ("GET", ["v1", "project", "config"]) => R(Read::ProjectConfig),
        ("PUT", ["v1", "project", "config"]) => R(Read::SaveProjectConfig {
            patch: body.clone(),
        }),
        ("GET", ["v1", "project", "context"]) => R(Read::ProjectContext),
        ("GET", ["v1", "context"]) => C(Command::Context {
            product: q("product"),
        }),
        ("GET", ["v1", "graph", "tasks"]) => R(Read::TaskGraph {
            product: q("product"),
            mermaid,
        }),
        ("GET", ["v1", "views", "products"]) => R(Read::ViewProducts),
        ("GET", ["v1", "files", "task"]) => R(Read::TaskFile {
            id: q("id").ok_or_else(|| bad_request("id", "query `id` is required"))?,
            product: q("product"),
        }),
        ("GET", ["v1", "files", "records"]) => R(Read::RecordFiles {
            product: q("product").unwrap_or_default(),
            id: q("id").ok_or_else(|| bad_request("id", "query `id`, such as PDR-018"))?,
        }),
        ("GET", ["v1", "products", id, "records"]) => R(Read::Records {
            product: id.to_string(),
        }),
        ("GET", ["v1", "specs", "search"]) => R(Read::SpecSearch {
            query: q("q").ok_or_else(|| bad_request("q", "query `q`: what to look for"))?,
            limit: q("limit")
                .and_then(|v| v.parse().ok())
                .unwrap_or(30)
                .clamp(1, 500),
        }),
        ("GET", ["v1", "files", "intent"]) => R(Read::IntentFile {
            product: q("product")
                .ok_or_else(|| bad_request("product", "query `product` is required"))?,
            file: q("file").ok_or_else(|| bad_request("file", "query `file` is required"))?,
        }),
        ("POST", ["v1", "telemetry", "events"]) => {
            let mut args: BTreeMap<String, String> = body
                .as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| {
                            (
                                k.clone(),
                                v.as_str()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| v.to_string()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            args.insert("action".into(), "record".into());
            args.insert("format".into(), "json".into());
            C(Command::ToolRun {
                tool: "telemetry".into(),
                args,
            })
        }
        ("GET", ["v1", "telemetry", "runs", id]) => R(Read::TelemetryRun {
            run_id: id.to_string(),
        }),
        ("POST", ["v1", "tools", tool]) => C(Command::ToolRun {
            tool: tool.to_string(),
            args: body
                .get("args")
                .and_then(|v| v.as_object())
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| {
                            (
                                k.clone(),
                                v.as_str()
                                    .map(str::to_string)
                                    .unwrap_or_else(|| v.to_string()),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }),
        _ => return Err(not_found(method, path)),
    };
    Ok(ep)
}

/// `(method, path, query, body)` of an HTTP request.
pub type Request = (&'static str, String, BTreeMap<String, String>, Value);

/// `(method, path, query, body)` of a command for `--server` client mode; the
/// inverse of [`resolve`] for every command that has a route.
pub fn request_for(command: &Command) -> Result<Request, CliError> {
    let none = BTreeMap::new;
    let enc = |v: &str| urlencode(v);
    let r = match command {
        Command::Doctor { .. } => ("GET", "/v1/doctor".into(), none(), Value::Null),
        Command::ProjectCurrent => ("GET", "/v1/project".into(), none(), Value::Null),
        Command::ProjectList => ("GET", "/v1/projects".into(), none(), Value::Null),
        Command::ProjectAdd { path, name } => (
            "POST",
            "/v1/projects".into(),
            none(),
            json!({"path": path, "name": name}),
        ),
        Command::ProjectUse { target } => (
            "POST",
            "/v1/projects/default".into(),
            none(),
            json!({ "target": target }),
        ),
        Command::ProjectRemove { name, purge } => (
            "DELETE",
            format!("/v1/projects/{}", enc(name)),
            if *purge {
                BTreeMap::from([("purge".to_string(), "true".to_string())])
            } else {
                none()
            },
            Value::Null,
        ),
        Command::Machine(action) => {
            let at = |machine: &Option<String>, rest: &str| {
                let id = machine.as_deref().unwrap_or(crate::machine::LOCAL);
                format!("/v1/machines/{}{rest}", enc(id))
            };
            let (method, path, body) = match action {
                MachineAction::List { ssh } => {
                    let query = BTreeMap::from([("ssh".to_string(), ssh.query().to_string())]);
                    return Ok(("GET", "/v1/machines".into(), query, Value::Null));
                }
                MachineAction::AddSsh { .. }
                | MachineAction::RemoveSsh { .. }
                | MachineAction::ConfirmSsh { .. }
                | MachineAction::Snapshot => return Err(here_only()),
                MachineAction::Register { name } => {
                    ("POST", "/v1/machines".into(), json!({ "name": name }))
                }
                MachineAction::Show { machine } => ("GET", at(machine, ""), Value::Null),
                MachineAction::Rename { machine, name } => {
                    ("POST", at(machine, "/name"), json!({ "name": name }))
                }
                MachineAction::Link { machine } => ("POST", at(machine, "/project"), Value::Null),
                MachineAction::Unlink { machine } => {
                    ("DELETE", at(machine, "/project"), Value::Null)
                }
                MachineAction::SetAcceptance {
                    machine,
                    acceptance,
                    reason,
                } => (
                    "POST",
                    at(machine, "/acceptance"),
                    json!({ "state": acceptance, "reason": reason }),
                ),
                MachineAction::Configure {
                    machine,
                    slots,
                    roles,
                    tools,
                } => (
                    "POST",
                    at(machine, "/capacity"),
                    json!({ "slots": slots, "roles": roles, "tools": tools }),
                ),
                MachineAction::AddExecutor {
                    machine,
                    name,
                    kind,
                } => (
                    "POST",
                    at(machine, "/executors"),
                    json!({ "name": name, "kind": kind }),
                ),
                MachineAction::RemoveExecutor { machine, name } => (
                    "DELETE",
                    at(machine, &format!("/executors/{}", enc(name))),
                    Value::Null,
                ),
                MachineAction::AddToPool { machine, pool } => (
                    "POST",
                    at(machine, &format!("/pools/{}", enc(pool))),
                    Value::Null,
                ),
                MachineAction::RemoveFromPool { machine, pool } => (
                    "DELETE",
                    at(machine, &format!("/pools/{}", enc(pool))),
                    Value::Null,
                ),
                MachineAction::Fit { check } => (
                    "GET",
                    format!("/v1/checks/{}/machines", enc(check)),
                    Value::Null,
                ),
            };
            (method, path, none(), body)
        }
        Command::Mainline => ("GET", "/v1/mainline".into(), none(), Value::Null),
        Command::Metrics(action) => match action {
            MetricsAction::Report { days, product } => {
                let days = days.map(|d| ("days".to_string(), d.to_string()));
                let product = product.clone().map(|p| ("product".to_string(), p));
                (
                    "GET",
                    "/v1/metrics".into(),
                    days.into_iter().chain(product).collect(),
                    Value::Null,
                )
            }
            MetricsAction::Packs => ("GET", "/v1/metrics/packs".into(), none(), Value::Null),
            MetricsAction::Problem { .. } => {
                return Err(bad_request(
                    "problem",
                    "problem writes to a directory here; run it without --server",
                ))
            }
        },
        Command::ProductTraces { product } => (
            "GET",
            format!("/v1/products/{}/traces", enc(product)),
            none(),
            Value::Null,
        ),
        Command::Coordination(action) => {
            let at = |id: &str, rest: &str| format!("/v1/decisions/{}{rest}", enc(id));
            match action {
                CoordinationAction::Ask {
                    question,
                    context,
                    options,
                    issues,
                    topic,
                    not_blocking,
                    supersedes,
                } => (
                    "POST",
                    "/v1/decisions".into(),
                    none(),
                    json!({
                        "question": question, "context": context, "options": options,
                        "issues": issues, "topic": topic, "not_blocking": not_blocking,
                        "supersedes": supersedes,
                    }),
                ),
                CoordinationAction::Decisions => {
                    ("GET", "/v1/decisions".into(), none(), Value::Null)
                }
                CoordinationAction::Decision { id } => ("GET", at(id, ""), none(), Value::Null),
                CoordinationAction::Resume { id } => {
                    ("POST", at(id, "/resume"), none(), Value::Null)
                }
                CoordinationAction::Answer {
                    id,
                    choice,
                    by,
                    reason,
                } => {
                    let (option, other) = match choice {
                        Choice::Option(n) => (Some(n), None),
                        Choice::Other(text) => (None, Some(text)),
                    };
                    let body =
                        json!({ "option": option, "other": other, "by": by, "reason": reason });
                    ("POST", at(id, "/answer"), none(), body)
                }
                CoordinationAction::Shelve {
                    id,
                    reason,
                    until,
                    until_issue,
                } => (
                    "POST",
                    at(id, "/shelve"),
                    none(),
                    json!({ "reason": reason, "until": until, "until_issue": until_issue }),
                ),
                CoordinationAction::Events {
                    since,
                    wait_secs,
                    mainline,
                } => (
                    "GET",
                    "/v1/events".into(),
                    BTreeMap::from([
                        ("since".to_string(), since.to_string()),
                        ("wait".into(), wait_secs.to_string()),
                        ("mainline".into(), mainline.to_string()),
                    ]),
                    Value::Null,
                ),
                CoordinationAction::Wrapup { target } => (
                    "GET",
                    format!("/v1/wrapup/{}", enc(target)),
                    none(),
                    Value::Null,
                ),
            }
        }
        Command::Check(action) => {
            let (of, method, check) =
                match action {
                    // It is about the checkout it is called in.
                    CheckAction::Run { .. } => return Err(bad_request(
                        "check run",
                        "check run is about the checkout it is called in; run it without --server",
                    )),
                    CheckAction::Delegate { check, of } => (of, "POST", check),
                    CheckAction::Results { check, of } => (of, "GET", check),
                };
            let (key, id) = match of {
                For::Run(id) => ("run", id),
                For::Topic(id) => ("topic", id),
            };
            let path = format!("/v1/checks/{}/external", enc(check));
            if method == "GET" {
                (
                    method,
                    path,
                    BTreeMap::from([(key.to_string(), id.clone())]),
                    Value::Null,
                )
            } else {
                (method, path, none(), json!({ key: id }))
            }
        }
        Command::Topic(action) => {
            let at = |topic: &str, rest: &str| format!("/v1/topics/{}{rest}", enc(topic));
            let member = |topic: &str, issue: &str| at(topic, &format!("/issues/{}", enc(issue)));
            match action {
                TopicAction::Create {
                    title,
                    description,
                    issues,
                } => (
                    "POST",
                    "/v1/topics".into(),
                    none(),
                    json!({ "title": title, "description": description, "issues": issues }),
                ),
                TopicAction::List => ("GET", "/v1/topics".into(), none(), Value::Null),
                TopicAction::Show { topic } => ("GET", at(topic, ""), none(), Value::Null),
                TopicAction::Close { topic } => ("POST", at(topic, "/close"), none(), Value::Null),
                TopicAction::Verify { topic, wait } => (
                    "POST",
                    at(topic, "/verify"),
                    none(),
                    json!({ "wait": wait }),
                ),
                TopicAction::Add {
                    topic,
                    issue,
                    alone,
                } => (
                    "POST",
                    member(topic, issue),
                    none(),
                    json!({ "alone": alone }),
                ),
                TopicAction::Remove { topic, issue } => {
                    ("DELETE", member(topic, issue), none(), Value::Null)
                }
                TopicAction::Depend { issue, on, remove } => (
                    "POST",
                    format!("/v1/issues/{}/dependencies", enc(issue)),
                    none(),
                    json!({ "on": on, "remove": remove }),
                ),
                TopicAction::Next { topic, product } => (
                    "GET",
                    "/v1/next".into(),
                    [("topic", topic), ("product", product)]
                        .into_iter()
                        .filter_map(|(k, v)| Some((k.to_string(), v.clone()?)))
                        .collect(),
                    Value::Null,
                ),
                TopicAction::Worktrees => ("GET", "/v1/worktrees".into(), none(), Value::Null),
                TopicAction::Take { run } => (
                    "POST",
                    "/v1/worktrees/holder".into(),
                    none(),
                    json!({ "run": run }),
                ),
            }
        }
        Command::Pack(action) => match action {
            PackAction::List => ("GET", "/v1/packs".into(), none(), Value::Null),
            PackAction::Install { source, reference } => (
                "POST",
                "/v1/packs".into(),
                none(),
                json!({ "source": source, "ref": reference }),
            ),
            PackAction::Remove { pack } => (
                "DELETE",
                format!("/v1/packs/{}", enc(pack)),
                none(),
                Value::Null,
            ),
            PackAction::Update { name } => (
                "POST",
                format!("/v1/packs/{}/update", enc(name)),
                none(),
                Value::Null,
            ),
            PackAction::Use { pack, issue, topic } => (
                "POST",
                "/v1/pack-choice".into(),
                none(),
                json!({ "pack": pack, "issue": issue, "topic": topic }),
            ),
        },
        Command::IssueEdit { key, edit } => (
            "PATCH",
            format!("/v1/issues/{}", enc(key)),
            none(),
            json!({
                "title": edit.title,
                "description": edit.description,
                "priority": edit.priority,
                "scope": edit.scope,
            }),
        ),
        Command::PipelineRead {
            run_id,
            skill,
            doc,
            section,
        } => (
            "GET",
            format!("/v1/runs/{}/step", enc(run_id)),
            [("skill", skill), ("doc", doc), ("section", section)]
                .into_iter()
                .filter_map(|(k, v)| Some((k.to_string(), v.clone()?)))
                .collect(),
            Value::Null,
        ),
        Command::Cache(CacheAction::Show) => ("GET", "/v1/cache".into(), none(), Value::Null),
        Command::Cache(CacheAction::Clean { dry_run }) => (
            "POST",
            "/v1/cache/clean".into(),
            none(),
            json!({ "dry_run": dry_run }),
        ),
        Command::Queue(action) => {
            let at = |job: &str, rest: &str| format!("/v1/queue/{}{rest}", enc(job));
            let query = |key: &str, value: Option<String>| {
                value.map(|v| (key.to_string(), v)).into_iter().collect()
            };
            match action {
                QueueAction::List { limit, ssh } => (
                    "GET",
                    "/v1/queue".into(),
                    BTreeMap::from([
                        ("limit".to_string(), limit.to_string()),
                        ("ssh".to_string(), ssh.query().to_string()),
                    ]),
                    Value::Null,
                ),
                QueueAction::Show { job } => ("GET", at(job, ""), none(), Value::Null),
                QueueAction::Log {
                    job,
                    attempt,
                    bytes,
                } => (
                    "GET",
                    at(job, "/log"),
                    [
                        ("attempt", attempt.map(|n| n.to_string())),
                        ("bytes", Some(bytes.to_string())),
                    ]
                    .into_iter()
                    .filter_map(|(k, v)| Some((k.to_string(), v?)))
                    .collect(),
                    Value::Null,
                ),
                QueueAction::Wait { job, timeout_secs } => (
                    "GET",
                    at(job, "/result"),
                    query("timeout", timeout_secs.map(|t| t.to_string())),
                    Value::Null,
                ),
                QueueAction::Cancel { job } => ("POST", at(job, "/cancel"), none(), Value::Null),
                QueueAction::Retry { job } => ("POST", at(job, "/retry"), none(), Value::Null),
                QueueAction::Work | QueueAction::RunAttempt { .. } => {
                    return Err(bad_request("queue", "only the queue itself runs this"))
                }
            }
        }
        Command::IssueList => ("GET", "/v1/issues".into(), none(), Value::Null),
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
        } => (
            "POST",
            "/v1/issues".into(),
            none(),
            json!({
                "type": issue_type, "title": title, "product": product_id, "pipeline": pipeline,
                "priority": priority, "description": description, "tasks": linked_task_ids,
                "proposed_tasks": proposed_tasks.iter().map(|(t, j)| json!({"title": t, "journey": j})).collect::<Vec<_>>(),
                "scope": relations.scope, "topic": relations.topic, "after": relations.after,
            }),
        ),
        Command::IssueShow { key } => (
            "GET",
            format!("/v1/issues/{}", enc(key)),
            none(),
            Value::Null,
        ),
        Command::IssueStart {
            key,
            pipeline,
            worktree,
            ..
        } => (
            "POST",
            format!("/v1/issues/{}/start", enc(key)),
            none(),
            json!({
                "pipeline": (!pipeline.is_empty()).then_some(pipeline),
                "worktree": worktree.is_some(),
                "path": worktree.as_ref().filter(|p| !p.is_empty()),
            }),
        ),
        Command::IssueClose { key, no_run } => (
            "POST",
            format!("/v1/issues/{}/close", enc(key)),
            none(),
            json!({ "no_run": no_run }),
        ),
        Command::IssueLink {
            key,
            linked_task_ids,
            replace,
            drop_proposed,
        } => (
            "POST",
            format!("/v1/issues/{}/tasks", enc(key)),
            none(),
            json!({"tasks": linked_task_ids, "replace": replace, "drop_proposed": drop_proposed}),
        ),
        Command::PipelineStatus { run_id } => (
            "GET",
            format!("/v1/runs/{}", enc(run_id)),
            none(),
            Value::Null,
        ),
        Command::PipelineNext { run_id } => (
            "GET",
            format!("/v1/runs/{}/next", enc(run_id)),
            none(),
            Value::Null,
        ),
        Command::StageClaim { run_id, stage } => (
            "POST",
            format!("/v1/runs/{}/stages/{}/claim", enc(run_id), enc(stage)),
            none(),
            Value::Null,
        ),
        Command::StageRelease { run_id, stage } => (
            "DELETE",
            format!("/v1/runs/{}/stages/{}/claim", enc(run_id), enc(stage)),
            none(),
            Value::Null,
        ),
        Command::StageComplete {
            stage,
            run_id,
            confirm,
            no_reuse,
            wait,
        } => (
            "POST",
            format!("/v1/runs/{}/stages/{}/complete", enc(run_id), enc(stage)),
            none(),
            json!({ "confirm": confirm, "no_reuse": no_reuse, "wait": wait }),
        ),
        Command::RunNote { run_id, text } => (
            "POST",
            format!("/v1/runs/{}/notes", enc(run_id)),
            none(),
            json!({ "text": text }),
        ),
        Command::DocList { run_id: Some(run) } => (
            "GET",
            format!("/v1/runs/{}/docs", enc(run)),
            none(),
            Value::Null,
        ),
        Command::DocList { run_id: None } => ("GET", "/v1/docs".into(), none(), Value::Null),
        Command::DocCreate {
            skill,
            title,
            run_id,
        } => (
            "POST",
            "/v1/docs".into(),
            none(),
            json!({"skill": skill, "title": title, "run": run_id}),
        ),
        Command::DocShow { doc_id } => (
            "GET",
            format!("/v1/docs/{}", enc(doc_id)),
            none(),
            Value::Null,
        ),
        Command::DocCheck { doc_id } => (
            "POST",
            format!("/v1/docs/{}/check", enc(doc_id)),
            none(),
            Value::Null,
        ),
        Command::SessionList => ("GET", "/v1/sessions".into(), none(), Value::Null),
        Command::SessionStart { label } => (
            "POST",
            "/v1/sessions".into(),
            none(),
            json!({ "label": label }),
        ),
        Command::SessionEnd { session } => {
            let id = session
                .clone()
                .or_else(crate::workspace::current_session_id)
                .ok_or_else(|| {
                    bad_request("session", "pass --session <id> or set POPSICLE_SESSION")
                })?;
            (
                "DELETE",
                format!("/v1/sessions/{}", enc(&id)),
                none(),
                Value::Null,
            )
        }
        Command::ProductPin { product, sha } => (
            "POST",
            format!("/v1/products/{}/pin", enc(product)),
            none(),
            json!({ "sha": sha }),
        ),
        Command::ProductMap { product: Some(id) } => (
            "GET",
            format!("/v1/products/{}/map", enc(id)),
            none(),
            Value::Null,
        ),
        Command::ProductMap { product: None } => {
            ("GET", "/v1/views/products".into(), none(), Value::Null)
        }
        Command::ProductChanges {
            product,
            base,
            head,
            run_id,
            language,
        } => (
            "GET",
            format!("/v1/products/{}/changes", enc(product)),
            [
                ("base", base),
                ("head", head),
                ("run", run_id),
                ("lang", language),
            ]
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_string(), v.clone()?)))
            .collect(),
            Value::Null,
        ),
        Command::Context { product } => (
            "GET",
            "/v1/context".into(),
            product
                .iter()
                .map(|p| ("product".to_string(), p.clone()))
                .collect(),
            Value::Null,
        ),
        Command::ToolRun { tool, args } => (
            "POST",
            format!("/v1/tools/{}", enc(tool)),
            none(),
            json!({ "args": args }),
        ),
        Command::Admin(AdminCommand::Checkpoint { .. })
        | Command::Admin(_)
        | Command::Init { .. }
        | Command::Help
        | Command::Version
        | Command::Ui { .. }
        | Command::Guide { .. }
        | Command::Team(_)
        | Command::Serve { .. } => return Err(here_only()),
    };
    Ok(r)
}

/// Percent-encode one path segment / query value.
pub fn urlencode(v: &str) -> String {
    let mut out = String::new();
    for b in v.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Decode a percent-encoded path segment / query value.
pub fn urldecode(v: &str) -> String {
    let bytes = v.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%' && i + 2 < bytes.len())
            .then(|| std::str::from_utf8(&bytes[i + 1..i + 3]).ok())
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (hex, bytes[i]) {
            (Some(n), _) => {
                out.push(n);
                i += 3;
                continue;
            }
            (None, b'+') => out.push(b' '),
            (None, c) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `capabilities` (ADR-038 Decision 6).
pub fn capabilities() -> Value {
    json!({
        "status": "ok",
        "edition": "personal",
        "api_version": "v1",
        "cli_version": env!("CARGO_PKG_VERSION"),
        "features": ["issues", "runs", "claims", "sessions", "docs", "context", "notes", "products", "graph", "telemetry", "ws", "machines", "queue"],
    })
}
