//! `acceptance.intent#ReuseCheckResultOnSameCommit` on the gate itself: a
//! first run executes a check, a second one asks for it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use cli_ux::gate::{evaluate_stage_gates, CheckRecord, GateContext};
use cli_ux::project_config::CheckBinding;
use cli_ux::workspace::RunEvidence;
use skill_runtime::GateSpec;

use crate::{git, some_of, Dir, Outcome, Rejected};

#[derive(Debug, Clone)]
pub struct CheckReuse {
    pub enabled: bool,
    pub red_check: bool,
    pub forced_rerun: bool,
    pub both_clean: bool,
    pub same_commit: bool,
    pub same_fingerprint: bool,
    pub same_environment: bool,
    pub source_executed: bool,
    pub latest_passed: bool,
    pub evidence_intact: bool,
    pub units: i64,
    pub covered: i64,
    pub passed: bool,
    pub command_runs: i64,
    pub source_named: bool,
}

struct World {
    _dir: Dir,
    root: PathBuf,
    state: PathBuf,
    check: &'static str,
}

impl World {
    fn new(check: &'static str) -> Self {
        let dir = Dir::new("reuse");
        let (root, state) = (dir.0.join("repo"), dir.0.join("state"));
        std::fs::create_dir_all(&root).expect("root");
        std::fs::create_dir_all(state.join("runs")).expect("runs");
        git(&root, &["init", "-q"]);
        git(&root, &["commit", "-q", "--allow-empty", "-m", "one"]);
        Self {
            _dir: dir,
            root,
            state,
            check,
        }
    }

    fn set_units(&self, units: i64) {
        let lines: String = (0..units).map(|i| format!("unit-{i}\n")).collect();
        std::fs::write(self.state.join("units"), lines).expect("units");
    }

    /// The check as project configuration; `reuse` and what it runs vary.
    fn binding(&self, reuse: bool, exit: i32, note: &str) -> CheckBinding {
        let state = self.state.display();
        let mut config = serde_json::json!({
            "run": format!("echo x >> {state}/runs-of-command; : {note}; echo proof > {{evidence_dir}}/proof; exit {exit}"),
            "evidence": "{evidence_dir}/proof",
            "scope": format!("cat {state}/units"),
        });
        if reuse {
            config["reuse"] = "same-commit".into();
        }
        serde_json::from_value(config).expect("binding")
    }

    fn ask(&self, run: &str, binding: CheckBinding, machine: &str, no_reuse: bool) -> CheckRecord {
        let checks = BTreeMap::from([(self.check.to_string(), binding)]);
        let ctx = GateContext {
            root: &self.root,
            state_dir: &self.state,
            product: "p",
            run_id: run,
            stage: "verify",
            base_sha: "",
            checks: &checks,
            machine: Some(machine.into()),
            finished: Vec::new(),
            no_reuse,
        };
        let gate = GateSpec::Check(self.check.into());
        let report = evaluate_stage_gates(&ctx, &[gate]).remove(0);
        report.record.expect("record")
    }

    fn save(&self, run: &str, checks: Vec<CheckRecord>) {
        let evidence = RunEvidence {
            run_id: run.into(),
            checks,
        };
        let path = self.state.join("runs").join(format!("{run}.evidence.json"));
        std::fs::write(path, serde_json::to_vec(&evidence).expect("json")).expect("evidence");
    }

    fn executions(&self) -> i64 {
        std::fs::read_to_string(self.state.join("runs-of-command"))
            .map_or(0, |t| t.lines().count() as i64)
    }
}

pub fn reuse(c: &mut CheckReuse) -> Outcome {
    if c.units > 0 {
        some_of(c.covered, c.units)?;
    }
    let w = World::new(if c.red_check { "accept-red" } else { "accept" });
    // The first run finds what `covered` says there is, at least one unit:
    // a scope that prints nothing makes a result useless for other reasons.
    w.set_units(c.covered.clamp(1, 50));
    let source_scope = c.covered > 0;
    let mut source = w.ask("R1", w.binding(true, 0, "a"), "here", false);
    assert_eq!(source.status, "passed", "{}", source.detail);
    if !source_scope {
        source.scope = vec!["something-else".into()];
    }
    if !c.source_executed {
        source.reused_from = vec![serde_json::from_value(serde_json::json!({
            "run_id": "R0", "stage": "verify", "started_at": 0, "finished_at": 0
        }))
        .expect("source")];
    }
    let evidence = PathBuf::from(&source.evidence.as_ref().expect("evidence").path);
    let mut checks = vec![source.clone()];
    if !c.latest_passed {
        let mut failed = source;
        failed.status = "failed".into();
        failed.finished_at += 10;
        checks.push(failed);
    }
    w.save("R1", checks);
    if !c.evidence_intact {
        std::fs::write(w.root.join(evidence), "other").expect("alter");
    }
    if !c.same_commit {
        git(&w.root, &["commit", "-q", "--allow-empty", "-m", "two"]);
    }
    if !c.both_clean {
        std::fs::write(w.root.join("untracked"), "x").expect("dirty");
    }
    w.set_units(c.units.clamp(0, 50));
    let before = w.executions();
    let note = if c.same_fingerprint { "a" } else { "b" };
    let machine = if c.same_environment { "here" } else { "there" };
    let asked = w.ask("R2", w.binding(c.enabled, 0, note), machine, c.forced_rerun);
    if asked.reused_from.is_empty() {
        return Err(Rejected);
    }
    c.passed = asked.status == "passed";
    c.command_runs += w.executions() - before;
    c.source_named = asked.detail.contains("R1");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claim;

    #[test]
    fn a_unit_without_a_result_makes_the_check_run() {
        let all = CheckReuse {
            enabled: true,
            red_check: false,
            forced_rerun: false,
            both_clean: true,
            same_commit: true,
            same_fingerprint: true,
            same_environment: true,
            source_executed: true,
            latest_passed: true,
            evidence_intact: true,
            units: 3,
            covered: 3,
            passed: false,
            command_runs: 1,
            source_named: false,
        };
        reuse(&mut all.clone()).expect("all three are covered");
        for covered in [2, 1, 0] {
            let mut c = CheckReuse {
                covered,
                ..all.clone()
            };
            claim!(reuse(&mut c).is_err() && !c.passed, "{covered} of 3");
        }
    }
}
