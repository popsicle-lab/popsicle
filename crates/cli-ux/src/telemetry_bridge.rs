//! Best-effort orchestration telemetry inject (ADR-001 fail-open).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use skill_runtime::{
    PipelineRunStatus, SessionSpanContext, SessionSpanEvent, SessionSpanSink, SessionSpanSinkHandle,
};
use storage::{DocCheckRow, RunRow};

use crate::gate::CheckRecord;

pub fn orchestration_span(
    workspace_root: &Path,
    run_id: &str,
    run_row: Option<&RunRow>,
    span_name: &str,
    extra: &[(&str, &str)],
) {
    let mut attrs = base_attrs(run_id, run_row);
    for (k, v) in extra {
        attrs.insert(k.to_string(), (*v).to_string());
    }
    let _ = telemetry::record_span(workspace_root, run_id, span_name, &attrs);
}

/// After `doc check`, record pass/fail and checklist stats (Phase B).
pub fn doc_check_span(workspace_root: &Path, run_row: Option<&RunRow>, check: &DocCheckRow) {
    let Some(run_id) = run_id_from_artifact_path(&check.file_path) else {
        return;
    };
    let mut attrs = base_attrs(&run_id, run_row);
    attrs.insert("popsicle.doc_id".into(), check.doc_id.clone());
    attrs.insert("popsicle.span.kind".into(), "popsicle.doc".into());
    attrs.insert("popsicle.doc_check.passed".into(), check.passed.to_string());
    attrs.insert(
        "popsicle.doc_check.placeholder_count".into(),
        check.placeholder_count.to_string(),
    );
    attrs.insert(
        "popsicle.doc_check.checkboxes_checked".into(),
        check.checkboxes_checked.to_string(),
    );
    attrs.insert(
        "popsicle.doc_check.checkboxes_total".into(),
        check.checkboxes_total.to_string(),
    );
    attrs.insert(
        "popsicle.doc_check.body_filled".into(),
        check.body_filled.to_string(),
    );
    if let Some(skill) = skill_from_doc_path(&check.file_path) {
        attrs.insert("popsicle.skill".into(), skill);
    }
    let _ = telemetry::record_span(workspace_root, &run_id, "popsicle.doc.check", &attrs);
}

/// One evaluated check: executed or taken over from an earlier result, and
/// the time that result originally took.
pub fn check_span(
    workspace_root: &Path,
    run_id: &str,
    run_row: Option<&RunRow>,
    record: &CheckRecord,
) {
    let outcome = match (&record.command, record.reused_from.is_empty()) {
        (_, false) => "reused",
        (Some(_), true) => "executed",
        (None, true) => return,
    };
    let duration = record.finished_at.saturating_sub(record.started_at);
    let saved: u64 = record
        .reused_from
        .iter()
        .map(|r| r.finished_at.saturating_sub(r.started_at))
        .sum();
    let mut attrs = base_attrs(run_id, run_row);
    attrs.extend(
        [
            ("popsicle.span.kind", "popsicle.check".to_string()),
            ("popsicle.stage", record.stage.clone()),
            ("popsicle.check.name", record.check.clone()),
            ("popsicle.check.status", record.status.clone()),
            ("popsicle.check.outcome", outcome.into()),
            ("popsicle.check.duration_s", duration.to_string()),
            ("popsicle.check.saved_s", saved.to_string()),
            (
                "popsicle.check.queued_s",
                record.job.as_ref().map_or(0, |j| j.queued_secs).to_string(),
            ),
        ]
        .map(|(k, v)| (k.to_string(), v)),
    );
    let _ = telemetry::record_span(workspace_root, run_id, "popsicle.check", &attrs);
}

/// Sink wired into [`skill_runtime::PipelineSession`] (session.start / complete_current).
/// Holds spans emitted while a state-db write transaction is open (telemetry
/// writes to the same db, so it must wait for the commit) and replays them on
/// [`DeferredSpans::flush`].
pub struct DeferredSpans {
    inner: SessionSpanSinkHandle,
    queue: std::sync::Mutex<Vec<(SessionSpanContext, SessionSpanEvent)>>,
}

impl DeferredSpans {
    pub fn new(inner: SessionSpanSinkHandle) -> Arc<Self> {
        Arc::new(Self {
            inner,
            queue: std::sync::Mutex::new(Vec::new()),
        })
    }

    /// Emit everything queued so far; call after the transaction committed.
    pub fn flush(&self) {
        let queued = std::mem::take(&mut *self.queue.lock().unwrap_or_else(|e| e.into_inner()));
        for (ctx, event) in queued {
            self.inner.emit(&ctx, event);
        }
    }
}

impl SessionSpanSink for DeferredSpans {
    fn emit(&self, ctx: &SessionSpanContext, event: SessionSpanEvent) {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((ctx.clone(), event));
    }
}

pub fn session_span_sink(workspace_root: &Path, issue_key: &str) -> SessionSpanSinkHandle {
    Arc::new(TelemetrySessionSpanSink {
        workspace_root: workspace_root.to_path_buf(),
        issue_key: issue_key.to_string(),
    })
}

struct TelemetrySessionSpanSink {
    workspace_root: PathBuf,
    issue_key: String,
}

impl SessionSpanSink for TelemetrySessionSpanSink {
    fn emit(&self, ctx: &SessionSpanContext, event: SessionSpanEvent) {
        let (span_name, stage_name, stage_skill, span_kind) = match &event {
            SessionSpanEvent::PipelineStarted {
                stage_name,
                stage_skill,
                ..
            } => (
                "popsicle.run.start",
                stage_name.as_str(),
                stage_skill.as_str(),
                "popsicle.run",
            ),
            SessionSpanEvent::StageCompleted {
                stage_name,
                stage_skill,
                ..
            } => (
                "popsicle.stage.complete",
                stage_name.as_str(),
                stage_skill.as_str(),
                "popsicle.stage",
            ),
        };
        let mut attrs = session_attrs(ctx, &self.issue_key, stage_name, stage_skill, span_kind);
        if let SessionSpanEvent::StageCompleted {
            stage_index,
            run_status,
            ..
        } = event
        {
            attrs.insert("popsicle.stage_index".into(), stage_index.to_string());
            attrs.insert(
                "popsicle.run_completed".into(),
                matches!(run_status, PipelineRunStatus::RunCompleted).to_string(),
            );
        }
        let _ = telemetry::record_span(&self.workspace_root, &ctx.run_id, span_name, &attrs);
    }
}

fn session_attrs(
    ctx: &SessionSpanContext,
    issue_key: &str,
    stage_name: &str,
    stage_skill: &str,
    span_kind: &str,
) -> BTreeMap<String, String> {
    let mut attrs = BTreeMap::new();
    attrs.insert("popsicle.run_id".into(), ctx.run_id.clone());
    attrs.insert("popsicle.trace_id".into(), ctx.run_id.clone());
    attrs.insert("popsicle.pipeline".into(), ctx.pipeline_name.clone());
    attrs.insert("popsicle.issue_key".into(), issue_key.to_string());
    attrs.insert("popsicle.stage".into(), stage_name.to_string());
    attrs.insert("popsicle.span.kind".into(), span_kind.into());
    attrs.insert(
        "popsicle.run_status".into(),
        run_status_label(ctx.run_status),
    );
    if !stage_skill.is_empty() {
        attrs.insert("popsicle.skill".into(), stage_skill.to_string());
    }
    attrs
}

fn base_attrs(run_id: &str, run_row: Option<&RunRow>) -> BTreeMap<String, String> {
    let mut attrs = BTreeMap::new();
    attrs.insert("popsicle.run_id".into(), run_id.to_string());
    attrs.insert("popsicle.trace_id".into(), run_id.to_string());
    if let Some(row) = run_row {
        attrs.insert("popsicle.issue_key".into(), row.issue_key.clone());
        attrs.insert("popsicle.pipeline".into(), row.pipeline_name.clone());
    }
    attrs
}

/// `[<state dir>/]artifacts/{run}/…` → run id.
pub fn run_id_from_artifact_path(file_path: &str) -> Option<String> {
    let rest = match file_path.strip_prefix("artifacts/") {
        Some(rest) => rest,
        None => file_path.rsplit_once("/artifacts/")?.1,
    };
    rest.split('/').next().map(str::to_string)
}

/// Suggested `gen_ai.chat` record after LLM work in a stage.
pub fn gen_ai_hint(run_id: &str, doc_id: &str) -> String {
    format!(
        "popsicle tool run telemetry action=record span=gen_ai.chat run={run_id} doc={doc_id} model=<model> input_tokens=<n> output_tokens=<n> format=json --format json"
    )
}

/// `artifacts/{run}/{doc_id}.{skill}.md` → skill segment.
fn skill_from_doc_path(file_path: &str) -> Option<String> {
    let name = file_path.rsplit('/').next()?;
    let without_md = name.strip_suffix(".md")?;
    without_md
        .rsplit_once('.')
        .map(|(_, skill)| skill.to_string())
}

fn run_status_label(status: PipelineRunStatus) -> String {
    match status {
        PipelineRunStatus::RunPending => "pending".into(),
        PipelineRunStatus::RunInProgress => "in_progress".into(),
        PipelineRunStatus::RunCompleted => "completed".into(),
        PipelineRunStatus::RunBlocked => "blocked".into(),
    }
}

pub fn run_telemetry_tool(
    workspace_root: &Path,
    args: &BTreeMap<String, String>,
    json_format: bool,
) -> (i32, BTreeMap<String, String>) {
    let (result, code) = telemetry::run_tool(args, workspace_root);
    let fields = telemetry::result_to_json_fields(&result);
    if !json_format {
        if let Some(text) = &result.stdout {
            print!("{text}");
        } else if let Some(report) = &result.report_json {
            println!("{report}");
        } else if let Some(msg) = &result.message {
            eprintln!("telemetry: {msg}");
        } else if result.outcome == telemetry::RecordOutcome::Ok {
            if let Some(path) = &result.wal_path {
                eprintln!("telemetry: ok ({path})");
            }
        }
    }
    (code, fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_run_and_skill_from_artifact_path() {
        let p = "artifacts/run-abc/doc-1.shadow-implementer.md";
        assert_eq!(run_id_from_artifact_path(p).as_deref(), Some("run-abc"));
        let abs = "/home/u/.popsicle/workspaces/01J/artifacts/run-abc/doc-1.prd-writer.md";
        assert_eq!(run_id_from_artifact_path(abs).as_deref(), Some("run-abc"));
        assert_eq!(
            skill_from_doc_path(p).as_deref(),
            Some("shadow-implementer")
        );
    }

    #[test]
    fn gen_ai_hint_includes_run_and_doc() {
        let h = gen_ai_hint("run-1", "doc-99");
        assert!(h.contains("run=run-1"));
        assert!(h.contains("doc=doc-99"));
        assert!(h.contains("span=gen_ai.chat"));
    }
}
