use std::path::Path;

use crate::config::load_config;
use crate::otlp::{build_span_exporter, export_span_batch, wal_lines_to_span_data};
use crate::wal::{read_wal_lines, state_db, NO_WORKSPACE_ID};
use crate::{RecordOutcome, RecordResult};

fn exported_key(run_id: &str) -> String {
    format!("telemetry_exported:{run_id}")
}

pub fn status(workspace_root: &Path, run_id: Option<&str>) -> RecordResult {
    let Some(run_id) = run_id.filter(|s| !s.is_empty()) else {
        return RecordResult::degraded("run= required for status");
    };
    let Some(db) = state_db(workspace_root) else {
        return RecordResult::degraded(NO_WORKSPACE_ID);
    };
    let total = db
        .read(|r| r.telemetry_events(run_id))
        .map(|e| e.len())
        .unwrap_or(0);
    let exported = db
        .read(|r| r.get_meta(&exported_key(run_id)))
        .ok()
        .flatten()
        .unwrap_or(0);
    let config = load_config(workspace_root);
    let state = serde_json::json!({
        "spans": total,
        "lines_exported": exported,
        "endpoint": config.exporter.endpoint,
        "protocol": protocol_label(&config),
    });
    RecordResult {
        outcome: RecordOutcome::Ok,
        message: Some(state.to_string()),
        wal_path: None,
        stdout: None,
        report_json: None,
    }
}

pub fn flush(workspace_root: &Path, run_id: Option<&str>) -> RecordResult {
    let Some(run_id) = run_id.filter(|s| !s.is_empty()) else {
        return RecordResult::degraded("run= required for flush");
    };
    flush_run_internal(workspace_root, run_id, true)
}

fn ok(message: String) -> RecordResult {
    RecordResult {
        outcome: RecordOutcome::Ok,
        message: Some(message),
        wal_path: None,
        stdout: None,
        report_json: None,
    }
}

/// Export spans not exported yet via OTLP HTTP/protobuf; progress is kept in
/// the state db (`meta`), so a later flush resumes where this one stopped.
pub fn flush_run_internal(workspace_root: &Path, run_id: &str, force: bool) -> RecordResult {
    let config = load_config(workspace_root);
    let Some(mut db) = state_db(workspace_root) else {
        return RecordResult::degraded(NO_WORKSPACE_ID);
    };
    let lines = read_wal_lines(workspace_root, run_id);
    if lines.is_empty() {
        return RecordResult::degraded("no spans recorded for this run");
    }
    let key = exported_key(run_id);
    let prev = db
        .read(|r| r.get_meta(&key))
        .ok()
        .flatten()
        .unwrap_or(0)
        .max(0) as usize;
    let total = lines.len();
    let save = |db: &mut storage::remote::config::StateHandle, n: usize| {
        db.write(|tx| tx.set_meta(&key, n as i64)).is_ok()
    };
    if config.exporter.endpoint.trim().is_empty() {
        if !save(&mut db, total) {
            return RecordResult::degraded("failed to record export progress");
        }
        return ok("spans ready; no exporter.endpoint configured".into());
    }
    if total <= prev && !force {
        return ok("no new spans to export".into());
    }
    let batch = wal_lines_to_span_data(run_id, &lines);
    let to_export: Vec<_> = batch.into_iter().skip(prev).collect();
    let mut exporter = match build_span_exporter(&config.exporter) {
        Ok(e) => e,
        Err(e) => return RecordResult::degraded(e),
    };
    match export_span_batch(&mut exporter, to_export) {
        Ok(()) if save(&mut db, total) => {
            ok(format!("otlp export ok ({total} spans, http/protobuf)"))
        }
        Ok(()) => RecordResult::degraded("exported, but failed to record export progress"),
        Err(e) => RecordResult::degraded(e),
    }
}

fn protocol_label(config: &crate::config::OtelConfig) -> String {
    let p = config.exporter.protocol.trim();
    if p.is_empty() {
        "http/protobuf".into()
    } else {
        p.to_string()
    }
}
