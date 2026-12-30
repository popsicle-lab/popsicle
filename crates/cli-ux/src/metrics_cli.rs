//! `popsicle metrics` and `popsicle problem` (PDR-027).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;
use storage::WorkspaceError;

use crate::workspace::LocalWorkspace;
use crate::{metrics, problem, CliError, CommandResponse};

pub const USAGE: &str = "popsicle metrics [--days <n>] [--product <p>] | metrics packs; popsicle problem <run_id> --check <check> --out <dir>";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetricsAction {
    Report {
        days: Option<u32>,
        product: Option<String>,
    },
    Packs,
    /// Material about a failed check; written here, sent nowhere.
    Problem {
        run_id: String,
        check: String,
        out: String,
    },
}

/// `args[0]` is `metrics` or `problem`.
pub fn parse(args: &[String]) -> Result<MetricsAction, CliError> {
    let invalid = |object: &str, message: String| {
        CliError::actionable("invalid-args", object, USAGE, message)
    };
    let is_problem = args[0] == "problem";
    let flags: &[&str] = if is_problem {
        &["--check", "--out"]
    } else {
        &["--days", "--product"]
    };
    let (mut names, mut values) = (Vec::new(), BTreeMap::new());
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        if flags.contains(&arg.as_str()) {
            let value = rest
                .next()
                .filter(|v| !v.is_empty() && !v.starts_with("--"))
                .ok_or_else(|| invalid(arg, format!("{arg} needs a value")))?;
            values.insert(arg.as_str(), value.clone());
        } else if arg.starts_with("--") {
            return Err(invalid(arg, format!("unknown flag {arg}")));
        } else {
            names.push(arg.as_str());
        }
    }
    if is_problem {
        let [run_id] = names[..] else {
            return Err(invalid("problem", "problem takes one run".into()));
        };
        let mut need = |flag: &str| {
            values
                .remove(flag)
                .ok_or_else(|| invalid(flag, format!("problem needs {flag}")))
        };
        return Ok(MetricsAction::Problem {
            run_id: run_id.into(),
            check: need("--check")?,
            out: need("--out")?,
        });
    }
    match (&names[..], values.is_empty()) {
        (["packs"], true) => Ok(MetricsAction::Packs),
        ([], _) => {
            let days = values.remove("--days").map(|t| {
                t.parse().ok().filter(|n| *n > 0).ok_or_else(|| {
                    invalid(
                        "--days",
                        format!("--days takes a number of days, not `{t}`"),
                    )
                })
            });
            Ok(MetricsAction::Report {
                days: days.transpose()?,
                product: values.remove("--product"),
            })
        }
        _ => Err(invalid(
            "metrics",
            "metrics takes nothing else, or `packs` alone".into(),
        )),
    }
}

pub fn run(
    store: &LocalWorkspace,
    action: &MetricsAction,
) -> Result<CommandResponse, WorkspaceError> {
    let (key, value, next): (_, Value, _) = match action {
        MetricsAction::Report { days, product } => (
            "metrics",
            metrics::report(store, *days, product.as_deref())?,
            None,
        ),
        MetricsAction::Packs => ("pack_metrics", metrics::pack_report(store)?, None),
        MetricsAction::Problem { run_id, check, out } => (
            "problem",
            problem::prepare(store, run_id, check, Path::new(out))?,
            Some(format!(
                "read the files in {out} yourself before you give them to anybody; popsicle sends nothing"
            )),
        ),
    };
    Ok(CommandResponse {
        status: "ok",
        next_step: next,
        fields: BTreeMap::from([(key.into(), value.to_string())]),
    })
}

/// The terminal form of `problem`.
pub fn text(response: &CommandResponse) -> Option<String> {
    let v: Value = serde_json::from_str(response.fields.get("problem")?).ok()?;
    let next = response.next_step.as_deref().unwrap_or_default();
    Some(format!(
        "written to {}, {} place(s) replaced\nnext: {next}\n",
        v["out"].as_str()?,
        v["replaced"]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_refuses_what_it_does_not_understand() {
        let args = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            parse(&args(&["metrics", "--days", "7"])).unwrap(),
            MetricsAction::Report {
                days: Some(7),
                product: None
            }
        );
        assert_eq!(
            parse(&args(&["metrics", "packs"])).unwrap(),
            MetricsAction::Packs
        );
        for bad in [
            &["metrics", "--days", "x"][..],
            &["metrics", "--days", "0"],
            &["metrics", "all"],
            &["metrics", "packs", "--days", "3"],
            &["problem", "R"],
            &["problem", "--check", "c", "--out", "o"],
            &["problem", "R", "--check", "c", "--out", "o", "--send"],
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
