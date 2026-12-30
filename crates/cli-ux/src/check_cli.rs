//! `popsicle check run | delegate | results` (PDR-025).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use storage::WorkspaceError;

use crate::external::{self, Candidate};
use crate::github::GitHub;
use crate::workspace::LocalWorkspace;
use crate::{CliError, CommandResponse};

pub const USAGE: &str = "popsicle check run <check> --out <dir> [--product <p>] [--base <commit>]; popsicle check delegate|results <check> --run <run_id> | --topic <topic>";

/// Whose evidence a check is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum For {
    Run(String),
    Topic(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckAction {
    /// Run a check in this checkout, without a workspace: what a workflow does.
    Run {
        check: String,
        out: String,
        product: String,
        base: String,
    },
    /// Start the workflow the project named for it.
    Delegate { check: String, of: For },
    /// Runs of that workflow for this commit, and which one counts.
    Results { check: String, of: For },
}

pub fn parse(args: &[String]) -> Result<CheckAction, CliError> {
    let invalid = |object: &str, message: String| {
        CliError::actionable("invalid-args", object, USAGE, message)
    };
    let sub = args.get(1).map(String::as_str).unwrap_or_default();
    let flags: &[&str] = match sub {
        "run" => &["--out", "--product", "--base"],
        "delegate" | "results" => &["--run", "--topic"],
        _ => return Err(invalid("check", format!("unknown command `check {sub}`"))),
    };
    let (mut names, mut values) = (Vec::new(), BTreeMap::new());
    let mut rest = args.iter().skip(2);
    while let Some(arg) = rest.next() {
        if flags.contains(&arg.as_str()) {
            // An empty value is what a workflow passes for an unset input.
            let value = rest
                .next()
                .filter(|v| !v.starts_with("--"))
                .ok_or_else(|| invalid(arg, format!("{arg} needs a value")))?;
            values.insert(arg.as_str(), value.clone());
        } else if arg.starts_with("--") {
            return Err(invalid(arg, format!("unknown flag {arg}")));
        } else {
            names.push(arg.clone());
        }
    }
    let [check] = &names[..] else {
        return Err(invalid("check", format!("check {sub} takes one check")));
    };
    let check = check.clone();
    if sub == "run" {
        return Ok(CheckAction::Run {
            check,
            out: values
                .remove("--out")
                .filter(|v| !v.is_empty())
                .ok_or_else(|| invalid("--out", "check run needs --out".into()))?,
            product: values.remove("--product").unwrap_or_default(),
            base: values.remove("--base").unwrap_or_default(),
        });
    }
    let of = match (values.remove("--run"), values.remove("--topic")) {
        (Some(run), None) => For::Run(run),
        (None, Some(topic)) => For::Topic(topic),
        _ => {
            return Err(invalid(
                "check",
                format!("check {sub} needs --run or --topic"),
            ))
        }
    };
    Ok(match sub {
        "delegate" => CheckAction::Delegate { check, of },
        _ => CheckAction::Results { check, of },
    })
}

/// The checkout the current directory is in.
fn checkout() -> Result<PathBuf, WorkspaceError> {
    let here = std::env::current_dir().map_err(|e| WorkspaceError::Io(e.to_string()))?;
    let root = here
        .ancestors()
        .find(|d| d.join(".popsicle/project.yaml").is_file());
    root.map(Path::to_path_buf).ok_or_else(|| {
        WorkspaceError::NotFound(".popsicle/project.yaml in this directory or above".into())
    })
}

/// `check run`: needs the repository and nothing else.
pub fn run_here(
    check: &str,
    out: &str,
    product: &str,
    base: &str,
) -> Result<CommandResponse, WorkspaceError> {
    let record = external::run_check(&checkout()?, check, product, base, Path::new(out))?;
    // A red step is judged by its clauses, by whoever takes the result.
    let done = record.status == "passed"
        || (check == crate::check_reuse::RED_CHECK && record.acceptance.is_some());
    let fields = BTreeMap::from([
        ("check".to_string(), check.to_string()),
        ("result".into(), record.status.clone()),
        ("commit".into(), record.commit.clone().unwrap_or_default()),
        ("detail".into(), record.detail.clone()),
        ("out".into(), out.to_string()),
    ]);
    Ok(CommandResponse {
        status: if done { "ok" } else { "failed" },
        next_step: Some(format!("upload {out} as an artifact of the workflow run")),
        fields,
    })
}

fn candidate_json(c: &Candidate) -> Value {
    json!({
        "run_id": c.run_id,
        "url": c.url,
        "event": c.event,
        "pending": c.pending,
        "counts": c.refused.is_none(),
        "why_not": c.refused,
        "result": c.record.as_ref().map(|r| r.status.clone()),
        "source": c.record.as_ref().and_then(|r| r.external.clone()),
    })
}

pub fn run(
    store: &mut LocalWorkspace,
    action: &CheckAction,
) -> Result<CommandResponse, WorkspaceError> {
    let (check, of, start) = match action {
        CheckAction::Run {
            check,
            out,
            product,
            base,
        } => return run_here(check, out, product, base),
        CheckAction::Delegate { check, of } => (check, of, true),
        CheckAction::Results { check, of } => (check, of, false),
    };
    let host = GitHub::open(&store.workspace.root)?;
    let mut all = Vec::new();
    store.with_check(of, check, |ctx| {
        if start {
            external::delegate(&host, ctx, check)?;
            all.push(json!({ "product": ctx.product, "started": true }));
            return Ok(());
        }
        let found = external::collect(&host, ctx, check)?;
        let runs: Vec<Value> = found.iter().map(candidate_json).collect();
        all.push(json!({ "product": ctx.product, "runs": runs }));
        Ok(())
    })?;
    let target = match of {
        For::Run(id) => format!("--run {id}"),
        For::Topic(id) => format!("--topic {id}"),
    };
    let next = match (start, of) {
        (true, _) => format!("popsicle check results {check} {target}"),
        (_, For::Run(id)) => format!("popsicle pipeline stage complete <stage> --run {id}"),
        (_, For::Topic(id)) => format!("popsicle topic verify {id}"),
    };
    Ok(CommandResponse {
        status: "ok",
        next_step: Some(next),
        fields: BTreeMap::from([("external".into(), Value::from(all).to_string())]),
    })
}

/// The terminal form of `check delegate` and `check results`.
pub fn text(response: &CommandResponse) -> Option<String> {
    let all: Value = serde_json::from_str(response.fields.get("external")?).ok()?;
    let mut out = String::new();
    for p in all.as_array()? {
        let product = p["product"].as_str().unwrap_or("-");
        if p["started"] == true {
            let _ = writeln!(out, "{product}: GitHub was asked to run it");
            continue;
        }
        let runs = p["runs"].as_array().map(Vec::as_slice).unwrap_or_default();
        if runs.is_empty() {
            let _ = writeln!(out, "{product}: no run for this commit");
        }
        for r in runs {
            let said = match (r["counts"] == true, r["pending"] == true) {
                (true, _) => format!("counts: {}", r["result"].as_str().unwrap_or("-")),
                (_, true) => "running".to_string(),
                _ => format!("does not count: {}", r["why_not"].as_str().unwrap_or("-")),
            };
            let _ = writeln!(
                out,
                "{product}: {}  {said}",
                r["url"].as_str().unwrap_or("-")
            );
        }
    }
    if let Some(next) = &response.next_step {
        let _ = writeln!(out, "next: {next}");
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_refuses_what_it_does_not_understand() {
        let args = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse(&args(&[
                "check", "run", "accept", "--out", "o", "--base", ""
            ]))
            .unwrap(),
            CheckAction::Run {
                check: "accept".into(),
                out: "o".into(),
                product: String::new(),
                base: String::new(),
            }
        );
        assert_eq!(
            parse(&args(&["check", "results", "unit", "--topic", "t-1"])).unwrap(),
            CheckAction::Results {
                check: "unit".into(),
                of: For::Topic("t-1".into())
            }
        );
        for bad in [
            &["check"][..],
            &["check", "run", "accept"],
            &["check", "run", "--out", "o"],
            &["check", "delegate", "accept"],
            &["check", "delegate", "a", "--run", "R", "--topic", "t"],
            &["check", "results", "a", "b", "--run", "R"],
            &["check", "run", "a", "--out", "o", "--now"],
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
