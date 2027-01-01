//! `popsicle decision …`, `events` and `wrapup` (PDR-026).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use storage::WorkspaceError;

use crate::decisions::{self, Decision, Question};
use crate::workspace::{current_session_id, LocalWorkspace};
use crate::{events, wrapup, CliError, CommandResponse};

pub const USAGE: &str = "popsicle decision ask <question> [--issue A,B] [--topic <topic>] [--option <text>]... [--context <text>] [--not-blocking] [--supersedes <id>] | list | show <id> | answer <id> --option <n> | --other <text> --by <who> [--reason <text>] | shelve <id> --reason <text> --until <text> | --until-issue <KEY> | resume <id>; popsicle events [--since <n>] [--wait <seconds>] [--mainline]; popsicle wrapup <KEY|topic>";

/// How often a waiting `events` looks again.
const LOOK_EVERY: Duration = Duration::from_secs(2);
const LONGEST_WAIT_SECS: u64 = 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Option(u32),
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoordinationAction {
    Ask {
        question: String,
        context: String,
        options: Vec<String>,
        issues: Vec<String>,
        topic: Option<String>,
        not_blocking: bool,
        supersedes: Option<String>,
    },
    Decisions,
    Decision {
        id: String,
    },
    Answer {
        id: String,
        choice: Choice,
        by: String,
        reason: String,
    },
    Shelve {
        id: String,
        reason: String,
        until: String,
        until_issue: Option<String>,
    },
    Resume {
        id: String,
    },
    Events {
        since: u64,
        wait_secs: u64,
        mainline: bool,
    },
    Wrapup {
        target: String,
    },
}

/// `args[0]` is `decision`, `events` or `wrapup`.
pub fn parse(args: &[String]) -> Result<CoordinationAction, CliError> {
    let invalid = |object: &str, message: String| {
        CliError::actionable("invalid-args", object, USAGE, message)
    };
    let word = |i: usize| args.get(i).map(String::as_str).unwrap_or_default();
    let (sub, skip) = match word(0) {
        "decision" => (format!("decision {}", word(1)), 2),
        other => (other.to_string(), 1),
    };
    let (flags, switches, names): (&[&str], &[&str], usize) = match sub.as_str() {
        "decision ask" => (
            &[
                "--issue",
                "--topic",
                "--option",
                "--context",
                "--supersedes",
            ],
            &["--not-blocking"],
            1,
        ),
        "decision list" => (&[], &[], 0),
        "decision show" | "decision resume" => (&[], &[], 1),
        "decision answer" => (&["--option", "--other", "--by", "--reason"], &[], 1),
        "decision shelve" => (&["--reason", "--until", "--until-issue"], &[], 1),
        "events" => (&["--since", "--wait"], &["--mainline"], 0),
        "wrapup" => (&[], &[], 1),
        _ => return Err(invalid(word(0), format!("unknown command `{sub}`"))),
    };
    let mut positional = Vec::new();
    let mut values: BTreeMap<&str, Vec<String>> = BTreeMap::new();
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
            values.entry(arg.as_str()).or_default().push(value.clone());
        } else if arg.starts_with("--") {
            return Err(invalid(arg, format!("unknown flag {arg}")));
        } else {
            positional.push(arg.clone());
        }
    }
    if positional.len() != names {
        return Err(invalid(&sub, format!("{sub} takes {names} name(s)")));
    }
    if let Some((flag, _)) = values
        .iter()
        .find(|(flag, v)| v.len() > 1 && !(***flag == *"--option" && sub == "decision ask"))
    {
        return Err(invalid(flag, format!("{flag} is given twice")));
    }
    let name = positional.pop().unwrap_or_default();
    let options = match sub.as_str() {
        "decision ask" => values.remove("--option").unwrap_or_default(),
        _ => Vec::new(),
    };
    let mut one = |flag: &str| values.remove(flag).and_then(|mut v| v.pop());
    let number = |flag: &str, text: Option<String>| -> Result<u64, CliError> {
        text.map_or(Ok(0), |t| {
            t.parse()
                .map_err(|_| invalid(flag, format!("{flag} takes a number, not `{t}`")))
        })
    };
    Ok(match sub.as_str() {
        "decision ask" => CoordinationAction::Ask {
            question: name,
            context: one("--context").unwrap_or_default(),
            options,
            issues: one("--issue")
                .map(|t| crate::machine::split_list(&t))
                .unwrap_or_default(),
            topic: one("--topic"),
            not_blocking: on.contains(&"--not-blocking"),
            supersedes: one("--supersedes"),
        },
        "decision list" => CoordinationAction::Decisions,
        "decision show" => CoordinationAction::Decision { id: name },
        "decision resume" => CoordinationAction::Resume { id: name },
        "decision answer" => CoordinationAction::Answer {
            id: name,
            choice: match (one("--option"), one("--other")) {
                (Some(n), None) => Choice::Option(number("--option", Some(n))? as u32),
                (None, Some(text)) => Choice::Other(text),
                _ => {
                    return Err(invalid(
                        "--option",
                        "give either --option <n> or --other <text>".into(),
                    ))
                }
            },
            by: one("--by").ok_or_else(|| {
                invalid(
                    "--by",
                    "say who decided with --by; it is not for you to decide".into(),
                )
            })?,
            reason: one("--reason").unwrap_or_default(),
        },
        "decision shelve" => CoordinationAction::Shelve {
            id: name,
            reason: one("--reason").unwrap_or_default(),
            until: one("--until").unwrap_or_default(),
            until_issue: one("--until-issue"),
        },
        "wrapup" => CoordinationAction::Wrapup { target: name },
        _ => CoordinationAction::Events {
            since: number("--since", one("--since"))?,
            wait_secs: number("--wait", one("--wait"))?.min(LONGEST_WAIT_SECS),
            mainline: on.contains(&"--mainline"),
        },
    })
}

fn decision_json(store: &LocalWorkspace, d: &Decision) -> Value {
    let mut v = json!(d);
    v["due"] = decisions::is_due(store, d).into();
    let chosen = d.choice.and_then(|c| d.options.get(c as usize - 1));
    v["chosen"] = json!(chosen);
    v
}

pub fn run(
    store: &mut LocalWorkspace,
    action: &CoordinationAction,
) -> Result<CommandResponse, WorkspaceError> {
    let respond = |key: &str, value: Value, next: Option<String>| CommandResponse {
        status: "ok",
        next_step: next,
        fields: BTreeMap::from([(key.to_string(), value.to_string())]),
    };
    let shown = |store: &LocalWorkspace, d: &Decision| {
        let next = match d.standing {
            decisions::Standing::Asked => {
                format!("popsicle decision answer {} --option <n> --by <who>", d.id)
            }
            decisions::Standing::Shelved => format!("popsicle decision resume {}", d.id),
            decisions::Standing::Decided => "popsicle next".into(),
        };
        respond("decision", decision_json(store, d), Some(next))
    };
    let session = current_session_id();
    let session = session.as_deref();
    match action {
        CoordinationAction::Ask {
            question,
            context,
            options,
            issues,
            topic,
            not_blocking,
            supersedes,
        } => {
            let mut issues = issues.clone();
            if let Some(id) = topic {
                let topic = crate::topics::get(store, id)?;
                issues.extend(topic.members.into_iter().map(|m| m.issue));
            }
            issues.dedup();
            let q = Question {
                question: question.clone(),
                context: context.clone(),
                options: options.clone(),
                issues,
                not_blocking: *not_blocking,
                supersedes: supersedes.clone(),
            };
            let d = decisions::ask(store, &q, session)?;
            let mut response = shown(store, &d);
            // Whoever asked goes on with something else.
            response.next_step = Some("popsicle next".into());
            Ok(response)
        }
        CoordinationAction::Decisions => {
            let all = decisions::list(&store.workspace)?;
            let all: Vec<Value> = all.iter().map(|d| decision_json(store, d)).collect();
            Ok(respond(
                "decisions",
                all.into(),
                Some("popsicle decision show <id>".into()),
            ))
        }
        CoordinationAction::Decision { id } => {
            let d = decisions::get(&store.workspace, id)?;
            Ok(shown(store, &d))
        }
        CoordinationAction::Answer {
            id,
            choice,
            by,
            reason,
        } => {
            let d = match choice {
                Choice::Option(n) => decisions::answer(store, id, *n, by, reason, session)?,
                Choice::Other(text) => {
                    decisions::answer_otherwise(store, id, text, by, reason, session)?
                }
            };
            Ok(shown(store, &d))
        }
        CoordinationAction::Shelve {
            id,
            reason,
            until,
            until_issue,
        } => {
            let d = decisions::shelve(store, id, reason, until, until_issue.as_deref())?;
            Ok(shown(store, &d))
        }
        CoordinationAction::Resume { id } => {
            let d = decisions::resume(store, id)?;
            Ok(shown(store, &d))
        }
        CoordinationAction::Events {
            since,
            wait_secs,
            mainline,
        } => {
            let clock = Instant::now();
            let wait = Duration::from_secs(*wait_secs);
            // GitHub is asked once, not with every look.
            let mut ask_mainline = *mainline;
            let (new, last) = loop {
                let (new, last) = events::since(store, *since, ask_mainline)?;
                ask_mainline = false;
                let left = wait.saturating_sub(clock.elapsed());
                if !new.is_empty() || left.is_zero() {
                    break (new, last);
                }
                std::thread::sleep(left.min(LOOK_EVERY));
            };
            let mut response = respond(
                "events",
                json!(new),
                Some(format!("popsicle events --since {last} --wait 60")),
            );
            response.fields.insert("last".into(), last.to_string());
            Ok(response)
        }
        CoordinationAction::Wrapup { target } => {
            let seen = wrapup::look(store, target)?;
            let finished = seen["finished"] == true;
            let step = &seen["step"];
            let next = (step["outward"] != true)
                .then(|| step["command"].as_str().map(str::to_string))
                .flatten();
            let mut response = respond("wrapup", seen, next);
            if !finished {
                response.status = "failed";
            }
            Ok(response)
        }
    }
}

/// The terminal form of these responses.
pub fn text(response: &CommandResponse) -> Option<String> {
    let field = |k: &str| -> Option<Value> { serde_json::from_str(response.fields.get(k)?).ok() };
    let s = |v: &Value| v.as_str().unwrap_or("-").to_string();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let mut out = String::new();
    let brief = |d: &Value| {
        let about: Vec<String> = list(&d["issues"]).iter().map(s).collect();
        let state = match d["standing"].as_str() {
            Some("decided") => format!("decided: {} ({})", s(&d["chosen"]), s(&d["decided_by"])),
            Some("shelved") => format!("shelved until {}", s(&d["shelved"]["until"])),
            _ => "open".to_string(),
        };
        let due = if d["due"] == true { ", due" } else { "" };
        let own = if d["self_answered"] == true {
            "  [answered by the session that asked]"
        } else {
            ""
        };
        format!(
            "{} {}  {state}{due}  {}{own}",
            s(&d["id"]),
            s(&d["question"]),
            about.join(", ")
        )
    };
    if let Some(d) = field("decision").filter(Value::is_object) {
        let _ = writeln!(out, "{}", brief(&d));
        if let Some(context) = d["context"].as_str() {
            let _ = writeln!(out, "  {context}");
        }
        for (i, o) in list(&d["options"]).iter().enumerate() {
            let mark = if d["choice"] == i + 1 { "*" } else { " " };
            let _ = writeln!(out, " {mark}{}. {}", i + 1, s(o));
        }
        for (what, v) in [
            ("why", &d["reason"]),
            ("put off because", &d["shelved"]["reason"]),
        ] {
            if let Some(v) = v.as_str() {
                let _ = writeln!(out, "  {what}: {v}");
            }
        }
        if let Some(next) = &response.next_step {
            let _ = writeln!(out, "next: {next}");
        }
        return Some(out);
    }
    if let Some(all) = field("decisions") {
        for d in list(&all) {
            let _ = writeln!(out, "{}", brief(&d));
        }
        if out.is_empty() {
            out.push_str("no questions\n");
        }
        return Some(out);
    }
    if let Some(all) = field("events").filter(Value::is_array) {
        for e in list(&all) {
            let _ = writeln!(
                out,
                "{} {} {}  {}",
                e["seq"],
                s(&e["at"]),
                s(&e["kind"]),
                s(&e["text"])
            );
            if let Some(command) = e["command"].as_str() {
                let _ = writeln!(out, "    {command}");
            }
        }
        if out.is_empty() {
            out.push_str("nothing new\n");
        }
        if let Some(next) = &response.next_step {
            let _ = writeln!(out, "next: {next}");
        }
        return Some(out);
    }
    let w = field("wrapup")?;
    let verdict = if w["finished"] == true {
        "finished"
    } else {
        "not finished"
    };
    let _ = writeln!(out, "{}: {verdict}", s(&w["target"]));
    for i in list(&w["items"]) {
        let _ = writeln!(
            out,
            "  {:<8} {:<11} {}",
            s(&i["answer"]),
            s(&i["what"]),
            s(&i["detail"])
        );
    }
    out.push_str(&crate::topic_cli::step_text(&w["step"]));
    for n in list(&w["notes"]) {
        let _ = writeln!(out, "  note: {}", s(&n));
    }
    for d in list(&w["self_answered"]) {
        let _ = writeln!(
            out,
            "  look at  {} was answered by the session that asked",
            s(&d)
        );
    }
    if w["finished"] == true && w["directory_gone"] == false {
        let _ = writeln!(
            out,
            "  {} can be removed when you no longer need it",
            s(&w["directory"])
        );
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_refuses_what_it_does_not_understand() {
        let args = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let asked = parse(&args(&[
            "decision", "ask", "which?", "--issue", "A-1,A-2", "--option", "a", "--option", "b",
        ]));
        let Ok(CoordinationAction::Ask {
            options, issues, ..
        }) = asked
        else {
            panic!("{asked:?}")
        };
        assert_eq!((options.len(), issues.len()), (2, 2));
        assert_eq!(
            parse(&args(&["events", "--since", "7", "--wait", "5"])).unwrap(),
            CoordinationAction::Events {
                since: 7,
                wait_secs: 5,
                mainline: false
            }
        );
        for bad in [
            &["decision"][..],
            &["decision", "ask"],
            &["decision", "answer", "d-1", "--option", "1"],
            &["decision", "answer", "d-1", "--by", "x"],
            &[
                "decision", "answer", "d-1", "--option", "1", "--other", "x", "--by", "x",
            ],
            &["decision", "answer", "d-1", "--option", "one", "--by", "x"],
            &[
                "decision", "answer", "d-1", "--option", "1", "--option", "2", "--by", "x",
            ],
            &["events", "--since", "x"],
            &["events", "now"],
            &["wrapup"],
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
