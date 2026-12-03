use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use storage::remote::config::StateHandle;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalLine {
    pub ts: String,
    pub span: String,
    #[serde(flatten)]
    pub attributes: BTreeMap<String, String>,
}

pub(crate) const NO_WORKSPACE_ID: &str =
    "no workspace state: run `popsicle init` (needs a workspace_id in .popsicle/project.yaml)";

/// The checkout's state db (ADR-034 Decision 6: telemetry lives in the
/// `telemetry_events` table); `None` until the workspace has one.
/// In team mode this is the team host (ADR-042); still fail-open.
pub(crate) fn state_db(workspace_root: &Path) -> Option<StateHandle> {
    let state = storage::workspace_dir::state_dir(workspace_root).ok()?;
    StateHandle::open(&state).ok().flatten()
}

/// Record one span for `run_id`; returns where it was stored.
pub fn append_span(
    workspace_root: &Path,
    run_id: &str,
    span_name: &str,
    attributes: &BTreeMap<String, String>,
) -> Result<String, String> {
    let mut db = state_db(workspace_root).ok_or(NO_WORKSPACE_ID)?;
    let now = SystemTime::now();
    let mut attrs = redact_attributes(attributes);
    let last = db
        .read(|r| r.telemetry_events(run_id))
        .map_err(|e| e.to_string())?
        .pop()
        .and_then(|e| parse_wal_ts(&e.at));
    if let Some(ms) = last
        .and_then(|prev| now.duration_since(prev).ok())
        .map(|d| d.as_millis() as u64)
    {
        attrs.insert("popsicle.duration_ms".into(), ms.to_string());
    }
    let event = storage::TelemetryEventRow {
        id: 0,
        at: format_system_time(now),
        session_id: std::env::var("POPSICLE_SESSION")
            .ok()
            .filter(|s| !s.is_empty()),
        run_id: run_id.to_string(),
        span: span_name.to_string(),
        payload: serde_json::to_string(&attrs).map_err(|e| e.to_string())?,
    };
    db.write(|tx| tx.insert_telemetry_event(&event))
        .map_err(|e| e.to_string())?;
    Ok(format!("state.db#telemetry_events/{run_id}"))
}

/// All spans of a run, in order; no workspace state → empty (fail-open).
pub fn read_wal_lines(workspace_root: &Path, run_id: &str) -> Vec<WalLine> {
    let Some(db) = state_db(workspace_root) else {
        return vec![];
    };
    db.read(|r| r.telemetry_events(run_id))
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            let mut attributes: BTreeMap<String, String> =
                serde_json::from_str(&e.payload).unwrap_or_default();
            if let Some(session) = e.session_id {
                attributes.insert("popsicle.session".into(), session);
            }
            WalLine {
                ts: e.at,
                span: e.span,
                attributes,
            }
        })
        .collect()
}

/// Runs with telemetry, most recently active first.
pub fn recent_run_ids(workspace_root: &Path, limit: usize) -> Vec<String> {
    state_db(workspace_root)
        .and_then(|db| db.read(|r| r.telemetry_run_ids(limit)).ok())
        .unwrap_or_default()
}

fn parse_wal_ts(ts: &str) -> Option<SystemTime> {
    let ts = ts.strip_suffix('Z')?;
    let (secs, millis) = ts.split_once('.')?;
    let secs: u64 = secs.parse().ok()?;
    let millis: u32 = millis.parse().ok()?;
    Some(UNIX_EPOCH + Duration::from_secs(secs) + Duration::from_millis(millis as u64))
}

fn format_system_time(time: SystemTime) -> String {
    let dur = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}.{:03}Z", dur.as_secs(), dur.subsec_millis())
}

fn redact_attributes(attrs: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    attrs
        .iter()
        .map(|(k, v)| {
            if is_sensitive_attribute_key(k) {
                (k.clone(), "[REDACTED]".into())
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect()
}

/// Redact secrets but preserve OTel token *counts* (`input_tokens`, `output_tokens`, …).
fn is_sensitive_attribute_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "input_tokens" | "output_tokens" | "total_tokens" | "prompt_tokens" | "completion_tokens"
    ) {
        return false;
    }
    const SENSITIVE: &[&str] = &["authorization", "password", "api_key", "secret", "bearer"];
    if SENSITIVE.iter().any(|s| lower.contains(s)) {
        return true;
    }
    lower == "token" || lower.ends_with("_token")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_counts_are_not_redacted() {
        let tmp = crate::test_support::checkout("wal-redact");
        let run = "run-redact";
        let mut attrs = BTreeMap::new();
        attrs.insert("input_tokens".into(), "1200".into());
        attrs.insert("output_tokens".into(), "400".into());
        attrs.insert("access_token".into(), "secret-value".into());
        append_span(&tmp, run, "gen_ai.chat", &attrs).unwrap();
        let line = read_wal_lines(&tmp, run).remove(0);
        assert_eq!(
            line.attributes.get("input_tokens").map(String::as_str),
            Some("1200")
        );
        assert_eq!(
            line.attributes.get("output_tokens").map(String::as_str),
            Some("400")
        );
        assert_eq!(
            line.attributes.get("access_token").map(String::as_str),
            Some("[REDACTED]")
        );
    }

    #[test]
    fn duration_ms_on_second_append() {
        let tmp = crate::test_support::checkout("wal-dur");
        let run = "run-dur";
        let mut a = BTreeMap::new();
        a.insert("k".into(), "v".into());
        append_span(&tmp, run, "first", &a).unwrap();
        append_span(&tmp, run, "second", &a).unwrap();
        let lines = read_wal_lines(&tmp, run);
        assert!(lines.len() >= 2);
        let last = lines.last().unwrap();
        assert!(last.attributes.contains_key("popsicle.duration_ms"));
    }
}
