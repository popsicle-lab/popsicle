//! `artifacts.intent` on real reports of intent-lang and the gate.

use std::collections::BTreeMap;
use std::path::Path;

use cli_ux::gate::{evaluate_stage_gates, CheckRecord, GateContext};
use cli_ux::project_config::{AgentLanguage, CheckBinding};
use serde_json::Value;
use skill_runtime::GateSpec;

use crate::{git, Dir, Outcome, Rejected};

#[derive(Debug, Clone)]
pub struct Evidence {
    pub reports: i64,
    pub supported: i64,
    pub command_passed: bool,
    pub unproven: i64,
    pub check_passed: bool,
    pub unproven_shown: i64,
}

#[derive(Debug, Clone)]
pub struct Comparison {
    pub tool_supported: bool,
    pub tightened: i64,
    pub undetermined: i64,
    pub tightened_listed: i64,
    pub undetermined_listed: i64,
    pub described: bool,
}

pub(crate) fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../cli-ux/tests/fixtures/intent")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).expect("fixture")).expect("json")
}

/// A check that writes `reports` and exits as told.
pub(crate) fn check(reports: &[Value], ok: bool) -> CheckRecord {
    let dir = Dir::new("artifacts");
    let (root, state, src) = (dir.0.join("repo"), dir.0.join("state"), dir.0.join("src"));
    for d in [&root, &state, &src] {
        std::fs::create_dir_all(d).expect("dir");
    }
    git(&root, &["init", "-q"]);
    git(&root, &["commit", "-q", "--allow-empty", "-m", "one"]);
    for (i, report) in reports.iter().enumerate() {
        std::fs::write(src.join(format!("r{i}.json")), report.to_string()).expect("report");
    }
    let binding = CheckBinding {
        run: Some(format!(
            "cp {}/*.json {{evidence_dir}}/ 2>/dev/null; exit {}",
            src.display(),
            i32::from(!ok)
        )),
        ..Default::default()
    };
    let checks = BTreeMap::from([("accept".to_string(), binding)]);
    let ctx = GateContext {
        root: &root,
        state_dir: &state,
        product: "p",
        run_id: "R1",
        stage: "verify",
        base_sha: "",
        checks: &checks,
        machine: None,
        finished: Vec::new(),
        no_reuse: false,
    };
    let gate = GateSpec::Check("accept".into());
    let report = evaluate_stage_gates(&ctx, &[gate]).remove(0);
    report.record.expect("record")
}

pub fn accept_check(e: &mut Evidence) -> Outcome {
    let (reports, supported) = (u32::try_from(e.reports)?, u32::try_from(e.supported)?);
    // There cannot be more understood reports than reports.
    u32::checked_sub(reports, supported).ok_or(Rejected)?;
    let written: Vec<Value> = (0..reports.min(20))
        .map(|i| {
            let mut report = fixture("pass.json");
            if i >= supported {
                report["schema_version"] = 99.into();
            }
            report
        })
        .collect();
    if check(&written, e.command_passed).status != "passed" {
        return Err(Rejected);
    }
    e.check_passed = true;
    Ok(())
}

pub fn report_unproven(e: &mut Evidence) -> Outcome {
    let unproven = u32::try_from(e.unproven)?;
    let mut report = fixture("pass.json");
    let clauses = report["clauses"].as_array_mut().expect("clauses");
    let gaps = ["manual-by-decision", "no-binding", "not-observable"];
    clauses.extend((0..unproven).map(|i| {
        serde_json::json!({
            "id": format!("Extra/c{i}"), "status": "manual-pending", "gap": gaps[i as usize % 3]
        })
    }));
    let written = if e.reports > 0 { vec![report] } else { vec![] };
    let record = check(&written, true);
    let acceptance = record.acceptance.ok_or(Rejected)?;
    e.unproven_shown = i64::from(acceptance.unproven());
    Ok(())
}

pub fn describe_changes(c: &mut Comparison) -> Outcome {
    let (tightened, undetermined) = (u32::try_from(c.tightened)?, u32::try_from(c.undetermined)?);
    let mut artifact = fixture("impact.json");
    if !c.tool_supported {
        artifact["schema_version"] = 1.into();
    }
    let all = artifact["diff"]["changes"].as_array_mut().expect("changes");
    let sample = |direction: &str| {
        all.iter()
            .find(|c| c["precondition"]["direction"] == direction)
            .cloned()
            .expect("sample")
    };
    let (tighter, unknown) = (sample("tighter"), sample("undetermined"));
    let named = |sample: &Value, kind: &str, n: u32| -> Vec<Value> {
        let make = |i| {
            let mut change = sample.clone();
            change["name"] = format!("{kind}{i}").into();
            change
        };
        (0..n).map(make).collect()
    };
    *all = named(&tighter, "Tight", tightened);
    all.extend(named(&unknown, "Unknown", undetermined));
    cli_ux::intent_artifacts::version_of(&artifact, "intent.impact").map_err(|_| Rejected)?;
    let text = cli_ux::spec_changes::markdown(&artifact, "p", "a", Some("b"), AgentLanguage::En);
    let count = |start: &str| text.lines().filter(|l| l.starts_with(start)).count() as i64;
    c.tightened_listed = count("- `Tight");
    c.undetermined_listed = count("- `Unknown");
    c.described = true;
    Ok(())
}
