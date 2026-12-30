//! Results of a check that a GitHub workflow ran (PDR-025).
//!
//! The workflow runs `popsicle check run`, which writes what it checked out,
//! the check's configuration and a digest of every file next to the reports.
//! A green workflow alone proves little: for a pull request GitHub checks out
//! a merge commit nobody has, and a branch can change the workflow that
//! judges it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use skill_runtime::GateSpec;
use storage::time::{parse_rfc3339, unix_now};
use storage::WorkspaceError;

use crate::gate::{head_commit, sha256_file, CheckRecord, EvidenceFile, GateContext, GateReport};
use crate::github::Host;
use crate::project_config::{load_project_config, CheckBinding};
use crate::workspace::artifacts_rel;

const MANIFEST: &str = "popsicle-check.json";
const KIND: &str = "popsicle.check_result";
const SCHEMA_VERSION: u64 = 1;
/// Stands in for the run and stage where a check is run on its own.
const RUN: &str = "external";
const STAGE: &str = "check";
/// Events that check out the commit they name.
const EVENTS: &[&str] = &["workflow_dispatch", "push"];
/// How long GitHub may take to list a workflow run it was asked for.
const LISTING_SECS: i64 = 90;
const DELEGATIONS_REL: &str = "artifacts/_delegations";

/// `checks.<name>.external`: the one workflow whose results count.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalSource {
    /// Path of the workflow file in the repository.
    pub workflow: String,
    /// Artifact with what `popsicle check run` wrote; `{check}` and
    /// `{product}` are filled in.
    #[serde(default = "default_artifact")]
    pub artifact: String,
    /// `popsicle check delegate` may start the workflow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dispatch: bool,
    /// Never run the check here; without an external result, wait.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

fn default_artifact() -> String {
    "popsicle-{check}-{product}".into()
}

/// Where an external result comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub repository: String,
    pub workflow: String,
    pub run_id: u64,
    pub attempt: u64,
    pub url: String,
    pub event: String,
    pub queued_secs: i64,
    pub run_secs: i64,
    pub fetch_secs: i64,
}

/// What `popsicle check run` writes beside the evidence.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Manifest {
    kind: String,
    schema_version: u64,
    tool: String,
    check: String,
    product: String,
    base_sha: String,
    record: CheckRecord,
    files: Vec<EvidenceFile>,
}

fn problem(why: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::InvalidState(format!("external:{why}"))
}

/// Files below `dir`, relative to it.
fn files_in(dir: &Path) -> std::io::Result<BTreeSet<String>> {
    let (mut out, mut open) = (BTreeSet::new(), vec![dir.to_path_buf()]);
    while let Some(d) = open.pop() {
        for entry in std::fs::read_dir(d)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                // It could name a file outside.
                let what = format!("{} is a link", entry.path().display());
                return Err(std::io::Error::other(what));
            }
            if kind.is_dir() {
                open.push(entry.path());
            } else if let Ok(rel) = entry.path().strip_prefix(dir) {
                out.insert(rel.to_string_lossy().into_owned());
            }
        }
    }
    Ok(out)
}

/// `popsicle check run`: run the check in this checkout and write the result,
/// its reports and a list of the files to `out`.
pub fn run_check(
    root: &Path,
    name: &str,
    product: &str,
    base_sha: &str,
    out: &Path,
) -> Result<CheckRecord, WorkspaceError> {
    let config = load_project_config(root).map_err(problem)?;
    let binding = config
        .checks
        .get(name)
        .filter(|b| b.run.is_some() && b.skip.is_none())
        .ok_or_else(|| problem(format!("this project does not run a check `{name}`")))?;
    std::fs::create_dir_all(out).map_err(problem)?;
    if !files_in(out).map_err(problem)?.is_empty() {
        return Err(problem(format!("{} is not empty", out.display())));
    }
    let out = std::fs::canonicalize(out).map_err(problem)?;
    let here = std::fs::canonicalize(root).map_err(problem)?;
    if let Ok(inside) = out.strip_prefix(&here) {
        let ignored = Command::new("git")
            .args(["check-ignore", "-q"])
            .arg(inside.join("x"))
            .current_dir(root)
            .status()
            .is_ok_and(|s| s.success());
        if !ignored {
            return Err(problem(format!(
                "{} is in the checkout and would make it dirty; choose a directory outside, such as $RUNNER_TEMP/popsicle",
                out.display()
            )));
        }
    }
    let ctx = GateContext {
        root,
        state_dir: &out,
        product,
        run_id: RUN,
        stage: STAGE,
        base_sha,
        checks: &config.checks,
        machine: Some(RUN.into()),
        finished: Vec::new(),
        no_reuse: true,
    };
    let report = crate::gate::evaluate_one(&ctx, &GateSpec::Check(name.into()));
    let mut record = report
        .record
        .ok_or_else(|| problem("the check left no record"))?;
    record.machine = None;
    if binding.environment.is_some() {
        // Shown with the result; comparing it is up to the project.
        record.environment = crate::check_reuse::environment(&ctx, binding)
            .ok()
            .flatten();
    }
    let files = files_in(&out)
        .map_err(problem)?
        .into_iter()
        .filter_map(|path| {
            let sha256 = sha256_file(&out.join(&path))?;
            Some(EvidenceFile { path, sha256 })
        })
        .collect();
    let manifest = Manifest {
        kind: KIND.into(),
        schema_version: SCHEMA_VERSION,
        tool: format!("popsicle {}", env!("CARGO_PKG_VERSION")),
        check: name.into(),
        product: product.into(),
        base_sha: base_sha.into(),
        record: record.clone(),
        files,
    };
    let text = serde_json::to_vec_pretty(&manifest).map_err(problem)?;
    std::fs::write(out.join(MANIFEST), text).map_err(problem)?;
    Ok(record)
}

/// One run of the workflow and whether it can be taken.
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub run_id: u64,
    pub url: String,
    pub event: String,
    pub pending: bool,
    /// Why it does not count; `None`: it does.
    pub refused: Option<String>,
    pub record: Option<CheckRecord>,
}

fn source_of<'a>(
    ctx: &'a GateContext,
    name: &str,
) -> Result<(&'a CheckBinding, &'a ExternalSource), WorkspaceError> {
    let binding = ctx.checks.get(name);
    binding
        .and_then(|b| Some((b, b.external.as_ref()?)))
        .ok_or_else(|| {
            problem(format!(
                "no workflow is trusted for `{name}`; name one in `checks.{name}.external.workflow`"
            ))
        })
}

fn clean_head(ctx: &GateContext) -> Result<String, WorkspaceError> {
    match head_commit(ctx.root) {
        (Some(commit), false) => Ok(commit),
        (Some(_), true) => Err(problem(
            "an external result is about a commit: commit (or remove) your changes first",
        )),
        _ => Err(problem("this is not a git checkout")),
    }
}

fn file_name(workflow: &str) -> &str {
    workflow.rsplit('/').next().unwrap_or(workflow)
}

fn runs(host: &dyn Host, workflow: &str, commit: &str) -> Result<Vec<Value>, WorkspaceError> {
    let path = format!(
        "repos/{}/actions/workflows/{}/runs?head_sha={commit}&per_page=30",
        host.repository(),
        file_name(workflow)
    );
    let found = host.api("GET", &path, None)?;
    Ok(found["workflow_runs"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

/// The workflow file at the commit is the one on the default branch.
fn workflow_unchanged(
    host: &dyn Host,
    ctx: &GateContext,
    workflow: &str,
    commit: &str,
) -> Result<bool, WorkspaceError> {
    let here = Command::new("git")
        .args(["rev-parse", &format!("{commit}:{workflow}")])
        .current_dir(ctx.root)
        .output()
        .map_err(problem)?;
    let here = String::from_utf8_lossy(&here.stdout).trim().to_string();
    let path = format!(
        "repos/{}/contents/{workflow}?ref={}",
        host.repository(),
        host.default_branch()
    );
    let there = host.api("GET", &path, None)?;
    Ok(!here.is_empty() && there["sha"].as_str() == Some(&here))
}

/// What does not depend on the result itself.
fn refuse_run(host: &dyn Host, source: &ExternalSource, run: &Value) -> Option<String> {
    let text = |v: &Value| v.as_str().unwrap_or("?").to_string();
    let repository = text(&run["head_repository"]["full_name"]);
    if repository != host.repository() {
        return Some(format!("it ran for {repository}, not for this repository"));
    }
    // GitHub appends `@<ref>` for some events.
    let path = text(&run["path"]);
    if path.split('@').next() != Some(&source.workflow) {
        return Some(format!("it is the workflow {path}"));
    }
    let event = text(&run["event"]);
    if !EVENTS.contains(&event.as_str()) {
        return Some(format!(
            "it ran on `{event}`, which can check out another commit than the one it names"
        ));
    }
    let conclusion = text(&run["conclusion"]);
    (conclusion != "success").then(|| format!("the workflow run ended as {conclusion}"))
}

struct Wanted<'a> {
    check: &'a str,
    product: &'a str,
    commit: &'a str,
    fingerprint: &'a str,
}

/// The manifest in `dir`, when it is about what is wanted and the files are
/// the ones it lists.
fn read_result(dir: &Path, wanted: &Wanted) -> Result<Manifest, String> {
    let text = std::fs::read(dir.join(MANIFEST))
        .map_err(|_| format!("there is no {MANIFEST}: was it written by `popsicle check run`?"))?;
    let value: Value = serde_json::from_slice(&text).map_err(|e| format!("{MANIFEST}: {e}"))?;
    if value["kind"] != KIND || value["schema_version"] != SCHEMA_VERSION {
        return Err(format!(
            "{MANIFEST} is {} version {}, this popsicle reads {KIND} version {SCHEMA_VERSION}",
            value["kind"], value["schema_version"]
        ));
    }
    let m: Manifest = serde_json::from_value(value).map_err(|e| format!("{MANIFEST}: {e}"))?;
    let record = &m.record;
    if record.commit.as_deref() != Some(wanted.commit) {
        return Err(format!(
            "it checked out {}, not this commit",
            record.commit.as_deref().unwrap_or("no commit")
        ));
    }
    if record.dirty {
        return Err("its checkout had changes the commit does not have".into());
    }
    if m.check != wanted.check || record.check != wanted.check {
        return Err(format!("it is a result of `{}`", m.check));
    }
    if m.product != wanted.product {
        return Err(format!("it is about the product `{}`", m.product));
    }
    if record.fingerprint.as_deref() != Some(wanted.fingerprint) {
        return Err("the check is configured differently here, or was given another base".into());
    }
    let listed: BTreeSet<String> = m.files.iter().map(|f| f.path.clone()).collect();
    let mut present = files_in(dir).map_err(|e| e.to_string())?;
    present.remove(MANIFEST);
    if listed != present {
        let odd: Vec<&String> = listed.symmetric_difference(&present).take(3).collect();
        return Err(format!("its files are not the ones it lists: {odd:?}"));
    }
    for file in &m.files {
        if sha256_file(&dir.join(&file.path)).as_deref() != Some(&*file.sha256) {
            return Err(format!("{} is not what was written", file.path));
        }
    }
    Ok(m)
}

/// Seconds the run waited for a runner and worked.
fn times(host: &dyn Host, run: &Value) -> (i64, i64) {
    let at = |v: &Value| v.as_str().and_then(parse_rfc3339);
    let path = format!(
        "repos/{}/actions/runs/{}/jobs",
        host.repository(),
        run["id"]
    );
    let jobs = host.api("GET", &path, None).ok();
    let jobs = jobs.as_ref().and_then(|j| j["jobs"].as_array());
    let jobs = jobs.map(Vec::as_slice).unwrap_or_default();
    let started = jobs.iter().filter_map(|j| at(&j["started_at"])).min();
    let ended = jobs.iter().filter_map(|j| at(&j["completed_at"])).max();
    let asked = at(&run["run_started_at"]).or(at(&run["created_at"]));
    let started = started.or(asked).unwrap_or(0);
    let ended = ended.or(at(&run["updated_at"])).unwrap_or(started);
    let waited = started - asked.unwrap_or(started);
    (waited.max(0), (ended - started).max(0))
}

fn artifact_name(source: &ExternalSource, ctx: &GateContext, name: &str) -> String {
    source
        .artifact
        .replace("{check}", name)
        .replace("{product}", ctx.product)
}

/// Fetch and verify one run's result, and keep it as evidence of `ctx`.
fn take(
    host: &dyn Host,
    ctx: &GateContext,
    source: &ExternalSource,
    run: &Value,
    wanted: &Wanted,
) -> Result<Result<CheckRecord, String>, WorkspaceError> {
    let id = run["id"].as_u64().unwrap_or(0);
    let artifact = artifact_name(source, ctx, wanted.check);
    let path = format!("repos/{}/actions/runs/{id}/artifacts", host.repository());
    let all = host.api("GET", &path, None)?;
    let found = all["artifacts"].as_array().into_iter().flatten();
    let Some(found) = found.into_iter().find(|a| a["name"] == *artifact) else {
        return Ok(Err(format!("it has no artifact `{artifact}`")));
    };
    if found["expired"] == true {
        return Ok(Err(format!(
            "its artifact `{artifact}` has expired; run it again"
        )));
    }
    let evidence = ctx
        .state_dir
        .join(artifacts_rel(ctx.run_id))
        .join("evidence");
    let stage = evidence.join(ctx.stage);
    std::fs::create_dir_all(&stage).map_err(problem)?;
    let tmp = stage.join(format!(".{}.tmp", ulid::Ulid::generate()));
    std::fs::create_dir_all(&tmp).map_err(problem)?;
    let clock = Instant::now();
    let read = host
        .download(id, &artifact, &tmp)
        .map(|()| read_result(&tmp, wanted));
    let fetch_secs = clock.elapsed().as_secs() as i64;
    let manifest = match read {
        Ok(Ok(m)) => m,
        other => {
            let _ = std::fs::remove_dir_all(&tmp);
            return other.map(|r| Err(r.err().unwrap_or_default()));
        }
    };
    let kept = stage.join(format!("{}-github-{id}", wanted.check));
    let _ = std::fs::remove_dir_all(&kept);
    std::fs::rename(&tmp, &kept).map_err(problem)?;
    let (queued_secs, run_secs) = times(host, run);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let mut record = manifest.record;
    let listed: BTreeMap<&str, &str> = manifest
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.sha256.as_str()))
        .collect();
    // Paths of the machine it ran on, as paths here. One that is not among
    // the listed files would leave part of the result unjudged.
    let here = |recorded: &str| -> Result<(String, String), String> {
        let inside = artifacts_rel(RUN);
        let rel = recorded
            .split_once(&inside)
            .map(|(_, rest)| format!("{inside}{rest}"));
        rel.and_then(|rel| {
            let sha256 = listed.get(rel.as_str())?.to_string();
            Some((kept.join(&rel).display().to_string(), sha256))
        })
        .ok_or_else(|| format!("its record names {recorded}, which it did not bring along"))
    };
    let file = |f: &Option<EvidenceFile>| -> Result<Option<EvidenceFile>, String> {
        let found = f.as_ref().map(|f| here(&f.path)).transpose()?;
        Ok(found.map(|(path, sha256)| EvidenceFile { path, sha256 }))
    };
    let log = record.log.as_deref().map(here).transpose();
    let mut traces = record.traces.take();
    for f in traces.iter_mut().flat_map(|t| &mut t.files) {
        match here(&f.path) {
            Ok((path, _)) => f.path = path,
            Err(why) => return Ok(Err(why)),
        }
    }
    record.traces = traces;
    match (file(&record.evidence), file(&record.clauses), log) {
        (Ok(evidence), Ok(clauses), Ok(log)) => {
            record.evidence = evidence;
            record.clauses = clauses;
            record.log = log.map(|(path, _)| path);
        }
        (Err(why), ..) | (_, Err(why), _) | (.., Err(why)) => return Ok(Err(why)),
    }
    record.stage = ctx.stage.into();
    record.machine = None;
    record.job = None;
    record.red = None;
    record.coverage = None;
    record.reused_from = Vec::new();
    record.external = Some(Origin {
        repository: host.repository().into(),
        workflow: source.workflow.clone(),
        run_id: id,
        attempt: run["run_attempt"].as_u64().unwrap_or(1),
        url: text(&run["html_url"]),
        event: text(&run["event"]),
        queued_secs,
        run_secs,
        fetch_secs,
    });
    Ok(Ok(record))
}

/// The workflow's runs for the commit `ctx` is at, newest first; the first
/// one that counts is taken into the run's evidence.
///
/// `cli-ux/external#AcceptExternalResult`.
pub fn collect(
    host: &dyn Host,
    ctx: &GateContext,
    name: &str,
) -> Result<Vec<Candidate>, WorkspaceError> {
    let (binding, source) = source_of(ctx, name)?;
    let commit = clean_head(ctx)?;
    let fingerprint = crate::check_reuse::fingerprint(ctx, name, binding);
    let wanted = Wanted {
        check: name,
        product: ctx.product,
        commit: &commit,
        fingerprint: &fingerprint,
    };
    let runs = runs(host, &source.workflow, &commit)?;
    if runs.is_empty() {
        return Ok(Vec::new());
    }
    let unchanged = workflow_unchanged(host, ctx, &source.workflow, &commit)?;
    let mut out: Vec<Candidate> = Vec::new();
    for run in &runs {
        let mut candidate = Candidate {
            run_id: run["id"].as_u64().unwrap_or(0),
            url: run["html_url"].as_str().unwrap_or_default().into(),
            event: run["event"].as_str().unwrap_or_default().into(),
            pending: run["status"] != "completed",
            refused: None,
            record: None,
        };
        let taken = out.iter().any(|c| c.record.is_some());
        candidate.refused = if candidate.pending {
            Some("it is not finished".into())
        } else if let Some(why) = refuse_run(host, source, run) {
            Some(why)
        } else if !unchanged {
            Some(format!(
                "{} differs from the one on {}: a branch cannot change what judges it",
                source.workflow,
                host.default_branch()
            ))
        } else if taken {
            Some("a newer one is used".into())
        } else {
            match take(host, ctx, source, run, &wanted)? {
                Ok(record) => {
                    candidate.record = Some(record);
                    None
                }
                Err(why) => Some(why),
            }
        };
        out.push(candidate);
    }
    Ok(out)
}

/// An external result as the verdict of a gate; how it was found out is in
/// the detail.
pub(crate) fn report(record: CheckRecord) -> GateReport {
    let mut record = record;
    let detail = record.external.as_ref().map_or(String::new(), |o| {
        format!(
            "{} run {} in {} ({}), waited {}s, ran {}s",
            o.workflow, o.run_id, o.repository, o.url, o.queued_secs, o.run_secs
        )
    });
    record.detail = if record.detail.is_empty() {
        detail
    } else {
        format!("{detail}; {}", record.detail)
    };
    GateReport {
        name: format!("check:{}", record.check),
        passed: record.status == "passed",
        detail: record.detail.clone(),
        record: Some(record),
    }
}

// ---- delegation ----

#[derive(Debug, Serialize, Deserialize)]
struct Asked {
    at: i64,
}

fn asked_path(ctx: &GateContext, name: &str, commit: &str) -> PathBuf {
    let key = format!("{commit}-{name}-{}.json", ctx.product);
    ctx.state_dir.join(DELEGATIONS_REL).join(key)
}

/// Whether an unfinished run of the workflow is (or may be) for this check:
/// its `run-name` says so, or says nothing popsicle understands.
fn may_be_for(run: &Value, name: &str, product: &str) -> bool {
    let title = run["display_title"].as_str().unwrap_or_default();
    match title.strip_prefix("popsicle ") {
        Some(rest) => rest.split_whitespace().eq([name, product]),
        None => true,
    }
}

/// Start the workflow for the commit `ctx` is at.
///
/// `cli-ux/external#DelegateCheck`.
pub fn delegate(host: &dyn Host, ctx: &GateContext, name: &str) -> Result<(), WorkspaceError> {
    let (_, source) = source_of(ctx, name)?;
    if !source.dispatch {
        return Err(problem(format!(
            "the project does not let popsicle start {}; set `checks.{name}.external.dispatch: true` to allow it",
            source.workflow
        )));
    }
    let commit = clean_head(ctx)?;
    let branch = Command::new("git")
        .args(["symbolic-ref", "--short", "HEAD"])
        .current_dir(ctx.root)
        .output()
        .map_err(problem)?;
    let branch = String::from_utf8_lossy(&branch.stdout).trim().to_string();
    if branch.is_empty() {
        return Err(problem(
            "GitHub runs a workflow on a branch; this checkout is on none",
        ));
    }
    // `/` stays: it is part of the path GitHub expects.
    let path = format!("repos/{}/branches/{branch}", host.repository());
    let published = host.api("GET", &path, None).ok();
    if published.is_none_or(|b| b["commit"]["sha"] != *commit) {
        return Err(problem(format!(
            "push first: {branch} on GitHub is not at {commit}"
        )));
    }
    let now = unix_now();
    let running = runs(host, &source.workflow, &commit)?;
    let open = |r: &&Value| r["status"] != "completed" && may_be_for(r, name, ctx.product);
    if let Some(run) = running.iter().find(open) {
        return Err(problem(format!(
            "this commit is being checked already: {}",
            run["html_url"].as_str().unwrap_or("?")
        )));
    }
    let asked = asked_path(ctx, name, &commit);
    let recent = std::fs::read(&asked)
        .ok()
        .and_then(|b| serde_json::from_slice::<Asked>(&b).ok())
        .filter(|a| (0..LISTING_SECS).contains(&(now - a.at)));
    let listed_since = |a: &Asked| {
        running.iter().any(|r| {
            let created = r["created_at"].as_str().and_then(parse_rfc3339);
            may_be_for(r, name, ctx.product) && created.is_some_and(|c| c + 5 >= a.at)
        })
    };
    if recent.is_some_and(|a| !listed_since(&a)) {
        return Err(problem(
            "GitHub was asked a moment ago and has not listed the run yet",
        ));
    }
    let path = format!(
        "repos/{}/actions/workflows/{}/dispatches",
        host.repository(),
        file_name(&source.workflow)
    );
    let body = json!({
        "ref": branch,
        "inputs": {"check": name, "product": ctx.product, "base_sha": ctx.base_sha},
    });
    host.api("POST", &path, Some(&body))?;
    if let Some(dir) = asked.parent() {
        std::fs::create_dir_all(dir).map_err(problem)?;
    }
    let text = serde_json::to_vec(&Asked { at: now }).map_err(problem)?;
    std::fs::write(&asked, text).map_err(problem)
}
