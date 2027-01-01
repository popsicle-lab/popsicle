//! Reuse of check results on the same commit (PDR-015, PDR-017).
//!
//! A check that declares `reuse: same-commit` takes over an earlier result
//! instead of running, when that result was really executed, passed, and
//! nothing it depends on differs. Any doubt means the check runs.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::gate::{sha256_file, tail, CheckRecord, EvidenceFile, GateContext};
use crate::project_config::CheckBinding;
use crate::reason::Reason;
use crate::workspace::{artifacts_rel, RunEvidence, RUNS_DIR};

/// The red step of the spec pipelines: expected to fail, executed every time.
pub(crate) const RED_CHECK: &str = "accept-red";

/// An executed result a check took over.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReusedResult {
    pub run_id: String,
    pub stage: String,
    pub started_at: u64,
    pub finished_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance: Option<crate::intent_artifacts::Acceptance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clauses: Option<EvidenceFile>,
}

pub(crate) fn enabled(name: &str, binding: &CheckBinding) -> bool {
    binding.reuse.is_some() && name != RED_CHECK
}

fn uses(binding: &CheckBinding, placeholder: &str) -> bool {
    [
        &binding.run,
        &binding.evidence,
        &binding.scope,
        &binding.environment,
    ]
    .into_iter()
    .flatten()
    .any(|text| text.contains(placeholder))
}

/// Whether a result holds only for the base commit it was asked with.
pub(crate) fn uses_base(binding: &CheckBinding) -> bool {
    binding.scope.is_none() && uses(binding, "{base_sha}")
}

/// Digest of everything but the commit that decides a check's result: its
/// configuration before interpolation, plus the placeholder values that change
/// what it verifies. `{run_id}` and `{evidence_dir}` only say where output
/// goes; a declared `scope` stands in for `{base_sha}`.
pub(crate) fn fingerprint(ctx: &GateContext, name: &str, binding: &CheckBinding) -> String {
    let parts = serde_json::json!({
        "check": name,
        "run": binding.run,
        "evidence": binding.evidence,
        "assert": binding.assert,
        "scope": binding.scope,
        "environment": binding.environment,
        "product": ctx.product,
        "stage": uses(binding, "{stage}").then_some(ctx.stage),
        "base_sha": uses_base(binding).then_some(ctx.base_sha),
    });
    storage::remote::sha256_hex(parts.to_string().as_bytes())
}

/// What a project's `scope` or `environment` command prints. Printing nothing
/// is an error: it would compare equal to anything.
fn ask(ctx: &GateContext, what: &str, command: &str) -> Result<String, String> {
    let command = ctx.interpolate(command);
    let output = Command::new("sh")
        .arg("-c")
        .arg(&command)
        .current_dir(ctx.root)
        .envs(ctx.command_env())
        .output()
        .map_err(|e| format!("failed to run {what} `{command}`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{what} `{command}` exited {}: {}",
            output.status.code().unwrap_or(-1),
            tail(&String::from_utf8_lossy(&output.stderr), 3)
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        return Err(format!("{what} `{command}` printed nothing"));
    }
    Ok(text)
}

/// Units the `scope` command prints, one per line.
pub(crate) fn scope_units(ctx: &GateContext, scope: &str) -> Result<Vec<String>, String> {
    let mut units: Vec<String> = ask(ctx, "scope", scope)?
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    units.sort();
    units.dedup();
    Ok(units)
}

/// What the declared `environment` command prints. Without one, results are
/// tied to this machine, which then has to be known.
pub(crate) fn environment(
    ctx: &GateContext,
    binding: &CheckBinding,
) -> Result<Option<String>, String> {
    match &binding.environment {
        Some(command) => ask(ctx, "environment", command).map(Some),
        None if ctx.machine.is_some() => Ok(None),
        None => Err("this machine cannot be identified".into()),
    }
}

/// Whether `record` comes from an environment equal to the one here, as its
/// command prints it or as the machine is known; `None` when it does not say.
fn same_environment(
    binding: &CheckBinding,
    record: &CheckRecord,
    environment: Option<&String>,
    machine: Option<&String>,
) -> Option<bool> {
    let (theirs, ours) = match binding.environment {
        Some(_) => (&record.environment, environment),
        None => (&record.machine, machine),
    };
    theirs.as_ref().map(|t| Some(t) == ours)
}

/// Where a checkout is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Head {
    pub commit: Option<String>,
    pub dirty: bool,
}

/// What `environment` commands print, each asked once.
#[derive(Default)]
pub struct Environments(RefCell<BTreeMap<String, Result<Option<String>, String>>>);

impl Environments {
    fn of(&self, ctx: &GateContext, binding: &CheckBinding) -> Result<Option<String>, String> {
        let key = binding.environment.as_deref().unwrap_or_default();
        let key = ctx.interpolate(key);
        if let Some(known) = self.0.borrow().get(&key) {
            return known.clone();
        }
        let said = environment(ctx, binding);
        self.0.borrow_mut().insert(key, said.clone());
        said
    }
}

/// `cli-ux/map#JudgeEvidence`: why the result of an earlier check says nothing
/// about `head`; empty when it does. These are the conditions a result is
/// reused on, except that it may have failed and may be a reused one itself.
pub fn misfits(
    ctx: &GateContext,
    run_id: &str,
    record: &CheckRecord,
    head: &Head,
    environments: &Environments,
) -> Vec<Reason> {
    let mut out = Vec::new();
    let mut add = |code: &'static str, args: serde_json::Value, text: String| {
        out.push(Reason::new(code, args, text));
    };
    let none = serde_json::json!({});
    if record.commit.is_none() || record.commit != head.commit {
        let commit = record.commit.as_deref().unwrap_or("?");
        let short = commit.get(..10).unwrap_or(commit);
        add(
            "other_commit",
            serde_json::json!({ "commit": commit }),
            format!("it is of another commit, {short}"),
        );
    }
    if record.dirty {
        let text = "the checkout had changes of its own then";
        add("changed_then", none.clone(), text.into());
    }
    if head.dirty {
        let text = "the checkout has changes that are not committed";
        add("changed_now", none.clone(), text.into());
    }
    let binding = ctx.checks.get(&record.check).filter(|b| b.skip.is_none());
    match binding {
        Some(b) if record.fingerprint.as_deref() == Some(&*fingerprint(ctx, &record.check, b)) => {}
        _ => add(
            "other_config",
            serde_json::json!({ "check": record.check }),
            format!("`{}` is configured differently now", record.check),
        ),
    }
    if let Some(binding) = binding {
        let same = environments
            .of(ctx, binding)
            .map(|here| same_environment(binding, record, here.as_ref(), ctx.machine.as_ref()));
        match same {
            Ok(Some(true)) => {}
            Ok(Some(false)) => {
                let text = "it was found with other tools or on another machine";
                add("other_environment", none.clone(), text.into());
            }
            Ok(None) | Err(_) => {
                let text = "it cannot be told whether the environment is the same";
                add("environment_unknown", none.clone(), text.into());
            }
        }
        let whole = if record.reused_from.is_empty() {
            intact(ctx, binding, run_id, record).is_some()
        } else {
            let files = record.reused_from.iter();
            files
                .flat_map(|r| [&r.evidence, &r.clauses].map(|f| (&r.run_id, f)))
                .filter_map(|(run, f)| Some((run, f.as_ref()?)))
                .all(|(run, f)| unchanged(ctx, run, f))
        };
        if !whole
            || record
                .clauses
                .as_ref()
                .is_some_and(|f| !unchanged(ctx, run_id, f))
        {
            let text = "its report is gone or was changed";
            add("evidence_gone", none, text.into());
        }
    }
    out
}

/// Holds results of any run against the checkout as it is now.
pub struct Judge {
    root: PathBuf,
    state: PathBuf,
    checks: BTreeMap<String, CheckBinding>,
    machine: Option<String>,
    /// A record does not name its product; its fingerprint fits one of these.
    products: Vec<String>,
    head: Head,
    environments: Environments,
}

impl Judge {
    pub fn open(root: &Path, state: &Path) -> Self {
        let config = crate::project_config::load_project_config(root).unwrap_or_default();
        let (commit, dirty) = crate::gate::head_commit(root);
        let mut products = crate::workspace_readers::list_products(root).unwrap_or_default();
        products.push(String::new());
        Self {
            root: root.to_path_buf(),
            state: state.to_path_buf(),
            checks: config.checks,
            machine: crate::global_config::global_home()
                .and_then(|home| storage::machines::check_origin(&home))
                .ok(),
            products,
            head: Head { commit, dirty },
            environments: Environments::default(),
        }
    }

    /// The check as `record` was asked for, of this product.
    fn context<'a>(
        &'a self,
        run_id: &'a str,
        record: &'a CheckRecord,
        product: &'a str,
    ) -> GateContext<'a> {
        GateContext {
            root: &self.root,
            state_dir: &self.state,
            product,
            run_id,
            stage: &record.stage,
            base_sha: record.base_sha.as_deref().unwrap_or_default(),
            checks: &self.checks,
            machine: self.machine.clone(),
            finished: Vec::new(),
            no_reuse: false,
        }
    }

    /// Why `record` says nothing about what is there now; empty: it does.
    pub fn misfits(&self, run_id: &str, record: &CheckRecord) -> Vec<Reason> {
        let binding = self.checks.get(&record.check);
        let product = self.products.iter().find(|p| {
            let ctx = self.context(run_id, record, p);
            let print = binding.map(|b| fingerprint(&ctx, &record.check, b));
            print.is_some() && record.fingerprint == print
        });
        let product = product.or(self.products.first()).map_or("", String::as_str);
        let ctx = self.context(run_id, record, product);
        misfits(&ctx, run_id, record, &self.head, &self.environments)
    }
}

fn unchanged(ctx: &GateContext, run_id: &str, file: &EvidenceFile) -> bool {
    let path = evidence_path(ctx.root, ctx.state_dir, run_id, &file.path);
    sha256_file(&path).as_deref() == Some(&*file.sha256)
}

/// Executed results that together cover `current` (the record of the check
/// about to run), or `None` when it has to run.
pub(crate) fn find_sources(
    ctx: &GateContext,
    binding: &CheckBinding,
    current: &CheckRecord,
) -> Option<Vec<ReusedResult>> {
    if current.dirty {
        return None;
    }
    let commit = current.commit.as_deref()?;
    // What a failure leaves unsaid counts against reuse: it may well have
    // happened here, or to the unit in question.
    let failed = |c: &CheckRecord| c.status != "passed";
    let candidates: Vec<_> = executed_results(ctx, commit, current.fingerprint.as_deref()?)
        .into_iter()
        .filter(|(_, c)| {
            let (environment, machine) = (current.environment.as_ref(), current.machine.as_ref());
            same_environment(binding, c, environment, machine).unwrap_or(failed(c))
        })
        .collect();
    let units: Vec<Option<&String>> = match binding.scope {
        Some(_) => current.scope.iter().map(Some).collect(),
        None => vec![None],
    };
    let mut sources: Vec<ReusedResult> = Vec::new();
    for unit in units {
        // Newest first: a failure after the last pass means the check runs.
        let source = candidates
            .iter()
            .filter(|(_, c)| {
                unit.is_none_or(|u| c.scope.contains(u) || (failed(c) && c.scope.is_empty()))
            })
            .take_while(|(_, c)| !failed(c))
            .find_map(|(run_id, c)| intact(ctx, binding, run_id, c))?;
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    (!sources.is_empty()).then_some(sources)
}

/// Clean, executed results of this check on `commit`, newest first, from every
/// run of the workspace (team mode syncs the other machines' runs here).
fn executed_results(
    ctx: &GateContext,
    commit: &str,
    fingerprint: &str,
) -> Vec<(String, CheckRecord)> {
    let mut found: Vec<(String, CheckRecord)> = std::fs::read_dir(ctx.state_dir.join(RUNS_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".evidence.json"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .filter(|text| text.contains(fingerprint))
        .filter_map(|text| serde_json::from_str::<RunEvidence>(&text).ok())
        .flat_map(|run| {
            let run_id = run.run_id;
            run.checks.into_iter().map(move |c| (run_id.clone(), c))
        })
        .chain(ctx.finished.iter().cloned())
        .filter(|(_, c)| {
            c.fingerprint.as_deref() == Some(fingerprint)
                && c.commit.as_deref() == Some(commit)
                && !c.dirty
                && c.reused_from.is_empty()
                && c.command.is_some()
        })
        .collect();
    // Times are in seconds; on a tie the failure counts as the later one.
    found.sort_by_key(|(_, c)| (std::cmp::Reverse(c.finished_at), c.status == "passed"));
    found
}

/// `record` as a source, when the evidence it promised is still what it was.
fn intact(
    ctx: &GateContext,
    binding: &CheckBinding,
    run_id: &str,
    record: &CheckRecord,
) -> Option<ReusedResult> {
    let evidence = match &record.evidence {
        Some(e) => {
            let path = evidence_path(ctx.root, ctx.state_dir, run_id, &e.path);
            if sha256_file(&path)? != e.sha256 {
                return None;
            }
            Some(EvidenceFile {
                path: path.display().to_string(),
                sha256: e.sha256.clone(),
            })
        }
        None if binding.evidence.is_some() => return None,
        None => None,
    };
    Some(ReusedResult {
        run_id: run_id.to_string(),
        stage: record.stage.clone(),
        started_at: record.started_at,
        finished_at: record.finished_at,
        evidence,
        acceptance: record.acceptance.clone(),
        clauses: record.clauses.clone(),
    })
}

/// Records hold absolute paths of the machine that ran the check; evidence
/// under the run's artifacts is looked up in this machine's state directory.
pub(crate) fn evidence_path(
    root: &Path,
    state_dir: &Path,
    run_id: &str,
    recorded: &str,
) -> PathBuf {
    let artifacts = artifacts_rel(run_id);
    match recorded.split_once(&format!("/{artifacts}")) {
        Some((_, rest)) => state_dir.join(artifacts).join(rest),
        None => root.join(recorded),
    }
}

/// `cli-ux/acceptance#ReuseCheckResultOnSameCommit`, one or more tests per clause.
#[cfg(test)]
mod tests {
    use skill_runtime::GateSpec;

    use super::*;
    use crate::gate::evaluate_stage_gates;
    use crate::project_config::ReusePolicy;

    /// A git repository and a state directory; each executed check adds a line
    /// to `executions` in the state directory.
    struct Ws {
        base: PathBuf,
        root: PathBuf,
        state: PathBuf,
    }

    impl Drop for Ws {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// One evaluation of a check; the defaults describe the same situation.
    #[derive(Clone, Copy)]
    struct Attempt<'a> {
        run_id: &'a str,
        check: &'a str,
        product: &'a str,
        stage: &'a str,
        base_sha: &'a str,
        machine: Option<&'a str>,
        no_reuse: bool,
    }

    const FIRST: Attempt = Attempt {
        run_id: "run1",
        check: "accept",
        product: "store",
        stage: "verify",
        base_sha: "aaa",
        machine: Some("here"),
        no_reuse: false,
    };
    const SECOND: Attempt = Attempt {
        run_id: "run2",
        ..FIRST
    };

    impl Ws {
        fn new() -> Self {
            let base = crate::test_support::unique_temp_path("check-reuse");
            let ws = Self {
                root: base.join("repo"),
                state: base.join("state"),
                base,
            };
            std::fs::create_dir_all(&ws.root).unwrap();
            std::fs::create_dir_all(ws.state.join(RUNS_DIR)).unwrap();
            ws.git(&["init", "-q"]);
            ws.commit("init");
            ws
        }

        fn git(&self, args: &[&str]) {
            let ok = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(&self.root)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        }

        fn commit(&self, message: &str) {
            self.git(&["commit", "-q", "--allow-empty", "-m", message]);
        }

        /// `command`, counted as an execution.
        fn counted(&self, command: &str) -> Option<String> {
            Some(format!(
                "echo x >> {}/executions; {command}",
                self.state.display()
            ))
        }

        fn reusable(&self, command: &str) -> CheckBinding {
            CheckBinding {
                run: self.counted(command),
                reuse: Some(ReusePolicy::SameCommit),
                ..Default::default()
            }
        }

        fn with_evidence(&self) -> CheckBinding {
            CheckBinding {
                evidence: Some("{evidence_dir}/report.json".into()),
                ..self.reusable("echo {run_id} > {evidence_dir}/report.json")
            }
        }

        fn executions(&self) -> usize {
            std::fs::read_to_string(self.state.join("executions"))
                .map(|s| s.lines().count())
                .unwrap_or(0)
        }

        fn run_file(&self, run_id: &str) -> PathBuf {
            self.state
                .join(RUNS_DIR)
                .join(format!("{run_id}.evidence.json"))
        }

        fn load(&self, run_id: &str) -> RunEvidence {
            std::fs::read_to_string(self.run_file(run_id))
                .map(|s| serde_json::from_str(&s).unwrap())
                .unwrap_or_else(|_| RunEvidence {
                    run_id: run_id.into(),
                    checks: Vec::new(),
                })
        }

        fn save(&self, evidence: &RunEvidence) {
            std::fs::write(
                self.run_file(&evidence.run_id),
                serde_json::to_string(evidence).unwrap(),
            )
            .unwrap();
        }

        /// Change the last record of `run_id`.
        fn amend(&self, run_id: &str, change: impl FnOnce(&mut CheckRecord)) {
            let mut evidence = self.load(run_id);
            change(evidence.checks.last_mut().unwrap());
            self.save(&evidence);
        }

        fn eval(&self, attempt: Attempt, binding: &CheckBinding) -> CheckRecord {
            let checks = BTreeMap::from([(attempt.check.to_string(), binding.clone())]);
            let ctx = GateContext {
                root: &self.root,
                state_dir: &self.state,
                product: attempt.product,
                run_id: attempt.run_id,
                stage: attempt.stage,
                base_sha: attempt.base_sha,
                checks: &checks,
                machine: attempt.machine.map(str::to_string),
                finished: Vec::new(),
                no_reuse: attempt.no_reuse,
            };
            let record = evaluate_stage_gates(&ctx, &[GateSpec::Check(attempt.check.into())])
                .remove(0)
                .record
                .unwrap();
            let mut evidence = self.load(attempt.run_id);
            evidence.checks.push(record.clone());
            self.save(&evidence);
            record
        }

        /// Whether SECOND, varied by `attempt`, reuses what FIRST executed.
        fn reuses(&self, attempt: Attempt, binding: &CheckBinding) -> bool {
            let before = self.executions();
            let record = self.eval(attempt, binding);
            let reused = !record.reused_from.is_empty();
            assert_eq!(self.executions() == before, reused, "{record:?}");
            reused
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_second_run_on_the_same_commit_takes_over_the_result() {
        let ws = Ws::new();
        let binding = ws.with_evidence();
        let first = ws.eval(FIRST, &binding);
        assert_eq!(first.status, "passed", "{}", first.detail);
        assert!(first.reused_from.is_empty());

        let second = ws.eval(SECOND, &binding);
        assert_eq!(ws.executions(), 1);
        assert_eq!(second.status, "passed");
        assert_eq!((&second.command, second.exit_code), (&None, None));
        assert_eq!(second.reused_from.len(), 1);
        assert_eq!(second.reused_from[0].run_id, "run1");
        assert_eq!(second.evidence, first.evidence);
        assert!(second.detail.contains("run1"), "{}", second.detail);
        assert!(second.detail.contains(first.commit.as_deref().unwrap()));
    }

    #[test]
    fn a_check_without_reuse_always_runs() {
        let ws = Ws::new();
        let binding = CheckBinding {
            reuse: None,
            ..ws.reusable("true")
        };
        ws.eval(FIRST, &binding);
        assert!(!ws.reuses(SECOND, &binding));
    }

    #[test]
    fn the_red_check_and_a_forced_rerun_always_run() {
        let ws = Ws::new();
        let binding = ws.reusable("true");
        let red = Attempt {
            check: "accept-red",
            ..FIRST
        };
        ws.eval(red, &binding);
        assert!(!ws.reuses(
            Attempt {
                run_id: "run2",
                ..red
            },
            &binding
        ));

        ws.eval(FIRST, &binding);
        let forced = Attempt {
            no_reuse: true,
            ..SECOND
        };
        assert!(!ws.reuses(forced, &binding));
        assert!(ws.reuses(SECOND, &binding));
    }

    #[test]
    fn uncommitted_and_untracked_files_prevent_reuse_on_either_side() {
        let ws = Ws::new();
        let binding = ws.reusable("true");
        let untracked = ws.root.join("new.txt");
        write(&untracked, "x");
        assert!(ws.eval(FIRST, &binding).dirty);
        std::fs::remove_file(&untracked).unwrap();
        assert!(!ws.reuses(SECOND, &binding), "the source was dirty");

        write(&untracked, "x");
        assert!(!ws.reuses(SECOND, &binding), "the worktree is dirty");
        std::fs::remove_file(&untracked).unwrap();
        assert!(ws.reuses(SECOND, &binding));
    }

    #[test]
    fn a_worktree_that_changed_during_the_check_is_no_source() {
        for change in [
            "echo x > late.txt",
            "git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -m late",
        ] {
            let ws = Ws::new();
            let binding = ws.reusable(&format!("[ -e {}/once ] || {{ touch {0}/once; {change}; }}", ws.state.display()));
            let first = ws.eval(FIRST, &binding);
            assert_eq!(first.status, "passed", "{}", first.detail);
            assert!(first.dirty);
            assert!(first.detail.contains("cannot reuse"), "{}", first.detail);
            let _ = std::fs::remove_file(ws.root.join("late.txt"));
            ws.git(&["reset", "-q", "--hard", first.commit.as_deref().unwrap()]);
            assert!(!ws.reuses(SECOND, &binding), "{change}");
        }
    }

    #[test]
    fn another_commit_with_the_same_content_is_not_the_same_commit() {
        let ws = Ws::new();
        let binding = ws.reusable("true");
        ws.eval(FIRST, &binding);
        ws.commit("no content change");
        assert!(!ws.reuses(SECOND, &binding));
    }

    #[test]
    fn a_changed_configuration_or_product_is_another_check() {
        let ws = Ws::new();
        let binding = ws.with_evidence();
        ws.eval(FIRST, &binding);
        let variants = [
            CheckBinding {
                run: ws.counted("echo other > {evidence_dir}/report.json"),
                ..binding.clone()
            },
            CheckBinding {
                assert: Some(crate::project_config::CheckAssert {
                    field: "a".into(),
                    op: "==".into(),
                    value: "b".into(),
                }),
                ..binding.clone()
            },
            CheckBinding {
                scope: Some("echo store".into()),
                ..binding.clone()
            },
        ];
        for variant in &variants {
            assert!(!ws.reuses(SECOND, variant), "{variant:?}");
        }
        let other_product = Attempt {
            product: "vera",
            ..SECOND
        };
        assert!(!ws.reuses(other_product, &binding));
        assert!(ws.reuses(SECOND, &binding));
    }

    #[test]
    fn stage_and_base_count_only_when_the_command_uses_them() {
        let ws = Ws::new();
        let elsewhere = Attempt {
            stage: "implement",
            base_sha: "bbb",
            ..SECOND
        };
        let plain = ws.reusable("true");
        ws.eval(FIRST, &plain);
        assert!(ws.reuses(elsewhere, &plain));

        let staged = ws.reusable("echo {stage}");
        ws.eval(FIRST, &staged);
        assert!(!ws.reuses(elsewhere, &staged));

        let based = ws.reusable("echo {base_sha}");
        ws.eval(FIRST, &based);
        assert!(!ws.reuses(elsewhere, &based));

        // A declared scope says what is verified, so the base no longer matters.
        let scoped = CheckBinding {
            scope: Some("echo store".into()),
            ..based
        };
        ws.eval(FIRST, &scoped);
        assert!(ws.reuses(elsewhere, &scoped));
    }

    #[test]
    fn only_executed_passes_are_sources() {
        let ws = Ws::new();
        let failing = ws.reusable("exit 1");
        assert_eq!(ws.eval(FIRST, &failing).status, "failed");
        assert!(!ws.reuses(SECOND, &failing));

        let ws = Ws::new();
        let binding = ws.reusable("true");
        ws.eval(FIRST, &binding);
        for status in ["skipped", "unbound"] {
            ws.amend("run1", |r| {
                r.status = status.into();
                r.command = None;
            });
            assert!(!ws.reuses(SECOND, &binding), "{status}");
            std::fs::remove_file(ws.run_file("run2")).unwrap();
        }

        // A reused result cannot stand in for the executed one it points to.
        let ws = Ws::new();
        ws.eval(FIRST, &ws.reusable("true"));
        let binding = ws.reusable("true");
        assert!(ws.reuses(SECOND, &binding));
        std::fs::remove_file(ws.run_file("run1")).unwrap();
        let third = Attempt {
            run_id: "run3",
            ..FIRST
        };
        assert!(!ws.reuses(third, &binding));
    }

    #[test]
    fn a_failure_after_the_last_pass_makes_the_check_run() {
        let ws = Ws::new();
        let binding = ws.reusable("[ ! -e {evidence_dir}/../../../../broken ]");
        ws.eval(FIRST, &binding);
        write(&ws.state.join("broken"), "");
        let forced = Attempt {
            no_reuse: true,
            ..SECOND
        };
        assert_eq!(ws.eval(forced, &binding).status, "failed");
        std::fs::remove_file(ws.state.join("broken")).unwrap();
        let third = Attempt {
            run_id: "run3",
            ..FIRST
        };
        assert!(!ws.reuses(third, &binding));
        // The failure is older than the pass run3 just recorded.
        ws.amend("run2", |r| r.finished_at -= 60);
        assert!(ws.reuses(SECOND, &binding));
    }

    #[test]
    fn missing_or_altered_evidence_makes_the_check_run() {
        for damage in [None, Some("tampered")] {
            let ws = Ws::new();
            let binding = ws.with_evidence();
            let evidence = ws.eval(FIRST, &binding).evidence.unwrap();
            match damage {
                Some(text) => write(Path::new(&evidence.path), text),
                None => std::fs::remove_file(&evidence.path).unwrap(),
            }
            assert!(!ws.reuses(SECOND, &binding), "{damage:?}");
        }
    }

    #[test]
    fn evidence_synced_from_another_machine_is_found_in_this_state_directory() {
        let ws = Ws::new();
        let binding = CheckBinding {
            environment: Some("echo toolchain 1".into()),
            ..ws.with_evidence()
        };
        let there = Attempt {
            machine: Some("there"),
            ..FIRST
        };
        let here = ws.eval(there, &binding).evidence.unwrap();
        ws.amend("run1", |r| {
            r.evidence.as_mut().unwrap().path =
                "/home/dev/.popsicle/workspaces/W/artifacts/run1/evidence/verify/report.json"
                    .into();
        });
        let second = ws.eval(SECOND, &binding);
        assert_eq!(ws.executions(), 1);
        assert_eq!(second.evidence.unwrap(), here);
    }

    #[test]
    fn every_unit_of_the_scope_needs_a_result() {
        let ws = Ws::new();
        let units = ws.state.join("units");
        let binding = CheckBinding {
            scope: Some(format!("cat {}", units.display())),
            ..ws.with_evidence()
        };
        write(&units, "store\n");
        assert_eq!(ws.eval(FIRST, &binding).scope, ["store"]);
        write(&units, "vera\n\nvera\n");
        assert!(!ws.reuses(SECOND, &binding));

        // Covered together by run1 and run2.
        write(&units, "vera\nstore\n");
        let third = Attempt {
            run_id: "run3",
            ..FIRST
        };
        let record = ws.eval(third, &binding);
        assert_eq!(ws.executions(), 2);
        let mut runs: Vec<_> = record.reused_from.iter().map(|r| &r.run_id).collect();
        runs.sort();
        assert_eq!(runs, ["run1", "run2"]);
        assert!(record.reused_from.iter().all(|r| r.evidence.is_some()));
        assert_eq!(record.evidence, None, "each source names its own evidence");

        write(&units, "store\nvera\narca\n");
        assert!(!ws.reuses(third, &binding), "arca has no result");
    }

    #[test]
    fn a_failure_with_an_unknown_scope_counts_for_every_unit() {
        let ws = Ws::new();
        let (units, broken) = (ws.state.join("units"), ws.state.join("broken"));
        let binding = CheckBinding {
            scope: Some(format!("cat {}", units.display())),
            ..ws.reusable(&format!("[ ! -e {} ]", broken.display()))
        };
        write(&units, "store\n");
        ws.eval(FIRST, &binding);
        std::fs::remove_file(&units).unwrap();
        write(&broken, "");
        assert_eq!(ws.eval(SECOND, &binding).status, "failed");
        write(&units, "store\n");
        std::fs::remove_file(&broken).unwrap();
        let third = Attempt {
            run_id: "run3",
            ..FIRST
        };
        assert!(!ws.reuses(third, &binding));
        ws.amend("run2", |r| r.finished_at -= 60);
        assert!(ws.reuses(third, &binding), "run3 has passed since");
    }

    #[test]
    fn without_an_environment_only_this_machines_results_count() {
        let ws = Ws::new();
        let binding = ws.reusable("true");
        let there = Attempt {
            machine: Some("there"),
            ..FIRST
        };
        ws.eval(there, &binding);
        assert!(!ws.reuses(SECOND, &binding));
        assert!(ws.reuses(SECOND, &binding), "executed here since");

        // An unidentified machine neither reuses nor is reused.
        let unknown = Attempt {
            run_id: "run3",
            machine: None,
            ..FIRST
        };
        let ws = Ws::new();
        assert!(!ws.reuses(unknown, &ws.reusable("true")));
        let detail = ws.load("run3").checks[0].detail.clone();
        assert!(detail.contains("cannot be identified"), "{detail}");
        assert!(!ws.reuses(unknown, &ws.reusable("true")));
        assert!(!ws.reuses(SECOND, &ws.reusable("true")));
    }

    #[test]
    fn a_result_is_reused_only_where_the_environment_prints_the_same() {
        let ws = Ws::new();
        let version = ws.state.join("version");
        let binding = CheckBinding {
            environment: Some(format!("cat {}", version.display())),
            ..ws.reusable("true")
        };
        write(&version, "rustc 1\nlinux\n");
        let first = ws.eval(FIRST, &binding);
        assert_eq!(first.environment.as_deref(), Some("rustc 1\nlinux"));
        let elsewhere = Attempt {
            machine: Some("there"),
            ..SECOND
        };
        assert!(ws.reuses(elsewhere, &binding), "equal on another machine");
        write(&version, "rustc 2\nlinux\n");
        assert!(!ws.reuses(SECOND, &binding), "new toolchain, same machine");
        assert!(ws.reuses(SECOND, &binding));
    }

    #[test]
    fn a_failure_in_another_environment_does_not_block_reuse() {
        let ws = Ws::new();
        let version = ws.state.join("version");
        let binding = CheckBinding {
            environment: Some(format!("cat {}", version.display())),
            ..ws.reusable(&format!("grep -q good {}", version.display()))
        };
        write(&version, "good 1");
        ws.eval(FIRST, &binding);
        write(&version, "bad 2");
        assert_eq!(ws.eval(SECOND, &binding).status, "failed");
        write(&version, "good 1");
        assert!(ws.reuses(SECOND, &binding));
        // A failure that does not say where it happened does block.
        write(&version, "bad 2");
        ws.eval(SECOND, &binding);
        ws.amend("run2", |r| r.environment = None);
        write(&version, "good 1");
        assert!(!ws.reuses(SECOND, &binding));
    }

    #[test]
    fn an_environment_that_fails_or_prints_nothing_makes_the_check_run() {
        for environment in ["exit 2", "true"] {
            let ws = Ws::new();
            let binding = CheckBinding {
                environment: Some(environment.into()),
                ..ws.reusable("true")
            };
            let first = ws.eval(FIRST, &binding);
            assert_eq!(first.status, "passed");
            assert!(first.detail.contains("environment"), "{}", first.detail);
            assert!(!ws.reuses(SECOND, &binding), "{environment}");
        }
    }

    #[test]
    fn a_scope_that_fails_or_prints_nothing_makes_the_check_run() {
        for scope in ["exit 2", "true"] {
            let ws = Ws::new();
            let binding = CheckBinding {
                scope: Some(scope.into()),
                ..ws.reusable("true")
            };
            let first = ws.eval(FIRST, &binding);
            assert_eq!(first.status, "passed");
            assert!(first.detail.contains("scope"), "{}", first.detail);
            assert!(!ws.reuses(SECOND, &binding), "{scope}");
        }
    }

    #[test]
    fn records_written_before_reuse_existed_still_load_and_are_no_source() {
        let ws = Ws::new();
        let binding = ws.reusable("true");
        ws.eval(FIRST, &binding);
        let text = std::fs::read_to_string(ws.run_file("run1")).unwrap();
        let mut old: serde_json::Value = serde_json::from_str(&text).unwrap();
        old["checks"][0]
            .as_object_mut()
            .unwrap()
            .remove("fingerprint");
        write(&ws.run_file("run1"), &old.to_string());
        assert_eq!(ws.load("run1").checks.len(), 1);
        assert!(!ws.reuses(SECOND, &binding));
    }
}
