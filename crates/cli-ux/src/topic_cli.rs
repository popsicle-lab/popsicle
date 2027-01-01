//! `popsicle topic …`, `issue depend`, `next` and `worktree …` (PDR-023).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{json, Value};
use storage::machines::Registry;
use storage::WorkspaceError;

use crate::delivery::Joint;
use crate::next::{next, Next};
use crate::topics::{self, Topic};
use crate::workspace::LocalWorkspace;
use crate::wrapup::{gather, Ask, Gathered};
use crate::{CliError, CommandResponse};

pub const USAGE: &str = "popsicle topic create <title> [--issues A,B] [--description <d>] | list | show <topic> | add <topic> --issue <KEY> [--alone] | remove <topic> --issue <KEY> | verify <topic> [--wait] | close <topic>; popsicle issue depend <KEY> --on A,B [--remove]; popsicle next [--topic <topic>] [--product <p>]; popsicle worktree list | take --run <run_id>";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TopicAction {
    Create {
        title: String,
        description: String,
        issues: Vec<String>,
    },
    List,
    Show {
        topic: String,
    },
    Add {
        topic: String,
        issue: String,
        alone: bool,
    },
    Remove {
        topic: String,
        issue: String,
    },
    Verify {
        topic: String,
        wait: bool,
    },
    Close {
        topic: String,
    },
    Depend {
        issue: String,
        on: Vec<String>,
        remove: bool,
    },
    Next {
        topic: Option<String>,
        product: Option<String>,
    },
    Worktrees,
    Take {
        run: String,
    },
}

/// `args[0]` is `topic`, `next` or `worktree`; or `issue depend …`.
pub fn parse(args: &[String]) -> Result<TopicAction, CliError> {
    let invalid = |object: &str, message: String| {
        CliError::actionable("invalid-args", object, USAGE, message)
    };
    let word = |i: usize| args.get(i).map(String::as_str).unwrap_or_default();
    let (sub, skip) = match word(0) {
        "next" => ("next".to_string(), 1),
        group => (format!("{group} {}", word(1)), 2),
    };
    let (flags, switches, names): (&[&str], &[&str], usize) = match sub.as_str() {
        "next" => (&["--topic", "--product"], &[], 0),
        "topic create" => (&["--issues", "--description"], &[], 1),
        "topic list" | "worktree list" => (&[], &[], 0),
        "topic show" | "topic close" => (&[], &[], 1),
        "topic add" => (&["--issue"], &["--alone"], 1),
        "topic remove" => (&["--issue"], &[], 1),
        "topic verify" => (&[], &["--wait"], 1),
        "issue depend" => (&["--on"], &["--remove"], 1),
        "worktree take" => (&["--run"], &[], 0),
        _ => return Err(invalid(word(0), format!("unknown command `{sub}`"))),
    };
    let (mut positional, mut values) = (Vec::new(), BTreeMap::new());
    let mut on = Vec::new();
    let mut rest = args.iter().skip(skip);
    while let Some(arg) = rest.next() {
        if switches.contains(&arg.as_str()) {
            on.push(arg.as_str());
        } else if flags.contains(&arg.as_str()) {
            let value = rest
                .next()
                .filter(|v| !v.starts_with("--"))
                .ok_or_else(|| invalid(arg, format!("{arg} needs a value")))?;
            values.insert(arg.as_str(), value.clone());
        } else if arg.starts_with("--") {
            return Err(invalid(arg, format!("unknown flag {arg}")));
        } else {
            positional.push(arg.clone());
        }
    }
    if positional.len() != names {
        return Err(invalid(&sub, format!("{sub} takes {names} name(s)")));
    }
    let name = positional.pop().unwrap_or_default();
    let mut need = |flag: &str| {
        values
            .remove(flag)
            .ok_or_else(|| invalid(flag, format!("{sub} needs {flag}")))
    };
    let has = |switch: &str| on.contains(&switch);
    let split = |text: String| crate::machine::split_list(&text);
    Ok(match sub.as_str() {
        "topic create" => TopicAction::Create {
            title: name,
            issues: need("--issues").map(split).unwrap_or_default(),
            description: need("--description").unwrap_or_default(),
        },
        "topic list" => TopicAction::List,
        "topic show" => TopicAction::Show { topic: name },
        "topic close" => TopicAction::Close { topic: name },
        "topic add" => TopicAction::Add {
            topic: name,
            issue: need("--issue")?,
            alone: has("--alone"),
        },
        "topic remove" => TopicAction::Remove {
            topic: name,
            issue: need("--issue")?,
        },
        "topic verify" => TopicAction::Verify {
            topic: name,
            wait: has("--wait"),
        },
        "issue depend" => TopicAction::Depend {
            issue: name,
            on: split(need("--on")?),
            remove: has("--remove"),
        },
        "worktree list" => TopicAction::Worktrees,
        "worktree take" => TopicAction::Take {
            run: need("--run")?,
        },
        _ => TopicAction::Next {
            topic: need("--topic").ok(),
            product: need("--product").ok(),
        },
    })
}

fn topic_json(
    store: &LocalWorkspace,
    topic: &Topic,
    found: Option<&Gathered>,
) -> Result<Value, WorkspaceError> {
    let mut members = Vec::new();
    for m in &topic.members {
        let issue = store.get_issue_row(&m.issue)?;
        let run = store.run_ids_for_issue(&m.issue).pop();
        let stage = match store.active_run_id(&m.issue)? {
            Some(run) => Some(store.current_stage(&run)?),
            None => None,
        };
        let state = match (issue.status.as_str(), &stage) {
            ("done", _) => "closed",
            _ if m.awaiting.is_some() => "awaiting",
            _ if !m.returned.is_empty() => "returned",
            (_, Some(_)) => "in_progress",
            _ if run.is_some() => "completed",
            _ => "open",
        };
        members.push(json!({
            "issue": m.issue,
            "title": issue.title,
            "product": issue.product_id,
            "state": state,
            "stage": stage,
            "run_id": run,
            "alone": m.alone,
            "returned": m.returned,
            "depends_on": topics::dependencies(store, &m.issue)?,
        }));
    }
    let missing = topics::missing(store, topic)?;
    let verified = found.is_some_and(|f| matches!(f.seen.joint, Joint::Applies { .. }));
    Ok(json!({
        "id": topic.id,
        "title": topic.title,
        "description": topic.description,
        "closed": topic.closed,
        "created_at": topic.created_at,
        "branch": topic.branch,
        "base_sha": topic.base_sha,
        "place": topic.place.as_ref().map(|p| json!({
            "machine": p.machine,
            "machine_name": topics::machine_name(p),
            "path": p.path,
        })),
        "members": members,
        // Once more on the same commit would only say the same.
        "ready_to_verify": !topic.closed && !topic.members.is_empty() && missing.is_empty() && !verified,
        "waits_for": missing,
        "last_verification": last_verification(store, topic, found),
        "delivery": found.map(|f| delivery_json(topic, f)),
    }))
}

/// Where the delivery is, as `next` and `wrapup` have it. While members have
/// something to do themselves, that comes first.
fn delivery_json(topic: &Topic, found: &Gathered) -> Value {
    let mut step = json!(found.step());
    step["asked_at"] = json!(found.place.asked_at);
    step["policy"] = json!(found.seen.policy);
    step["branch"] = topic.branch.clone().into();
    step
}

/// A topic that is not closed, with its delivery as far as it is known.
fn open_topic_json(store: &LocalWorkspace, topic: &Topic) -> Result<Value, WorkspaceError> {
    let found = match topic.closed {
        true => None,
        false => Some(gather(store, &topic.id, Ask::Remembered)?),
    };
    topic_json(store, topic, found.as_ref())
}

/// The last joint acceptance of a topic, from its evidence.
fn last_verification(store: &LocalWorkspace, topic: &Topic, found: Option<&Gathered>) -> Value {
    let evidence = crate::workspace::load_evidence(&store.workspace, &topic.id);
    let Some(last) = evidence.checks.last() else {
        return Value::Null;
    };
    json!({
        "status": last.status,
        "commit": last.commit,
        "at": storage::time::rfc3339(last.finished_at as i64),
        "detail": last.detail,
        // Whether it is about what is there now; `null`: that was not looked at.
        "applies": found.map(|f| matches!(f.seen.joint, Joint::Applies { .. } | Joint::Failed { .. })),
        "reason": found.map(|f| crate::delivery::joint_reason(&f.seen.joint)),
    })
}

pub fn run(
    store: &mut LocalWorkspace,
    action: &TopicAction,
) -> Result<CommandResponse, WorkspaceError> {
    let respond = |fields: Vec<(&str, String)>, next: String| CommandResponse {
        status: "ok",
        next_step: Some(next),
        fields: fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    };
    let shown = |store: &LocalWorkspace, topic: &Topic| {
        let value = open_topic_json(store, topic)?;
        let next = format!("popsicle next --topic {}", topic.id);
        Ok(respond(vec![("topic", value.to_string())], next))
    };
    match action {
        TopicAction::Create {
            title,
            description,
            issues,
        } => {
            let topic = topics::create(store, title, description, issues)?;
            shown(store, &topic)
        }
        TopicAction::Add {
            topic,
            issue,
            alone,
        } => {
            let topic = topics::add(store, topic, issue, *alone)?;
            shown(store, &topic)
        }
        TopicAction::Remove { topic, issue } => {
            let topic = topics::remove(store, topic, issue)?;
            shown(store, &topic)
        }
        TopicAction::Close { topic } => {
            let topic = topics::close(store, topic)?;
            shown(store, &topic)
        }
        TopicAction::Show { topic } => {
            let topic = topics::get(store, topic)?;
            let found = gather(store, &topic.id, Ask::Now)?;
            let mut value = topic_json(store, &topic, Some(&found))?;
            let (state, url) = match &found.seen.pull {
                _ if !found.seen.policy.asks_pull() => ("not_used", None),
                None => ("unknown", None),
                Some(None) => ("none", None),
                Some(Some(p)) if p.merged => ("merged", Some(&p.url)),
                Some(Some(p)) => (p.state.as_str(), Some(&p.url)),
            };
            value["pull_request"] = json!({ "state": state, "url": url });
            let next = format!("popsicle next --topic {}", topic.id);
            Ok(respond(vec![("topic", value.to_string())], next))
        }
        TopicAction::List => {
            let mut all = Vec::new();
            for topic in topics::list(store)? {
                all.push(open_topic_json(store, &topic)?);
            }
            let fields = vec![("topics", Value::from(all).to_string())];
            Ok(respond(fields, "popsicle topic show <topic>".into()))
        }
        TopicAction::Verify { topic, wait } => {
            let result = topics::verify(store, topic, *wait)?;
            let next = format!("popsicle next --topic {topic}");
            let mut response = respond(vec![("verification", json!(result).to_string())], next);
            if !result.passed {
                response.status = "failed";
            }
            Ok(response)
        }
        TopicAction::Depend { issue, on, remove } => {
            let all = if *remove {
                topics::undepend(store, issue, on)?
            } else {
                topics::depend(store, issue, on)?
            };
            let fields = vec![
                ("key", issue.clone()),
                ("depends_on", json!(all).to_string()),
            ];
            Ok(respond(fields, "popsicle next".into()))
        }
        TopicAction::Next { topic, product } => {
            let answer = next(store, topic.as_deref(), product.as_deref())?;
            let command = match &answer {
                // What leaves this machine waits for the user's word.
                Next::Do { offer, .. } if offer.outward => {
                    offer.topic.as_ref().map(|t| format!("popsicle wrapup {t}"))
                }
                Next::Do { offer, .. } => Some(offer.command.clone()),
                _ => None,
            };
            Ok(CommandResponse {
                status: "ok",
                next_step: command,
                fields: BTreeMap::from([("next_work".into(), json!(answer).to_string())]),
            })
        }
        TopicAction::Worktrees => {
            let home = crate::global_config::global_home()?;
            let id = storage::remote::config::workspace_id_of(&store.workspace.state);
            let all = match Registry::open_existing(&home)? {
                Some(registry) => registry.worktrees(Some(&id))?,
                None => Vec::new(),
            };
            let all: Vec<Value> = all
                .iter()
                .map(|t| {
                    let mut v = json!(t);
                    v["exists"] = std::path::Path::new(&t.path).is_dir().into();
                    v["created_at"] = storage::time::rfc3339(t.created_at).into();
                    if let Some(h) = &t.holder {
                        v["holder"]["since"] = storage::time::rfc3339(h.since).into();
                    }
                    v
                })
                .collect();
            let fields = vec![("worktrees", Value::from(all).to_string())];
            Ok(respond(
                fields,
                "popsicle worktree take --run <run_id>".into(),
            ))
        }
        TopicAction::Take { run } => {
            let path = store
                .run_row(run)?
                .and_then(|r| r.worktree_path)
                .unwrap_or_else(|| store.workspace.root.display().to_string());
            let mut there = LocalWorkspace::open_at(path.clone().into())?;
            topics::take(&mut there, run, true)?;
            let fields = vec![("run_id", run.clone()), ("worktree_path", path)];
            Ok(respond(
                fields,
                format!("popsicle pipeline next --run {run}"),
            ))
        }
    }
}

/// Where a delivery is and what comes next, as `next`, `wrapup` and topics
/// print it.
pub(crate) fn step_text(step: &Value) -> String {
    let s = |v: &Value| v.as_str().unwrap_or("-").to_string();
    if !step.is_object() {
        return String::new();
    }
    let phase = s(&step["phase"]);
    let mut out = format!("  now: {phase}: {}\n", s(&step["why"]));
    if let Some(command) = step["command"].as_str() {
        let how = match (step["outward"] == true, step["waits"] == true) {
            (true, _) => "next, after the user agreed",
            (_, true) => "look again",
            _ => "next",
        };
        out.push_str(&format!("  {how}: {command}\n"));
    }
    out
}

/// The terminal form of these responses.
pub fn text(response: &CommandResponse) -> Option<String> {
    let field = |k: &str| -> Option<Value> { serde_json::from_str(response.fields.get(k)?).ok() };
    let s = |v: &Value| v.as_str().unwrap_or("-").to_string();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out = String::new();
    if let Some(n) = field("next_work") {
        let waiting = |out: &mut String| {
            for w in list(&n["waiting"]) {
                let who = w["issue"].as_str().filter(|i| !i.is_empty());
                let who = who.or(w["topic"].as_str()).unwrap_or("-");
                let _ = writeln!(out, "  {who} {}: {}", s(&w["title"]), s(&w["why"]));
                if let Some(command) = w["command"].as_str() {
                    let _ = writeln!(out, "    look again: {command}");
                }
            }
        };
        let offer = |o: &Value| {
            let who = o["issue"].as_str().or(o["topic"].as_str()).unwrap_or("-");
            let place = o["directory"]
                .as_str()
                .map_or(String::new(), |d| format!("\n  in {d}"));
            let outward = match o["outward"] == true {
                true => "\n  (only after the user agreed: it leaves this machine)",
                false => "",
            };
            format!(
                "{who} {} ({}){place}\n  {}{outward}",
                s(&o["title"]),
                s(&o["why"]),
                s(&o["command"])
            )
        };
        match n["answer"].as_str()? {
            "do" => {
                let _ = writeln!(out, "do: {}", offer(&n["offer"]));
                for o in list(&n["others"]) {
                    let _ = writeln!(out, "or: {}", offer(&o));
                }
                if !list(&n["waiting"]).is_empty() {
                    out.push_str("waiting:\n");
                    waiting(&mut out);
                }
            }
            "wait" => {
                out.push_str("nothing can be done now:\n");
                waiting(&mut out);
            }
            _ => out.push_str(
                "nothing is left to do: no issue and no topic is open\n  whether a single issue was delivered: popsicle wrapup <KEY>\n",
            ),
        }
        return Some(out);
    }
    let topic_text = |out: &mut String, t: &Value| {
        let state = if t["closed"] == true { " (closed)" } else { "" };
        let _ = writeln!(out, "{} {}{state}", s(&t["id"]), s(&t["title"]));
        let place = &t["place"];
        if place.is_object() {
            let _ = writeln!(
                out,
                "  {} in {} on {}",
                s(&t["branch"]),
                s(&place["path"]),
                s(&place["machine_name"])
            );
        }
        for m in list(&t["members"]) {
            let stage = m["stage"]
                .as_str()
                .map_or(String::new(), |s| format!(" `{s}`"));
            let after: Vec<String> = list(&m["depends_on"]).iter().map(s).collect();
            let after = if after.is_empty() {
                String::new()
            } else {
                format!("  after {}", after.join(", "))
            };
            let _ = writeln!(
                out,
                "  {:<11} {} {}{stage}{after}",
                s(&m["state"]),
                s(&m["issue"]),
                s(&m["title"])
            );
            for r in list(&m["returned"]) {
                let _ = writeln!(out, "      {}", s(&r));
            }
        }
        let last = &t["last_verification"];
        if last.is_object() {
            let _ = writeln!(
                out,
                "  joint acceptance {} on {}{}",
                s(&last["status"]),
                s(&last["commit"]),
                match last["applies"] == false {
                    true => ", which is not what is there now",
                    false => "",
                }
            );
        }
        let pr = &t["pull_request"];
        if pr.is_object() {
            let url = pr["url"].as_str().unwrap_or("");
            let _ = writeln!(out, "  pull request: {} {url}", s(&pr["state"]));
        }
        let _ = write!(out, "{}", step_text(&t["delivery"]));
    };
    // `issue show` names the topic of an issue, too: that is not about a topic.
    if let Some(t) = field("topic").filter(|t| t["members"].is_array()) {
        topic_text(&mut out, &t);
        return Some(out);
    }
    if let Some(all) = field("topics") {
        for t in list(&all) {
            topic_text(&mut out, &t);
        }
        return Some(out);
    }
    if let Some(v) = field("verification") {
        let verdict = if v["passed"] == true {
            "passed"
        } else {
            "failed"
        };
        let how = if v["executed"] == true {
            ""
        } else {
            ", from the earlier result"
        };
        let _ = writeln!(
            out,
            "{} {verdict} on {}{how}",
            s(&v["topic"]),
            s(&v["commit"])
        );
        for i in list(&v["completed"]) {
            let _ = writeln!(out, "  completed {}", s(&i));
        }
        for r in list(&v["returned"]) {
            let _ = writeln!(out, "  sent back {}", s(&r["issue"]));
            for why in list(&r["reasons"]) {
                let _ = writeln!(out, "    {}", s(&why));
            }
        }
        for why in list(&v["unattributed"]) {
            let _ = writeln!(out, "  nobody's: {}", s(&why));
        }
        return Some(out);
    }
    let all = field("worktrees")?;
    for t in list(&all) {
        let who = t["holder"]["issue_key"]
            .as_str()
            .map_or("free".to_string(), |k| format!("{k} is writing"));
        let gone = if t["exists"] == true { "" } else { "  (gone)" };
        let _ = writeln!(out, "{}  {}  {who}{gone}", s(&t["path"]), s(&t["branch"]));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_refuses_what_it_does_not_understand() {
        let args = |l: &str| l.split(' ').map(str::to_string).collect::<Vec<_>>();
        assert_eq!(
            parse(&args("topic add t-1 --issue A-1 --alone")).unwrap(),
            TopicAction::Add {
                topic: "t-1".into(),
                issue: "A-1".into(),
                alone: true
            }
        );
        assert_eq!(
            parse(&args("issue depend A-2 --on A-1,A-3")).unwrap(),
            TopicAction::Depend {
                issue: "A-2".into(),
                on: vec!["A-1".into(), "A-3".into()],
                remove: false
            }
        );
        assert_eq!(
            parse(&args("next --topic t-1")).unwrap(),
            TopicAction::Next {
                topic: Some("t-1".into()),
                product: None
            }
        );
        for bad in [
            "topic",
            "topic create",
            "topic add t-1",
            "topic show",
            "topic verify t-1 --now",
            "issue depend A-1",
            "next A-1",
            "next --topic",
            "worktree take",
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad}");
        }
    }
}
