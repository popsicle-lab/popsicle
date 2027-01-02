//! `popsicle machine …` (PDR-016, PDR-019, ADR-044): the machine registry shared by
//! every project on this machine. The registry itself and the rule for when a
//! machine can take work are in [`storage::machines`].

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead as _, Read as _};
use std::path::Path;

use serde_json::{json, Value};
use storage::machines::{refusals, Acceptance, Host, Machine, Refusal, Registry};
use storage::resources::{denials, Denial, ExecutorKind, Needs};
use storage::time::{rfc3339, unix_now};

use crate::ssh_view::{self, Part, Ssh};
use crate::workspace::ws_err;
use crate::{CliError, CommandResponse};

pub const USAGE: &str = "popsicle machine register [--name <n>] | list [--local|--cached] | add|remove --ssh <alias> | confirm --ssh <alias> --identity <id> | show | rename <new-name> | link | unlink | pause [--reason <r>] | resume | retire [--reason <r>] | configure [--slots <n>] [--role <a,b>] [--tool <a,b>] | executor add <name> [--kind local|github-actions] | executor remove <name> | pool add|remove <pool> | fit <check>  (from show on, all but fit: [--machine <id|name>], default this machine)";

/// Names this machine in `--machine` and in API paths.
pub const LOCAL: &str = "local";
const MAX_NAME: usize = 64;
const MAX_QUESTION_BYTES: u64 = 1024 * 1024;

/// A command on the registry. `machine` is an id, a display name, or `None`
/// for this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineAction {
    Register {
        name: Option<String>,
    },
    List {
        ssh: Ssh,
    },
    /// Look at a machine over SSH from now on (PDR-037).
    AddSsh {
        alias: String,
    },
    RemoveSsh {
        alias: String,
    },
    /// It is another machine than before, and that is right.
    ConfirmSsh {
        alias: String,
        identity: String,
    },
    /// Internal: answer someone who looks at this machine, from stdin.
    Snapshot,
    Show {
        machine: Option<String>,
    },
    Rename {
        machine: Option<String>,
        name: String,
    },
    /// Allow the current project to use the machine.
    Link {
        machine: Option<String>,
    },
    Unlink {
        machine: Option<String>,
    },
    SetAcceptance {
        machine: Option<String>,
        acceptance: Acceptance,
        reason: Option<String>,
    },
    /// Declare what the machine offers; `None` leaves a part as it is.
    Configure {
        machine: Option<String>,
        slots: Option<u32>,
        roles: Option<Vec<String>>,
        tools: Option<Vec<String>>,
    },
    AddExecutor {
        machine: Option<String>,
        name: String,
        kind: ExecutorKind,
    },
    RemoveExecutor {
        machine: Option<String>,
        name: String,
    },
    AddToPool {
        machine: Option<String>,
        pool: String,
    },
    RemoveFromPool {
        machine: Option<String>,
        pool: String,
    },
    /// Which machines can take one of the current project's checks.
    Fit {
        check: String,
    },
}

impl MachineAction {
    /// Whether a job that waits may be able to start after it.
    pub fn changes_what_can_run(&self) -> bool {
        !matches!(
            self,
            Self::List { .. }
                | Self::Show { .. }
                | Self::Fit { .. }
                | Self::AddSsh { .. }
                | Self::RemoveSsh { .. }
                | Self::ConfirmSsh { .. }
                | Self::Snapshot
        )
    }
}

fn invalid(object: &str, message: impl Into<String>) -> CliError {
    CliError::actionable("invalid-args", object, USAGE, message)
}

/// Parse `machine <subcommand> …`. Unknown flags are errors: a misspelled
/// `--machine` must not act on this machine instead.
pub fn parse(args: &[String]) -> Result<MachineAction, CliError> {
    let word = |i: usize| args.get(i).map(String::as_str).unwrap_or_default();
    let (sub, taken) = match word(1) {
        group @ ("executor" | "pool") => (format!("{group} {}", word(2)), 3),
        sub => (sub.to_string(), 2),
    };
    let sub = sub.as_str();
    let (flags, positionals): (&[&str], usize) = match sub {
        "register" => (&["--name"], 0),
        "list" => {
            let known = ["--local", "--cached"];
            if let Some(arg) = args[taken..].iter().find(|a| !known.contains(&a.as_str())) {
                return Err(invalid(arg, format!("unexpected argument `{arg}`")));
            }
            let ssh = Ssh::of_flags(args).map_err(|e| invalid("list", e))?;
            return Ok(MachineAction::List { ssh });
        }
        "snapshot" => (&[], 0),
        "add" | "remove" => (&["--ssh"], 0),
        "confirm" => (&["--ssh", "--identity"], 0),
        "show" | "link" | "unlink" | "resume" => (&["--machine"], 0),
        "rename" => (&["--machine"], 1),
        "pause" | "retire" => (&["--machine", "--reason"], 0),
        "configure" => (&["--machine", "--slots", "--role", "--tool"], 0),
        "executor add" => (&["--machine", "--kind"], 1),
        "executor remove" | "pool add" | "pool remove" => (&["--machine"], 1),
        "fit" => (&[], 1),
        _ => return Err(invalid("machine", "unknown machine subcommand")),
    };
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    let mut positional = Vec::new();
    let mut rest = args[taken..].iter();
    while let Some(arg) = rest.next() {
        if let Some(flag) = flags.iter().find(|f| *f == arg) {
            let value = rest
                .next()
                .filter(|v| !v.starts_with("--") && !v.trim().is_empty())
                .ok_or_else(|| invalid(flag, format!("{flag} needs a value")))?;
            values.insert(flag, value.clone());
        } else if arg.starts_with("--") || positional.len() == positionals {
            return Err(invalid(arg, format!("unexpected argument `{arg}`")));
        } else {
            positional.push(arg.clone());
        }
    }
    let machine = values.remove("--machine");
    let set = |acceptance, reason| MachineAction::SetAcceptance {
        machine: machine.clone(),
        acceptance,
        reason,
    };
    let mut name = |what: &str| {
        positional
            .pop()
            .ok_or_else(|| invalid(what, format!("{sub} needs the {what}")))
    };
    let mut list = |flag: &str| values.remove(flag).map(|v| split_list(&v));
    if sub == "configure" {
        let (roles, tools) = (list("--role"), list("--tool"));
        let slots = values
            .remove("--slots")
            .map(|v| {
                v.parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| invalid("--slots", "--slots is a number from 1"))
            })
            .transpose()?;
        if slots.is_none() && roles.is_none() && tools.is_none() {
            return Err(invalid("configure", "nothing to configure"));
        }
        return Ok(MachineAction::Configure {
            machine,
            slots,
            roles,
            tools,
        });
    }
    let mut given = |flag: &str| {
        values
            .remove(flag)
            .ok_or_else(|| invalid(flag, format!("{sub} needs {flag}")))
    };
    if matches!(sub, "add" | "remove" | "confirm" | "snapshot") {
        return Ok(match sub {
            "add" => MachineAction::AddSsh {
                alias: given("--ssh")?,
            },
            "remove" => MachineAction::RemoveSsh {
                alias: given("--ssh")?,
            },
            "confirm" => MachineAction::ConfirmSsh {
                alias: given("--ssh")?,
                identity: given("--identity")?,
            },
            _ => MachineAction::Snapshot,
        });
    }
    Ok(match sub {
        "register" => MachineAction::Register {
            name: values.remove("--name"),
        },
        "show" => MachineAction::Show { machine },
        "rename" => MachineAction::Rename {
            machine,
            name: name("new name")?,
        },
        "link" => MachineAction::Link { machine },
        "unlink" => MachineAction::Unlink { machine },
        "executor add" => MachineAction::AddExecutor {
            machine,
            name: name("name")?,
            kind: match values.remove("--kind") {
                None => ExecutorKind::Local,
                Some(k) => ExecutorKind::parse(&k)
                    .ok_or_else(|| invalid("--kind", format!("unknown kind `{k}`")))?,
            },
        },
        "executor remove" => MachineAction::RemoveExecutor {
            machine,
            name: name("name")?,
        },
        "pool add" => MachineAction::AddToPool {
            machine,
            pool: name("pool")?,
        },
        "pool remove" => MachineAction::RemoveFromPool {
            machine,
            pool: name("pool")?,
        },
        "fit" => MachineAction::Fit {
            check: name("check")?,
        },
        "pause" => set(Acceptance::Paused, values.remove("--reason")),
        "retire" => set(Acceptance::Retired, values.remove("--reason")),
        _ => set(Acceptance::Accepting, None),
    })
}

/// `a,b` → its items; `none` → no items.
pub fn split_list(text: &str) -> Vec<String> {
    let mut items: Vec<String> = text
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "none")
        .map(str::to_string)
        .collect();
    items.sort();
    items.dedup();
    items
}

/// What people call the project at `root`. A worktree's directory is named
/// after its issue, so the name the project is registered under comes first.
pub fn project_name(root: &Path) -> String {
    let id_of = |path: &Path| storage::workspace_dir::read_workspace_id(path).ok();
    let id = id_of(root);
    crate::global_config::list_projects()
        .unwrap_or_default()
        .projects
        .into_iter()
        .find(|p| id.is_some() && id_of(Path::new(&p.path)) == id)
        .map(|p| p.name)
        // A worktree is named after its issue, not after the project.
        .or_else(|| {
            let roots = crate::workspace::load_roots(&crate::Workspace::at(root.into()).ok()?);
            Some(roots.into_iter().find(|r| r.kind == "checkout")?.name)
        })
        .unwrap_or_else(|| crate::global_config::derive_project_name(root))
}

/// The project a command acts for, identified by its `workspace_id`.
struct Project {
    workspace_id: String,
    name: String,
    root: std::path::PathBuf,
}

impl Project {
    fn resolve(project: Option<&str>) -> Result<Self, CliError> {
        let root = crate::global_config::resolve_workspace_root(project)
            .map_err(ws_err)?
            .root;
        let workspace_id = storage::workspace_dir::read_workspace_id(&root).map_err(ws_err)?;
        let name = project_name(&root);
        Ok(Self {
            workspace_id,
            name,
            root,
        })
    }
}

fn valid_name(name: &str) -> Result<&str, CliError> {
    let name = name.trim();
    if name.is_empty()
        || name == LOCAL
        || name.chars().count() > MAX_NAME
        || name.chars().any(char::is_control)
    {
        return Err(invalid(
            "name",
            format!("a machine name is 1-{MAX_NAME} characters on one line, and not `{LOCAL}`"),
        ));
    }
    Ok(name)
}

fn not_registered() -> CliError {
    CliError::actionable(
        "not-found",
        "machine",
        "popsicle machine register",
        "this machine is not registered",
    )
}

/// The machine `reference` names: by id first, then by display name.
fn find(registry: &Registry, host: &Host, reference: Option<&str>) -> Result<Machine, CliError> {
    let Some(reference) = reference.filter(|r| *r != LOCAL) else {
        return registry
            .of_host(&host.key)
            .map_err(ws_err)?
            .ok_or_else(not_registered);
    };
    let machines = registry.list().map_err(ws_err)?;
    if let Some(m) = machines.iter().find(|m| m.id == reference) {
        return Ok(m.clone());
    }
    let mut named = machines.into_iter().filter(|m| m.name == reference);
    match (named.next(), named.next()) {
        (Some(m), None) => Ok(m),
        (None, _) if ssh_view::is_known(reference) => Err(ssh_view::view_only(
            reference,
            reference,
            "popsicle machine …, without --machine",
        )),
        (None, _) => Err(CliError::actionable(
            "not-found",
            reference,
            "popsicle machine list",
            format!("no machine with id or name `{reference}`"),
        )),
        (Some(a), Some(b)) => {
            let ids: Vec<String> = [a.id, b.id]
                .into_iter()
                .chain(named.map(|m| m.id))
                .collect();
            Err(CliError::actionable(
                "invalid-args",
                reference,
                "pass the id: --machine <id>",
                format!(
                    "several machines are named `{reference}`: {}",
                    ids.join(", ")
                ),
            ))
        }
    }
}

fn refusal_message(refusal: Refusal, m: &Machine) -> String {
    let because = |what: &str| match &m.acceptance_reason {
        Some(reason) => format!("{what} since {}: {reason}", rfc3339(m.acceptance_at)),
        None => format!("{what} since {}", rfc3339(m.acceptance_at)),
    };
    match refusal {
        Refusal::Paused => because("paused"),
        Refusal::Retired => because("retired"),
        Refusal::Offline => format!("last heard from at {}", rfc3339(m.last_seen_at)),
        Refusal::NotLinked => {
            "this project is not linked to the machine; run `popsicle machine link`".into()
        }
    }
}

/// The name this machine is registered under.
pub(crate) fn registered_name(home: &Path) -> Option<String> {
    let key = storage::machines::host_key(home).ok()?;
    let all = Registry::open_existing(home).ok()??.machines().ok()?;
    all.into_iter().find(|m| m.host_key == key).map(|m| m.name)
}

/// What others call this machine: its registered name, else its host name.
pub(crate) fn this_name() -> String {
    crate::global_config::global_home()
        .ok()
        .and_then(|home| registered_name(&home))
        .unwrap_or_else(storage::remote::config::host_label)
}

/// One machine as every reader sees it. Values the machine could not read are
/// `null`, and the sizes it last reported are marked `stale` once they are old.
fn machine_json(m: &Machine, host: &Host, project: Option<&Project>, now: i64) -> Value {
    let refused = refusals(m, project.map(|p| p.workspace_id.as_str()), now);
    json!({
        "id": m.id,
        "name": m.name,
        "local": m.host_key == host.key,
        "system": {
            "os": m.os,
            "arch": m.arch,
            "cpus": m.cpus,
            "memory_total_bytes": m.memory_total,
            "disk_total_bytes": m.disk_total,
        },
        "capacity": {
            "slots": m.slots,
            "slots_used": m.used_slots(),
            "roles": m.roles,
            "tools": m.tools,
        },
        "executors": m.executors,
        "pools": m.pools,
        "in_use": m.reservations.iter().map(|r| json!({
            "id": r.id,
            "workspace_id": r.workspace_id,
            "holder": r.holder,
            "slots": r.slots,
            "exclusive": r.exclusive,
            "executor": r.executor,
            "pool": r.pool,
            "since": rfc3339(r.acquired_at),
        })).collect::<Vec<_>>(),
        "registered_at": rfc3339(m.registered_at),
        "last_seen_at": rfc3339(m.last_seen_at),
        "online": m.is_online(now),
        "observation": {
            "at": rfc3339(m.observed_at),
            "stale": m.is_stale(now),
            "memory_available_bytes": m.memory_available,
            "disk_available_bytes": m.disk_available,
        },
        "acceptance": {
            "state": m.acceptance,
            "reason": m.acceptance_reason,
            "changed_at": rfc3339(m.acceptance_at),
        },
        "projects": m.projects.iter().map(|p| json!({
            "workspace_id": p.workspace_id,
            "name": p.name,
            "linked_at": rfc3339(p.linked_at),
        })).collect::<Vec<_>>(),
        "can_accept": refused.is_empty(),
        "refusals": refused.iter().map(|r| json!({
            "code": r,
            "message": refusal_message(*r, m),
        })).collect::<Vec<_>>(),
    })
}

/// Run a `machine` command for the project `project` resolves to.
pub fn execute(action: &MachineAction, project: Option<&str>) -> Result<CommandResponse, CliError> {
    let home = crate::global_config::global_home().map_err(ws_err)?;
    match action {
        MachineAction::AddSsh { alias } => return ssh_view::run_add(&home, alias),
        MachineAction::RemoveSsh { alias } => return ssh_view::run_remove(&home, alias),
        MachineAction::ConfirmSsh { alias, identity } => {
            return ssh_view::run_confirm(&home, alias, identity)
        }
        MachineAction::Snapshot => return snapshot(&home),
        _ => {}
    }
    let host = Host::current(&home).map_err(ws_err)?;
    let now = unix_now();
    // `link` and `unlink` need a project; elsewhere it only decides whose view
    // is shown, unless the caller named one.
    let needs_project = matches!(
        action,
        MachineAction::Link { .. } | MachineAction::Unlink { .. } | MachineAction::Fit { .. }
    );
    let project = match Project::resolve(project) {
        Ok(p) => Some(p),
        Err(e) if needs_project || project.is_some() => return Err(e),
        Err(_) => None,
    };

    let mut registry = match action {
        MachineAction::Register { .. } => Registry::open(&home).map_err(ws_err)?,
        MachineAction::List { ssh } => {
            let machines = match Registry::open_existing(&home).map_err(ws_err)? {
                Some(r) => {
                    r.observe(&host, now).map_err(ws_err)?;
                    r.list().map_err(ws_err)?
                }
                None => Vec::new(),
            };
            let mut response = list_response(&machines, &host, project.as_ref(), now);
            let project = project.as_ref().map(|p| p.workspace_id.as_str());
            ssh_view::attach(&mut response.fields, &home, *ssh, Part::Machines, project);
            return Ok(response);
        }
        _ => Registry::open_existing(&home)
            .map_err(ws_err)?
            .ok_or_else(not_registered)?,
    };
    registry.observe(&host, now).map_err(ws_err)?;

    let id = match action {
        MachineAction::Fit { check } => {
            let p = project.as_ref().expect("resolved above");
            let machines = registry.list().map_err(ws_err)?;
            return fit_response(&machines, p, check, now);
        }
        MachineAction::Configure {
            machine,
            slots,
            roles,
            tools,
        } => {
            let id = find(&registry, &host, machine.as_deref())?.id;
            registry
                .configure(&id, *slots, roles.as_deref(), tools.as_deref())
                .map_err(ws_err)?;
            id
        }
        MachineAction::AddExecutor {
            machine,
            name,
            kind,
        } => {
            let id = find(&registry, &host, machine.as_deref())?.id;
            registry
                .put_executor(&id, valid_name(name)?, *kind)
                .map_err(ws_err)?;
            id
        }
        MachineAction::RemoveExecutor { machine, name } => {
            let id = find(&registry, &host, machine.as_deref())?.id;
            registry.remove_executor(&id, name).map_err(ws_err)?;
            id
        }
        MachineAction::AddToPool { machine, pool } => {
            let id = find(&registry, &host, machine.as_deref())?.id;
            registry
                .add_to_pool(&id, valid_name(pool)?)
                .map_err(ws_err)?;
            id
        }
        MachineAction::RemoveFromPool { machine, pool } => {
            let id = find(&registry, &host, machine.as_deref())?.id;
            registry.remove_from_pool(&id, pool).map_err(ws_err)?;
            id
        }
        MachineAction::Register { name } => {
            let name = name.as_deref().map(valid_name).transpose()?;
            registry
                .register(&host, name, &ulid::Ulid::generate().to_string(), now)
                .map_err(ws_err)?
                .id
        }
        MachineAction::Show { machine } => find(&registry, &host, machine.as_deref())?.id,
        MachineAction::List { .. }
        | MachineAction::AddSsh { .. }
        | MachineAction::RemoveSsh { .. }
        | MachineAction::ConfirmSsh { .. }
        | MachineAction::Snapshot => unreachable!("handled above"),
        MachineAction::Rename { machine, name } => {
            let id = find(&registry, &host, machine.as_deref())?.id;
            registry.rename(&id, valid_name(name)?).map_err(ws_err)?;
            id
        }
        MachineAction::Link { machine } | MachineAction::Unlink { machine } => {
            let id = find(&registry, &host, machine.as_deref())?.id;
            let p = project.as_ref().expect("resolved above");
            if matches!(action, MachineAction::Link { .. }) {
                registry.link(&id, &p.workspace_id, &p.name, now)
            } else {
                registry.unlink(&id, &p.workspace_id).map(|_| ())
            }
            .map_err(ws_err)?;
            id
        }
        MachineAction::SetAcceptance {
            machine,
            acceptance,
            reason,
        } => {
            let m = find(&registry, &host, machine.as_deref())?;
            if (m.acceptance, *acceptance) == (Acceptance::Retired, Acceptance::Paused) {
                return Err(CliError::actionable(
                    "machine-retired",
                    m.id,
                    "popsicle machine resume, then pause it",
                    format!(
                        "machine {} is retired; pausing would promise it comes back",
                        m.name
                    ),
                ));
            }
            registry
                .set_acceptance(&m.id, *acceptance, reason.as_deref(), now)
                .map_err(ws_err)?;
            m.id
        }
    };
    let machine = find(&registry, &host, Some(&id))?;
    let mut fields = project_fields(project.as_ref());
    fields.insert(
        "machine".into(),
        machine_json(&machine, &host, project.as_ref(), now).to_string(),
    );
    let linked = project
        .as_ref()
        .is_none_or(|p| machine.is_linked(&p.workspace_id));
    let next = match machine.acceptance {
        Acceptance::Accepting if linked => "popsicle machine show",
        Acceptance::Accepting => "popsicle machine link",
        Acceptance::Paused | Acceptance::Retired => "popsicle machine resume",
    };
    Ok(CommandResponse {
        status: "ok",
        next_step: Some(next.into()),
        fields,
    })
}

/// `machine snapshot`: one question on stdin, one answer. It always answers:
/// whoever asked is told what is the matter.
fn snapshot(home: &Path) -> Result<CommandResponse, CliError> {
    let mut asked = String::new();
    let question = std::io::stdin()
        .lock()
        .take(MAX_QUESTION_BYTES)
        .read_line(&mut asked)
        .ok()
        .and_then(|_| serde_json::from_str(&asked).ok())
        .ok_or_else(|| {
            invalid(
                "stdin",
                "`machine snapshot` is run over SSH by `machine list` and `queue list` of another machine",
            )
        })?;
    let answer = crate::snapshot::answer(home, &question);
    Ok(CommandResponse {
        status: "ok",
        next_step: None,
        fields: BTreeMap::from([("snapshot".into(), json!(answer).to_string())]),
    })
}

fn project_fields(project: Option<&Project>) -> BTreeMap<String, String> {
    project
        .map(|p| {
            let value = json!({"workspace_id": p.workspace_id, "name": p.name});
            BTreeMap::from([("project".to_string(), value.to_string())])
        })
        .unwrap_or_default()
}

fn list_response(
    machines: &[Machine],
    host: &Host,
    project: Option<&Project>,
    now: i64,
) -> CommandResponse {
    let list: Vec<Value> = machines
        .iter()
        .map(|m| machine_json(m, host, project, now))
        .collect();
    let mut fields = project_fields(project);
    fields.insert("machines".into(), Value::from(list).to_string());
    let registered = machines.iter().any(|m| m.host_key == host.key);
    let next = if registered { "show" } else { "register" };
    CommandResponse {
        status: "ok",
        next_step: Some(format!("popsicle machine {next}")),
        fields,
    }
}

/// Reasons as `[{code, message, lasting}]`; `lasting` ones do not go away by
/// waiting.
pub fn denials_json(why: &[Denial]) -> Vec<Value> {
    why.iter()
        .map(|d| json!({"code": d.code(), "message": d.message(), "lasting": d.is_lasting()}))
        .collect()
}

fn fit_response(
    machines: &[Machine],
    project: &Project,
    check: &str,
    now: i64,
) -> Result<CommandResponse, CliError> {
    let config = crate::project_config::load_project_config(&project.root).map_err(ws_err)?;
    let binding = config.checks.get(check).ok_or_else(|| {
        CliError::actionable(
            "not-found",
            check,
            "see `checks` in .popsicle/project.yaml",
            format!("the project has no check `{check}`"),
        )
    })?;
    let needs = binding.resources.clone().unwrap_or_default();
    let list: Vec<Value> = machines
        .iter()
        .map(|m| {
            let why = denials(m, &needs, &project.workspace_id, now);
            json!({
                "id": m.id,
                "name": m.name,
                "fits": why.is_empty(),
                "waiting_helps": !why.is_empty() && !why.iter().any(Denial::is_lasting),
                "reasons": denials_json(&why),
            })
        })
        .collect();
    let needs: &Needs = &needs;
    let mut fields = project_fields(Some(project));
    fields.insert("check".into(), check.into());
    fields.insert("needs".into(), json!(needs).to_string());
    fields.insert("fit".into(), Value::from(list).to_string());
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle machine show".into()),
        fields,
    })
}

/// Withdraw a purged project's use of every machine.
pub fn forget_project(workspace_id: &str) -> Result<(), CliError> {
    let home = crate::global_config::global_home().map_err(ws_err)?;
    match Registry::open_existing(&home).map_err(ws_err)? {
        Some(r) => r.forget_project(workspace_id).map_err(ws_err),
        None => Ok(()),
    }
}

/// The terminal form of a `machine` response.
pub fn text(response: &CommandResponse) -> Option<String> {
    if let Some(text) = ssh_view::text(response) {
        return Some(text);
    }
    let field = |k: &str| -> Option<Value> { serde_json::from_str(response.fields.get(k)?).ok() };
    let names = |v: &Value| -> String {
        let all: Vec<&str> = v
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().or_else(|| x["name"].as_str()))
            .collect();
        if all.is_empty() {
            "none".into()
        } else {
            all.join(", ")
        }
    };
    if let Some(fit) = field("fit") {
        let mut out = format!("check {}\n", response.fields.get("check")?);
        for m in fit.as_array()? {
            let why: Vec<&str> = m["reasons"]
                .as_array()?
                .iter()
                .filter_map(|r| r["message"].as_str())
                .collect();
            let verdict = match (m["fits"] == true, m["waiting_helps"] == true) {
                (true, _) => "yes".to_string(),
                (_, true) => format!("not now ({})", why.join("; ")),
                _ => format!("no ({})", why.join("; ")),
            };
            let _ = writeln!(out, "  {}: {verdict}", m["name"].as_str()?);
        }
        return Some(out);
    }
    let machines = match field("machines") {
        Some(list) => list.as_array().cloned()?,
        None => vec![field("machine")?],
    };
    let project = field("project");
    let mut out = String::new();
    if machines.is_empty() {
        out.push_str("no machine registered\n");
    }
    for m in &machines {
        let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let size = |v: &Value| match v.as_u64() {
            Some(b) => format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64),
            None => "unknown".into(),
        };
        let here = if m["local"] == true {
            ", this machine"
        } else {
            ""
        };
        let _ = writeln!(out, "{} ({}{here})", s(&m["name"]), s(&m["id"]));
        let (system, seen) = (&m["system"], &m["observation"]);
        let cpus = system["cpus"]
            .as_u64()
            .map_or("unknown".into(), |n| n.to_string());
        let _ = writeln!(
            out,
            "  system:   {} {}, {cpus} CPUs",
            s(&system["os"]),
            s(&system["arch"])
        );
        let age = if seen["stale"] == true { ", stale" } else { "" };
        let _ = writeln!(
            out,
            "  memory:   {} available of {}\n  disk:     {} available of {}\n  observed: {}{age}",
            size(&seen["memory_available_bytes"]),
            size(&system["memory_total_bytes"]),
            size(&seen["disk_available_bytes"]),
            size(&system["disk_total_bytes"]),
            s(&seen["at"]),
        );
        let capacity = &m["capacity"];
        let _ = writeln!(
            out,
            "  slots:    {} of {} in use\n  roles:    {}\n  tools:    {}\n  channels: {}\n  pools:    {}",
            capacity["slots_used"],
            capacity["slots"],
            names(&capacity["roles"]),
            names(&capacity["tools"]),
            names(&m["executors"]),
            names(&m["pools"]),
        );
        for r in m["in_use"].as_array().into_iter().flatten() {
            let _ = writeln!(
                out,
                "    {} slot(s): {} since {}",
                r["slots"],
                s(&r["holder"]),
                s(&r["since"])
            );
        }
        let _ = writeln!(out, "  projects: {}", names(&m["projects"]));
        let whose = match &project {
            Some(p) => format!("work from {}", s(&p["name"])),
            None => "work from linked projects".into(),
        };
        let reasons: Vec<String> = m["refusals"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| s(&r["message"]))
            .collect();
        let _ = match reasons.as_slice() {
            [] => writeln!(out, "  takes {whose}: yes"),
            _ => writeln!(out, "  takes {whose}: no ({})", reasons.join("; ")),
        };
    }
    if let Some(list) = field("ssh_machines") {
        out.push_str(&ssh_view::machines_text(list.as_array()?));
    }
    if let Some(e) = response.fields.get("ssh_error") {
        let _ = writeln!(out, "ssh machines: {e}");
    }
    if let Some(next) = &response.next_step {
        let _ = writeln!(out, "next: {next}");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn parses_every_subcommand() {
        let lab = || Some("lab".to_string());
        let set = |machine, acceptance, reason: Option<&str>| MachineAction::SetAcceptance {
            machine,
            acceptance,
            reason: reason.map(str::to_string),
        };
        for (line, expected) in [
            ("machine register", MachineAction::Register { name: None }),
            (
                "machine register --name lab",
                MachineAction::Register { name: lab() },
            ),
            ("machine list", MachineAction::List { ssh: Ssh::Look }),
            (
                "machine list --cached",
                MachineAction::List { ssh: Ssh::Cached },
            ),
            (
                "machine list --local",
                MachineAction::List { ssh: Ssh::Leave },
            ),
            (
                "machine add --ssh build",
                MachineAction::AddSsh {
                    alias: "build".into(),
                },
            ),
            (
                "machine remove --ssh build",
                MachineAction::RemoveSsh {
                    alias: "build".into(),
                },
            ),
            (
                "machine confirm --ssh build --identity ab12",
                MachineAction::ConfirmSsh {
                    alias: "build".into(),
                    identity: "ab12".into(),
                },
            ),
            ("machine snapshot", MachineAction::Snapshot),
            ("machine show", MachineAction::Show { machine: None }),
            (
                "machine rename desk --machine lab",
                MachineAction::Rename {
                    machine: lab(),
                    name: "desk".into(),
                },
            ),
            ("machine link", MachineAction::Link { machine: None }),
            (
                "machine unlink --machine lab",
                MachineAction::Unlink { machine: lab() },
            ),
            (
                "machine pause --reason demo",
                set(None, Acceptance::Paused, Some("demo")),
            ),
            (
                "machine resume --machine lab",
                set(lab(), Acceptance::Accepting, None),
            ),
            ("machine retire", set(None, Acceptance::Retired, None)),
            (
                "machine configure --slots 4 --role dev,build --tool none",
                MachineAction::Configure {
                    machine: None,
                    slots: Some(4),
                    roles: Some(vec!["build".into(), "dev".into()]),
                    tools: Some(vec![]),
                },
            ),
            (
                "machine executor add runner --kind github-actions --machine lab",
                MachineAction::AddExecutor {
                    machine: lab(),
                    name: "runner".into(),
                    kind: ExecutorKind::GithubActions,
                },
            ),
            (
                "machine pool add ci",
                MachineAction::AddToPool {
                    machine: None,
                    pool: "ci".into(),
                },
            ),
            (
                "machine fit unit",
                MachineAction::Fit {
                    check: "unit".into(),
                },
            ),
        ] {
            assert_eq!(parse(&args(line)).unwrap(), expected, "{line}");
        }
    }

    #[test]
    fn a_mistyped_target_never_falls_back_to_this_machine() {
        for line in [
            "machine pause --machin lab",
            "machine pause --machine",
            "machine pause --machine --reason x",
            "machine pause lab",
            "machine rename",
            "machine rename a b",
            "machine",
            "machine explode",
            "machine configure",
            "machine configure --slots 0",
            "machine configure --slots many",
            "machine executor add",
            "machine executor add x --kind jenkins",
            "machine executor",
            "machine pool list",
            "machine fit",
            "machine add build",
            "machine add --ssh",
            "machine confirm --ssh build",
            "machine list --local --cached",
            "machine list --ssh build",
            "machine snapshot build",
        ] {
            let err = parse(&args(line)).unwrap_err();
            assert_eq!(err.category, "invalid-args", "{line}");
        }
    }

    #[test]
    fn names_are_one_short_line_and_not_the_reserved_word() {
        assert_eq!(valid_name(" 工作站 ").unwrap(), "工作站");
        for bad in ["", "  ", "local", "a\nb", &"x".repeat(65)] {
            assert!(valid_name(bad).is_err(), "{bad:?}");
        }
    }
}
