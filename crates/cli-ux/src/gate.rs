//! Machine-enforced pipeline stage gates.
//!
//! Gates are the "machine" verification axis, evaluated at `stage complete`
//! *before* the human approval axis. They are **fail-closed** and
//! `approval_mode: auto` cannot bypass them.
//!
//! A `check:` gate names a check; the project binds the name to a command in
//! `.popsicle/project.yaml` (`checks:`). The engine runs the command itself and
//! writes a [`CheckRecord`] — command, exit code, times, commit, evidence
//! digest — into the run's evidence file. Results never pass through an agent.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use skill_runtime::{AssertGate, GateSpec, ManifestRecomputesGate};

use crate::check_reuse::{self, ReusedResult};
use crate::intent_artifacts::{acceptance_in, Acceptance, Snapshot};
use crate::project_config::CheckBinding;

/// One gate's verdict. `detail` carries recomputed evidence for the failure.
#[derive(Debug, Clone)]
pub struct GateReport {
    pub name: String,
    pub passed: bool,
    pub detail: String,
    /// Set for `check:` gates.
    pub record: Option<CheckRecord>,
}

/// What the engine observed when it ran a named check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckRecord {
    pub stage: String,
    pub check: String,
    /// `passed` | `failed` | `skipped` | `unbound`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    pub started_at: u64,
    pub finished_at: u64,
    /// `HEAD` when the check started; `dirty` when the worktree had changes,
    /// or it or `HEAD` changed while the check ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(default)]
    pub dirty: bool,
    /// Combined stdout/stderr, workspace-relative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenceFile>,
    /// What the acceptance reports the check wrote say (PDR-018). `status` is
    /// the check's verdict; this is how much was proven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance: Option<Acceptance>,
    /// The same clause by clause (PDR-022).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clauses: Option<EvidenceFile>,
    /// A red step: what it showed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub red: Option<crate::quality::RedProof>,
    /// Compared with what earlier runs verified.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coverage: Option<crate::quality::CoverageChange>,
    /// Bounded searches and replays, apart from the clauses (PDR-026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traces: Option<crate::traces::Traces>,
    /// The workflow run that executed the check, when it was not run here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external: Option<crate::external::Origin>,
    /// Configuration and product the result holds for (PDR-015).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    /// The run's base commit, when the configuration uses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_sha: Option<String>,
    /// Units the check's `scope` command printed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scope: Vec<String>,
    /// What the check's `environment` command printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// The machine that ran the check ([`storage::machines::check_origin`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// The background job that produced it (PDR-020).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<JobRef>,
    /// Executed results taken over instead of running the command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reused_from: Vec<ReusedResult>,
    pub detail: String,
}

/// Where a background check ran and how long it waited.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRef {
    pub id: String,
    pub attempt: u32,
    pub machine_id: String,
    pub queued_secs: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceFile {
    pub path: String,
    pub sha256: String,
}

/// Everything a gate may refer to.
pub struct GateContext<'a> {
    pub root: &'a Path,
    /// Workspace state directory; evidence and logs go under it (ADR-034).
    pub state_dir: &'a Path,
    pub product: &'a str,
    pub run_id: &'a str,
    pub stage: &'a str,
    /// Commit recorded at `issue start`; empty when unknown.
    pub base_sha: &'a str,
    pub checks: &'a BTreeMap<String, CheckBinding>,
    /// This machine, `None` when it cannot be identified.
    pub machine: Option<String>,
    /// Results of finished background checks, with their run: they are in no
    /// run's evidence until its stage completes.
    pub finished: Vec<(String, CheckRecord)>,
    /// Run every check even when an earlier result could be reused.
    pub no_reuse: bool,
}

impl GateContext<'_> {
    /// Absolute: `<state dir>/artifacts/<run>/evidence/<stage>`.
    fn evidence_dir(&self) -> String {
        self.state_dir
            .join(crate::workspace::artifacts_rel(self.run_id))
            .join("evidence")
            .join(self.stage)
            .display()
            .to_string()
    }

    pub(crate) fn interpolate(&self, s: &str) -> String {
        s.replace("{run_id}", self.run_id)
            .replace("{product}", self.product)
            .replace("{stage}", self.stage)
            .replace("{base_sha}", self.base_sha)
            .replace("{evidence_dir}", &self.evidence_dir())
    }

    pub(crate) fn command_env(&self) -> [(&'static str, String); 4] {
        [
            ("POPSICLE_RUN_ID", self.run_id.to_string()),
            ("POPSICLE_STAGE", self.stage.to_string()),
            ("POPSICLE_PRODUCT", self.product.to_string()),
            ("POPSICLE_EVIDENCE_DIR", self.evidence_dir()),
        ]
    }
}

/// Evaluate every gate on a stage. Returns all verdicts so callers can log
/// the full picture; the caller fails on the first `!passed`.
pub fn evaluate_stage_gates(ctx: &GateContext, gates: &[GateSpec]) -> Vec<GateReport> {
    gates.iter().map(|g| evaluate_one(ctx, g)).collect()
}

pub(crate) fn evaluate_one(ctx: &GateContext, gate: &GateSpec) -> GateReport {
    match gate {
        GateSpec::Check(name) => eval_check(ctx, name),
        GateSpec::Assert(a) => eval_assert(ctx.root, ctx.product, ctx.run_id, a),
        GateSpec::ManifestRecomputes(m) => {
            eval_manifest_recomputes(ctx.root, ctx.product, ctx.run_id, m)
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn git(root: &Path, args: &[&str]) -> Option<String> {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// `HEAD` of the workspace and whether the worktree has changes.
pub fn head_commit(root: &Path) -> (Option<String>, bool) {
    let commit = git(root, &["rev-parse", "HEAD"]);
    let dirty = commit.is_some()
        && git(root, &["status", "--porcelain", "--untracked-files=normal"])
            .is_none_or(|s| !s.is_empty());
    (commit, dirty)
}

pub(crate) fn sha256_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let digest = Sha256::digest(&bytes);
    Some(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub(crate) fn tail(s: &str, lines: usize) -> String {
    let all: Vec<&str> = s.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// Paths a delivery run may never change: the requirements.
pub const DELIVERY_FORBID: &[&str] = &["products/**/*.intent"];
/// Paths a spec run may never change: the acceptance bindings.
pub const SPEC_FORBID: &[&str] = &["**/*.intent.bind.toml"];

/// Minimal glob: `**` spans directories, `*` stays within one segment.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    fn seg(p: &str, s: &str) -> bool {
        match p.split_once('*') {
            None => p == s,
            Some((head, tail)) => {
                s.starts_with(head) && (head.len()..=s.len()).any(|i| seg(tail, &s[i..]))
            }
        }
    }
    fn go(p: &[&str], s: &[&str]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(&"**"), _) => go(&p[1..], s) || (!s.is_empty() && go(p, &s[1..])),
            (Some(pp), Some(ss)) => seg(pp, ss) && go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    let p: Vec<&str> = pattern.split('/').collect();
    let s: Vec<&str> = path.split('/').collect();
    go(&p, &s)
}

/// Whether a file under `root` matches `pattern` (see [`glob_match`]).
/// Only the directory named by the pattern's leading literal segments is
/// walked; a missing or unreadable directory holds no match.
pub fn any_file_matches(root: &Path, pattern: &str) -> bool {
    fn walk(root: &Path, dir: &Path, pattern: &str) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        entries.flatten().any(|entry| {
            let path = entry.path();
            if path.is_dir() {
                return walk(root, &path, pattern);
            }
            path.strip_prefix(root)
                .ok()
                .and_then(|rel| rel.to_str())
                .is_some_and(|rel| glob_match(pattern, &rel.replace('\\', "/")))
        })
    }
    let literal: Vec<&str> = pattern
        .split('/')
        .take_while(|segment| !segment.contains('*'))
        .collect();
    let start = root.join(literal.join("/"));
    if start.is_file() {
        return glob_match(pattern, &literal.join("/"));
    }
    walk(root, &start, pattern)
}

/// Whether a commit message names a run other than `run_id`: a `run: <id>`
/// line, matched like a git trailer (key case-insensitive, `Run:` included).
pub fn names_another_run(message: &str, run_id: &str) -> bool {
    message.lines().any(|l| {
        l.trim()
            .split_once(':')
            .filter(|(key, _)| key.trim().eq_ignore_ascii_case("run"))
            .is_some_and(|(_, id)| !id.trim().is_empty() && !id.contains(run_id))
    })
}

/// The remote default branch (`refs/remotes/origin/HEAD`) when it resolves.
fn remote_default_branch(root: &Path) -> Option<String> {
    git(
        root,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "refs/remotes/origin/HEAD",
        ],
    )
    .map(|_| "refs/remotes/origin/HEAD".to_string())
}

/// Files this run changed since `base`: uncommitted (staged, unstaged,
/// untracked) plus commits since `base`, except commits that are not this
/// run's doing:
/// - commits that name another run (`run: <id>`, the commit convention for
///   pipeline work, matched case-insensitively);
/// - commits already integrated elsewhere — reachable from `integrated`
///   (other runs' product pins) or from the remote default branch. Merging
///   the main line into a run's branch after the run started brings in other
///   runs' reviewed commits; they must not count as this run's changes.
///
/// Counting another run's changes would make two interleaved runs (a spec fix
/// found by a delivery run's acceptance, say) block each other.
pub fn changed_by_run(
    root: &Path,
    base: &str,
    run_id: &str,
    integrated: &[String],
) -> Option<Vec<String>> {
    let lines = |s: String| s.lines().map(str::to_string).collect::<Vec<_>>();
    let mut out = lines(git(root, &["diff", "--name-only", "HEAD"])?);
    if let Some(untracked) = git(root, &["ls-files", "--others", "--exclude-standard"]) {
        out.extend(lines(untracked));
    }
    let range = format!("{base}..HEAD");
    let excluded: Vec<String> = integrated
        .iter()
        .cloned()
        .chain(remote_default_branch(root))
        .filter(|r| {
            git(
                root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{r}^{{commit}}"),
                ],
            )
            .is_some()
        })
        .collect();
    let mut rev_list = vec!["rev-list", range.as_str()];
    if !excluded.is_empty() {
        rev_list.push("--not");
        rev_list.extend(excluded.iter().map(String::as_str));
    }
    for sha in lines(git(root, &rev_list)?) {
        let message = git(root, &["log", "-1", "--format=%B", &sha]).unwrap_or_default();
        if names_another_run(&message, run_id) {
            continue;
        }
        if let Some(files) = git(
            root,
            &["diff-tree", "--no-commit-id", "--name-only", "-r", &sha],
        ) {
            out.extend(lines(files));
        }
    }
    out.sort();
    out.dedup();
    Some(out)
}

/// Changed files a boundary forbids.
pub fn boundary_violations(changed: &[String], forbid: &[String]) -> Vec<String> {
    changed
        .iter()
        .filter(|f| forbid.iter().any(|g| glob_match(g, f)))
        .cloned()
        .collect()
}

/// A record for `name` starting now, not yet decided.
pub(crate) fn new_record(ctx: &GateContext, name: &str) -> CheckRecord {
    let started_at = now();
    let (commit, dirty) = head_commit(ctx.root);
    CheckRecord {
        stage: ctx.stage.to_string(),
        check: name.to_string(),
        status: "failed".into(),
        command: None,
        exit_code: None,
        started_at,
        finished_at: started_at,
        commit,
        dirty,
        log: None,
        evidence: None,
        acceptance: None,
        clauses: None,
        red: None,
        coverage: None,
        traces: None,
        external: None,
        fingerprint: None,
        base_sha: None,
        scope: Vec::new(),
        environment: None,
        machine: ctx.machine.clone(),
        job: None,
        reused_from: Vec::new(),
        detail: String::new(),
    }
}

/// Fill in what decides whether a result can serve elsewhere; the reason when
/// it cannot.
pub(crate) fn identify(
    ctx: &GateContext,
    name: &str,
    binding: &CheckBinding,
    record: &mut CheckRecord,
) -> Option<String> {
    record.fingerprint = Some(check_reuse::fingerprint(ctx, name, binding));
    record.base_sha = check_reuse::uses_base(binding).then(|| ctx.base_sha.to_string());
    if !check_reuse::enabled(name, binding) {
        // Not for reuse, but whoever looks at it later has to know (PDR-032).
        if binding.environment.is_some() {
            record.environment = check_reuse::environment(ctx, binding).ok().flatten();
        }
        return None;
    }
    let mut problem = None;
    if let Some(scope) = &binding.scope {
        match check_reuse::scope_units(ctx, scope) {
            Ok(units) => record.scope = units,
            Err(e) => problem = Some(e),
        }
    }
    match check_reuse::environment(ctx, binding) {
        Ok(environment) => record.environment = environment,
        Err(e) => {
            problem.get_or_insert(e);
        }
    }
    problem
}

/// Take over earlier results for `record`, when there are any that hold.
pub(crate) fn take_over(
    ctx: &GateContext,
    name: &str,
    binding: &CheckBinding,
    record: &CheckRecord,
) -> Option<GateReport> {
    let sources = check_reuse::find_sources(ctx, binding, record)?;
    let runs: Vec<String> = sources
        .iter()
        .map(|s| format!("run {} ({})", s.run_id, s.stage))
        .collect();
    let detail = format!(
        "reused the result of {} on commit {}",
        runs.join(", "),
        record.commit.as_deref().unwrap_or_default()
    );
    let mut record = record.clone();
    if let [only] = sources.as_slice() {
        record.evidence = only.evidence.clone();
        record.acceptance = only.acceptance.clone();
        // `clauses` stays with the run that has the file (`quality`).
    }
    record.reused_from = sources;
    record.status = "passed".into();
    record.detail = detail.clone();
    record.finished_at = now();
    Some(GateReport {
        name: format!("check:{name}"),
        passed: true,
        detail,
        record: Some(record),
    })
}

/// A topic's joint result as the result of a member's stage: nothing ran, and
/// the record names the topic as its source.
pub(crate) fn adopt(result: CheckRecord, stage: &str, topic: &str) -> GateReport {
    let detail = format!(
        "joint acceptance of {topic} on commit {}",
        result.commit.as_deref().unwrap_or_default()
    );
    let source = check_reuse::ReusedResult {
        run_id: topic.into(),
        stage: result.stage.clone(),
        started_at: result.started_at,
        finished_at: result.finished_at,
        evidence: result.evidence.clone(),
        acceptance: result.acceptance.clone(),
        clauses: result.clauses.clone(),
    };
    let at = now();
    GateReport {
        name: format!("check:{}", result.check),
        passed: true,
        detail: detail.clone(),
        record: Some(CheckRecord {
            stage: stage.into(),
            command: None,
            log: None,
            job: None,
            clauses: None,
            coverage: None,
            reused_from: vec![source],
            detail,
            started_at: at,
            finished_at: at,
            ..result
        }),
    }
}

pub(crate) fn eval_check(ctx: &GateContext, name: &str) -> GateReport {
    let mut record = new_record(ctx, name);
    let done = |mut record: CheckRecord, status: &str, detail: String| {
        record.status = status.into();
        record.detail = detail.clone();
        record.finished_at = now();
        GateReport {
            name: format!("check:{name}"),
            passed: status == "passed" || status == "skipped",
            detail,
            record: Some(record),
        }
    };

    let Some(binding) = ctx.checks.get(name) else {
        return done(
            record,
            "unbound",
            format!(
                "check `{name}` is not bound: add `checks.{name}` to .popsicle/project.yaml \
                 (`run: <command>`, or `skip: <reason>` if this project does not run it)"
            ),
        );
    };
    if let Some(reason) = &binding.skip {
        return done(
            record,
            "skipped",
            format!("skipped by project config: {reason}"),
        );
    }
    let Some(run) = &binding.run else {
        return done(
            record,
            "unbound",
            format!("checks.{name} has neither `run` nor `skip`"),
        );
    };

    let reuse = check_reuse::enabled(name, binding);
    let mut not_reusable = identify(ctx, name, binding, &mut record);
    if reuse && !ctx.no_reuse && not_reusable.is_none() {
        if let Some(report) = take_over(ctx, name, binding, &record) {
            return report;
        }
    }

    let command = ctx.interpolate(run);
    record.command = Some(command.clone());
    let evidence_dir = ctx.root.join(ctx.evidence_dir());
    if let Err(e) = std::fs::create_dir_all(&evidence_dir) {
        return done(
            record,
            "failed",
            format!("cannot create {}: {e}", evidence_dir.display()),
        );
    }
    let reports_before = Snapshot::of(&evidence_dir);
    let output = Command::new("sh")
        .arg("-c")
        .arg(&command)
        .current_dir(ctx.root)
        .envs(ctx.command_env())
        .output();
    if !record.dirty && head_commit(ctx.root) != (record.commit.clone(), false) {
        record.dirty = true;
        not_reusable.get_or_insert("the worktree changed while the check ran".into());
    }
    let output = match output {
        Ok(o) => o,
        Err(e) => return done(record, "failed", format!("failed to run `{command}`: {e}")),
    };
    let log_rel = format!("{}/{name}.log", ctx.evidence_dir());
    let mut log = String::from_utf8_lossy(&output.stdout).to_string();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    let _ = std::fs::write(ctx.root.join(&log_rel), &log);
    record.log = Some(log_rel.clone());
    record.exit_code = output.status.code();
    let acceptance = acceptance_in(&evidence_dir, &reports_before);
    if let Ok(Some((summary, clauses))) = &acceptance {
        record.acceptance = Some(summary.clone());
        let rel = format!("{}/{name}.clauses.json", ctx.evidence_dir());
        let path = ctx.root.join(&rel);
        let written = serde_json::to_vec(clauses)
            .map_err(|e| e.to_string())
            .and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()));
        if let Err(e) = written {
            return done(record, "failed", format!("cannot write {rel}: {e}"));
        }
        record.clauses = sha256_file(&path).map(|sha256| EvidenceFile { path: rel, sha256 });
    }
    let traces = crate::traces::traces_in(&evidence_dir, &reports_before);
    if let Ok(traces) = &traces {
        record.traces.clone_from(traces);
    }
    let found = record.traces.as_ref().map(|t| t.problems());
    let found = found.unwrap_or_default().join("; ");

    if !output.status.success() {
        let code = output.status.code().unwrap_or(-1);
        return done(
            record,
            "failed",
            format!(
                "`{command}` exited {code} (log: {log_rel}){}{found}\n{}",
                if found.is_empty() { "" } else { ": " },
                tail(&log, 15)
            ),
        );
    }

    if let Some(spec) = &binding.evidence {
        let rel = ctx.interpolate(spec);
        let path = ctx.root.join(&rel);
        let Some(sha256) = sha256_file(&path) else {
            return done(
                record,
                "failed",
                format!("exit 0 but evidence `{rel}` was not produced"),
            );
        };
        record.evidence = Some(EvidenceFile {
            path: rel.clone(),
            sha256,
        });
        if let Some(a) = &binding.assert {
            let doc = match load_yaml(&path) {
                Ok(v) => v,
                Err(e) => return done(record, "failed", e),
            };
            let Some(field) = lookup_path(&doc, &a.field) else {
                return done(
                    record,
                    "failed",
                    format!("field `{}` not found in {rel}", a.field),
                );
            };
            match compare(field, &a.op, &a.value) {
                Ok(true) => {}
                Ok(false) => {
                    return done(
                        record,
                        "failed",
                        format!(
                            "{rel}: {}={field:?} does not satisfy {} {:?}",
                            a.field, a.op, a.value
                        ),
                    )
                }
                Err(e) => return done(record, "failed", e),
            }
        }
    }
    let acceptance = match acceptance {
        Ok(a) => a.map(|(summary, _)| summary),
        Err(e) => return done(record, "failed", format!("exit 0 but {e}")),
    };
    if let Err(e) = traces {
        return done(record, "failed", format!("exit 0 but {e}"));
    }
    if !found.is_empty() {
        return done(record, "failed", format!("exit 0 but {found}"));
    }
    let mut detail = match not_reusable.filter(|_| reuse) {
        Some(why) => format!("exit 0; later runs cannot reuse this result: {why}"),
        None => "exit 0".to_string(),
    };
    if let Some(a) = acceptance.filter(|a| !a.expects_failure && a.unproven() > 0) {
        detail.push_str(&format!("; {}", a.summary()));
    }
    if let Some(t) = &record.traces {
        detail.push_str(&format!("; {} without a finding", t.summary()));
    }
    done(record, "passed", detail)
}

fn eval_assert(workspace_root: &Path, product: &str, run_id: &str, a: &AssertGate) -> GateReport {
    let name = format!("assert:{}#{} {} {:?}", a.file, a.field, a.op, a.value);
    let file = match resolve_file(workspace_root, product, run_id, &a.file) {
        Ok(p) => p,
        Err(e) => return fail(name, e),
    };
    let doc = match load_yaml(&file) {
        Ok(v) => v,
        Err(e) => return fail(name, e),
    };
    let Some(field) = lookup_path(&doc, &a.field) else {
        return fail(
            name,
            format!("field `{}` not found in {}", a.field, file.display()),
        );
    };
    match compare(field, &a.op, &a.value) {
        Ok(true) => GateReport {
            name,
            passed: true,
            detail: format!("{:?} {} {:?}", field, a.op, a.value),
            record: None,
        },
        Ok(false) => fail(
            name,
            format!(
                "{}={:?} does not satisfy {} {:?}",
                a.field, field, a.op, a.value
            ),
        ),
        Err(e) => fail(name, e),
    }
}

fn eval_manifest_recomputes(
    workspace_root: &Path,
    product: &str,
    run_id: &str,
    m: &ManifestRecomputesGate,
) -> GateReport {
    let name = format!(
        "manifest_recomputes:{}#{}=count({}{})",
        m.file,
        m.field,
        m.equals_count_of,
        m.where_clause
            .as_ref()
            .map(|w| format!(" where {w}"))
            .unwrap_or_default()
    );
    let file = match resolve_file(workspace_root, product, run_id, &m.file) {
        Ok(p) => p,
        Err(e) => return fail(name, e),
    };
    let doc = match load_yaml(&file) {
        Ok(v) => v,
        Err(e) => return fail(name, e),
    };
    let Some(field_val) = lookup_path(&doc, &m.field).and_then(as_i64) else {
        return fail(name, format!("field `{}` missing or non-integer", m.field));
    };
    let Some(list) = lookup_path(&doc, &m.equals_count_of).and_then(|v| v.as_sequence()) else {
        return fail(
            name,
            format!("list `{}` missing or not a sequence", m.equals_count_of),
        );
    };
    let where_pair = m.where_clause.as_ref().and_then(|w| w.split_once('='));
    let count = list
        .iter()
        .filter(|item| match where_pair {
            None => true,
            Some((k, v)) => item
                .get(k)
                .map(|iv| scalar_to_string(iv) == v.trim())
                .unwrap_or(false),
        })
        .count() as i64;
    if field_val == count {
        GateReport {
            name,
            passed: true,
            detail: format!("{}={count} matches recomputed count", m.field),
            record: None,
        }
    } else {
        fail(
            name,
            format!(
                "{}={field_val} but recomputed count={count} — summary number does not match itemized list",
                m.field
            ),
        )
    }
}

fn fail(name: String, detail: impl Into<String>) -> GateReport {
    GateReport {
        name,
        passed: false,
        detail: detail.into(),
        record: None,
    }
}

/// Resolve a gate `file` spec: interpolate `{run_id}`/`{product}`, then treat a
/// `*`/`**` pattern as "newest matching file". Non-glob paths resolve directly.
fn resolve_file(
    workspace_root: &Path,
    product: &str,
    run_id: &str,
    spec: &str,
) -> Result<PathBuf, String> {
    let interpolated = spec
        .replace("{run_id}", run_id)
        .replace("{product}", product);
    if interpolated.contains('*') {
        newest_glob_match(workspace_root, &interpolated).ok_or_else(|| {
            format!(
                "no file matches `{interpolated}` under {}",
                workspace_root.display()
            )
        })
    } else {
        let p = workspace_root.join(&interpolated);
        if p.is_file() {
            Ok(p)
        } else {
            Err(format!("file not found: {interpolated}"))
        }
    }
}

/// Minimal glob: `<fixed>/**/<filename>` or `<fixed>/*/<filename>` — walks the
/// fixed prefix recursively for files named `<filename>` and returns the newest.
fn newest_glob_match(workspace_root: &Path, pattern: &str) -> Option<PathBuf> {
    let (prefix, filename) = match pattern.rsplit_once('/') {
        Some((p, f)) => (p.trim_end_matches("/**").trim_end_matches("/*"), f),
        None => ("", pattern),
    };
    // Strip any remaining glob segments from the prefix, keeping the fixed head.
    let fixed: PathBuf = prefix.split('/').take_while(|seg| !seg.contains('*')).fold(
        workspace_root.to_path_buf(),
        |acc, seg| {
            if seg.is_empty() {
                acc
            } else {
                acc.join(seg)
            }
        },
    );
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    collect_named(&fixed, filename, &mut best);
    best.map(|(_, p)| p)
}

fn collect_named(dir: &Path, filename: &str, best: &mut Option<(std::time::SystemTime, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_named(&path, filename, best);
        } else if path.file_name().and_then(|n| n.to_str()) == Some(filename) {
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
                *best = Some((mtime, path));
            }
        }
    }
}

fn load_yaml(path: &Path) -> Result<serde_yaml::Value, String> {
    let content =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_yaml::from_str(&content).map_err(|e| format!("parse {}: {e}", path.display()))
}

/// Navigate a dotted path (`meta.legacy_pin`) into a YAML mapping.
fn lookup_path<'a>(root: &'a serde_yaml::Value, path: &str) -> Option<&'a serde_yaml::Value> {
    let mut cur = root;
    for key in path.split('.') {
        cur = cur.get(key)?;
    }
    Some(cur)
}

fn as_i64(v: &serde_yaml::Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

fn scalar_to_string(v: &serde_yaml::Value) -> String {
    match v {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Compare a manifest field against `op value`. Numeric ops when `value` is a
/// number; string `==`/`!=` otherwise.
fn compare(field: &serde_yaml::Value, op: &str, value: &serde_yaml::Value) -> Result<bool, String> {
    if let Some(expected) = value.as_f64() {
        let actual = field
            .as_f64()
            .or_else(|| field.as_i64().map(|i| i as f64))
            .ok_or_else(|| format!("field value {field:?} is not numeric for op `{op}`"))?;
        return Ok(match op {
            ">=" => actual >= expected,
            ">" => actual > expected,
            "<=" => actual <= expected,
            "<" => actual < expected,
            "==" => (actual - expected).abs() < f64::EPSILON,
            "!=" => (actual - expected).abs() >= f64::EPSILON,
            _ => return Err(format!("unknown numeric op `{op}`")),
        });
    }
    let expected = scalar_to_string(value);
    let actual = scalar_to_string(field);
    match op {
        "==" => Ok(actual == expected),
        "!=" => Ok(actual != expected),
        _ => Err(format!("op `{op}` needs a numeric value; got {value:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_lines_are_matched_like_git_trailers() {
        let me = "01MA0RJ63W0W9S0HF1J6D17KXJ";
        for (message, other) in [
            ("fix: x\n\nrun: 01OTHER", true),
            ("fix: x\n\nRun: 01OTHER", true),
            ("fix: x\n\n  RUN :  01OTHER", true),
            ("fix: x\n\nrun: 01MA0RJ63W0W9S0HF1J6D17KXJ", false),
            ("fix: x\n\nRun: 01MA0RJ63W0W9S0HF1J6D17KXJ", false),
            ("fix: x\n\nrun:", false),
            ("fix: x\n\nRerun: 01OTHER", false),
            ("run tests: none", false),
            ("fix: x", false),
        ] {
            assert_eq!(names_another_run(message, me), other, "{message:?}");
        }
    }

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "popsicle-gate-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn globs() {
        assert!(glob_match(
            "products/**/*.intent",
            "products/catalog/intents/product.intent"
        ));
        assert!(glob_match(
            "products/**/*.intent",
            "products/catalog/intents/concepts/c.intent"
        ));
        assert!(!glob_match(
            "products/**/*.intent",
            "products/catalog/intents/x.intent.bind.toml"
        ));
        assert!(glob_match(
            "**/*.intent.bind.toml",
            "products/catalog/accept/product.intent.bind.toml"
        ));
        assert!(glob_match("**/*.intent.bind.toml", "a.intent.bind.toml"));
        assert!(!glob_match(
            "services/*/accept/**",
            "services/catalog/internal/x.go"
        ));
    }

    fn ctx<'a>(root: &'a Path, checks: &'a BTreeMap<String, CheckBinding>) -> GateContext<'a> {
        GateContext {
            root,
            state_dir: root,
            product: "store",
            run_id: "run1",
            stage: "verify",
            base_sha: "abc",
            checks,
            machine: None,
            finished: Vec::new(),
            no_reuse: false,
        }
    }

    #[test]
    fn named_check_runs_the_bound_command_and_records_evidence() {
        let root = tmp();
        let mut checks = BTreeMap::new();
        checks.insert(
            "accept".to_string(),
            CheckBinding {
                run: Some("mkdir -p {evidence_dir} && echo '{\"gate\": {\"verdict\": \"pass\"}}' > {evidence_dir}/report.json && echo {product}".into()),
                evidence: Some("{evidence_dir}/report.json".into()),
                assert: Some(crate::project_config::CheckAssert {
                    field: "gate.verdict".into(),
                    op: "!=".into(),
                    value: serde_yaml::Value::String("fail".into()),
                }),
                ..Default::default()
            },
        );
        checks.insert(
            "unit".to_string(),
            CheckBinding {
                run: Some("exit 3".into()),
                ..Default::default()
            },
        );
        checks.insert(
            "e2e".to_string(),
            CheckBinding {
                skip: Some("no env".into()),
                ..Default::default()
            },
        );
        let c = ctx(&root, &checks);

        let ok = eval_check(&c, "accept");
        assert!(ok.passed, "{}", ok.detail);
        let rec = ok.record.unwrap();
        assert_eq!(rec.status, "passed");
        assert_eq!(rec.exit_code, Some(0));
        assert_eq!(
            rec.evidence.unwrap().path,
            root.join("artifacts/run1/evidence/verify/report.json")
                .display()
                .to_string()
        );
        let log = std::fs::read_to_string(root.join(rec.log.unwrap())).unwrap();
        assert_eq!(log.trim(), "store");

        let bad = eval_check(&c, "unit");
        assert!(!bad.passed);
        assert_eq!(bad.record.unwrap().exit_code, Some(3));

        let skipped = eval_check(&c, "e2e");
        assert!(skipped.passed);
        assert_eq!(skipped.record.unwrap().status, "skipped");

        let unbound = eval_check(&c, "spec");
        assert!(!unbound.passed);
        assert!(unbound.detail.contains("checks.spec"), "{}", unbound.detail);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn assert_on_evidence_fails_the_check() {
        let root = tmp();
        let mut checks = BTreeMap::new();
        checks.insert(
            "accept".to_string(),
            CheckBinding {
                run: Some("mkdir -p {evidence_dir} && echo 'gate: {verdict: fail}' > {evidence_dir}/r.yaml".into()),
                evidence: Some("{evidence_dir}/r.yaml".into()),
                assert: Some(crate::project_config::CheckAssert {
                    field: "gate.verdict".into(),
                    op: "!=".into(),
                    value: serde_yaml::Value::String("fail".into()),
                }),
                ..Default::default()
            },
        );
        let r = eval_check(&ctx(&root, &checks), "accept");
        assert!(!r.passed);
        assert!(r.detail.contains("does not satisfy"), "{}", r.detail);
        let _ = std::fs::remove_dir_all(root);
    }

    /// `cli-ux/artifacts`: what the reports in the evidence directory say goes
    /// into the record; a report that cannot be understood fails the check.
    #[test]
    fn acceptance_reports_are_read_from_the_evidence_directory() {
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/intent");
        let run = |command: String| {
            let root = tmp();
            let binding = CheckBinding {
                run: Some(command),
                ..Default::default()
            };
            let checks = BTreeMap::from([("accept".to_string(), binding)]);
            let report = eval_check(&ctx(&root, &checks), "accept");
            let _ = std::fs::remove_dir_all(root);
            report
        };
        let ok = run(format!(
            "cp {fixtures}/conditions-lenient.json {{evidence_dir}}/orders.json"
        ));
        assert!(ok.passed, "{}", ok.detail);
        assert!(ok.detail.contains("never exercised"), "{}", ok.detail);
        let acceptance = ok.record.unwrap().acceptance.unwrap();
        assert_eq!(acceptance.schema_versions, [2]);

        let newer = run(format!(
            "sed 's/\"schema_version\": 2/\"schema_version\": 9/' {fixtures}/pass.json > {{evidence_dir}}/orders.json"
        ));
        assert!(!newer.passed);
        assert!(newer.detail.contains("version 9"), "{}", newer.detail);

        let failed = run(format!(
            "cp {fixtures}/fail.json {{evidence_dir}}/orders.json; exit 1"
        ));
        assert!(!failed.passed);
        assert!(failed.record.unwrap().acceptance.unwrap().failed > 0);
    }

    #[test]
    fn assert_numeric_and_manifest_recompute() {
        let root = tmp();
        let dir = root.join("docs/baseline/2026-07-13");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("baseline.yaml"),
            "golden_pass: 2\ngoldens:\n  - {id: g1, status: pass}\n  - {id: g2, status: pass}\n  - {id: g3, status: fail}\n",
        )
        .unwrap();

        let a = AssertGate {
            file: "docs/baseline/**/baseline.yaml".into(),
            field: "golden_pass".into(),
            op: ">=".into(),
            value: serde_yaml::Value::Number(2.into()),
        };
        let r = eval_assert(&root, "store", "run1", &a);
        assert!(r.passed, "{}", r.detail);

        // golden_pass=2 but only 2 of 3 goldens are status=pass → recompute matches.
        let m = ManifestRecomputesGate {
            file: "docs/baseline/**/baseline.yaml".into(),
            field: "golden_pass".into(),
            equals_count_of: "goldens".into(),
            where_clause: Some("status=pass".into()),
        };
        let ok = eval_manifest_recomputes(&root, "store", "run1", &m);
        assert!(ok.passed, "{}", ok.detail);

        // Fabricate: bump golden_pass to a lie → recompute catches it.
        std::fs::write(
            dir.join("baseline.yaml"),
            "golden_pass: 9\ngoldens:\n  - {id: g1, status: pass}\n  - {id: g2, status: pass}\n  - {id: g3, status: fail}\n",
        )
        .unwrap();
        let caught = eval_manifest_recomputes(&root, "store", "run1", &m);
        assert!(!caught.passed);
        assert!(caught.detail.contains("count=2"), "{}", caught.detail);
        let _ = std::fs::remove_dir_all(root);
    }
}
