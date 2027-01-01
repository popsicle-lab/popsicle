//! Black-box contract of the store API (ADR-042, `store.yaml`): run it
//! against any host with `POPSICLE_STORE_URL` / `POPSICLE_STORE_TOKEN`.
//! Each run uses fresh workspace ids, so it is safe against a live host.

use std::collections::BTreeSet;

use reqwest::blocking::Client;
use serde_json::{json, Value};
use storage::remote::RemoteStore;
use storage::topics::{Awaiting, IssueDependencies, Member, Place, Topic};
use storage::{Counter, IssueRow, StateRead, WorkspaceError};

use crate::conformance::CaseResult;

#[derive(Debug, Clone)]
pub struct StoreTarget {
    pub base: String,
    pub token: String,
}

impl StoreTarget {
    pub fn from_env() -> Option<Self> {
        Some(Self {
            base: std::env::var("POPSICLE_STORE_URL").ok()?,
            token: std::env::var("POPSICLE_STORE_TOKEN").ok()?,
        })
    }

    fn store(&self, ws: &str) -> RemoteStore {
        RemoteStore::new(&self.base, ws, &self.token).with_identity("contract", None)
    }
}

fn fresh_id(tag: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("contract-{tag}-{ms}-{}", N.fetch_add(1, Ordering::SeqCst))
}

fn issue(key: &str) -> IssueRow {
    IssueRow {
        key: key.into(),
        issue_type: "bug".into(),
        priority: "low".into(),
        status: "open".into(),
        title: "contract".into(),
        product_id: "demo".into(),
        spec_id: "demo".into(),
        pipeline: None,
        description: String::new(),
        scope: vec![],
    }
}

fn ensure(cond: bool, msg: impl Into<String>) -> Result<(), String> {
    if cond {
        Ok(())
    } else {
        Err(msg.into())
    }
}

fn s(e: WorkspaceError) -> String {
    e.to_string()
}

fn raw(
    t: &StoreTarget,
    method: &str,
    path: &str,
    token: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut r = Client::new()
        .request(method.parse().unwrap(), format!("{}{path}", t.base))
        .bearer_auth(token);
    if let Some(b) = body {
        r = r.json(&b);
    }
    match r.send() {
        Ok(resp) => {
            let code = resp.status().as_u16();
            (code, resp.json().unwrap_or(Value::Null))
        }
        Err(e) => (0, json!({"error": e.to_string()})),
    }
}

/// Run every case; failures carry a reason.
pub fn run(t: &StoreTarget) -> Vec<CaseResult> {
    type Case = fn(&StoreTarget) -> Result<(), String>;
    let cases: Vec<(&'static str, Case)> = vec![
        ("schema_version_matches_client", schema_matches),
        ("create_is_idempotent", create_idempotent),
        ("bad_token_is_401", bad_token),
        ("unknown_workspace_is_404", unknown_workspace),
        ("numbers_distinct_across_clients", numbers_distinct),
        ("failed_transaction_rolls_back", failed_tx_rolls_back),
        ("topics_and_dependencies_are_stored", topics_stored),
        ("read_rejects_write_ops", read_rejects_writes),
        ("files_need_current_base", files_need_base),
        ("only_state_files_sync", only_state_files),
    ];
    cases
        .into_iter()
        .map(|(name, f)| CaseResult {
            name,
            outcome: f(t),
        })
        .collect()
}

fn schema_matches(t: &StoreTarget) -> Result<(), String> {
    let st = t.store(&fresh_id("schema"));
    st.create().map_err(s)?;
    st.ensure_schema().map(|_| ()).map_err(s)
}

fn create_idempotent(t: &StoreTarget) -> Result<(), String> {
    let st = t.store(&fresh_id("create"));
    st.create().map_err(s)?;
    st.write(|tx| tx.put_issue(&issue("PROJ-1"))).map_err(s)?;
    st.create().map_err(s)?;
    ensure(
        st.reader().list_issues().map_err(s)?.len() == 1,
        "second create wiped the workspace",
    )
}

fn bad_token(t: &StoreTarget) -> Result<(), String> {
    let ws = fresh_id("auth");
    t.store(&ws).create().map_err(s)?;
    let (code, _) = raw(
        t,
        "GET",
        &format!("/v1/store/{ws}/info"),
        "wrong-token",
        None,
    );
    ensure(code == 401, format!("expected 401, got {code}"))?;
    let bad = RemoteStore::new(&t.base, &ws, "wrong-token");
    match bad.info() {
        Err(WorkspaceError::InvalidState(m)) if m.starts_with("team-auth:") => Ok(()),
        other => Err(format!("expected team-auth error, got {other:?}")),
    }
}

fn unknown_workspace(t: &StoreTarget) -> Result<(), String> {
    match t.store(&fresh_id("missing")).info() {
        Err(WorkspaceError::NotFound(_)) => Ok(()),
        other => Err(format!("expected not found, got {other:?}")),
    }
}

/// CollabI15: two clients creating issues at once never share a number.
fn numbers_distinct(t: &StoreTarget) -> Result<(), String> {
    let ws = fresh_id("numbers");
    t.store(&ws).create().map_err(s)?;
    let workers: Vec<_> = (0..2)
        .map(|_| {
            let (t, ws) = (t.clone(), ws.clone());
            std::thread::spawn(move || {
                let st = t.store(&ws);
                (0..4)
                    .map(|_| {
                        st.write(|tx| {
                            let n = tx.next_counter(Counter::Issue)?;
                            tx.put_issue(&issue(&format!("PROJ-{n}")))?;
                            Ok(n)
                        })
                    })
                    .collect::<Result<Vec<u32>, _>>()
            })
        })
        .collect();
    let mut all = Vec::new();
    for w in workers {
        all.extend(w.join().map_err(|_| "worker panicked")?.map_err(s)?);
    }
    let distinct: BTreeSet<u32> = all.iter().copied().collect();
    ensure(distinct.len() == 8, format!("numbers {all:?}"))?;
    let rows = t.store(&ws).reader().list_issues().map_err(s)?;
    ensure(rows.len() == 8, format!("{} issues stored", rows.len()))
}

/// CollabI14: an error inside the transaction leaves no rows behind.
fn failed_tx_rolls_back(t: &StoreTarget) -> Result<(), String> {
    let st = t.store(&fresh_id("rollback"));
    st.create().map_err(s)?;
    let r: Result<(), _> = st.write(|tx| {
        tx.put_issue(&issue("PROJ-1"))?;
        Err(WorkspaceError::InvalidState("boom".into()))
    });
    ensure(r.is_err(), "write should fail")?;
    ensure(
        st.reader().list_issues().map_err(s)?.is_empty(),
        "rolled-back row is visible",
    )?;
    // The write lock is free again.
    st.write(|tx| tx.put_issue(&issue("PROJ-2"))).map_err(s)
}

fn topics_stored(t: &StoreTarget) -> Result<(), String> {
    let st = t.store(&fresh_id("topics"));
    st.create().map_err(s)?;
    let member = |issue: &str| Member {
        issue: issue.into(),
        ..Default::default()
    };
    let mut topic = Topic {
        id: "t-1".into(),
        title: "together".into(),
        created_at: "2027-01-01T00:00:00Z".into(),
        branch: "topic/t-1".into(),
        members: vec![member("PROJ-2"), member("PROJ-1")],
        ..Default::default()
    };
    st.write(|tx| tx.put_topic(&topic)).map_err(s)?;
    topic.place = Some(Place {
        machine: "m".into(),
        machine_name: "build".into(),
        path: "/x".into(),
    });
    topic.members[0].returned = vec!["A/x".into()];
    topic.members[1].awaiting = Some(Awaiting {
        run_id: "r".into(),
        stage: "verify".into(),
        commit: "c".into(),
        at: "2027-01-01T00:00:00Z".into(),
    });
    let waits = IssueDependencies {
        issue: "PROJ-2".into(),
        on: vec!["PROJ-9".into(), "PROJ-1".into()],
    };
    st.write(|tx| {
        tx.put_topic(&topic)?;
        tx.put_issue_dependencies(&waits)
    })
    .map_err(s)?;
    let topics = st.reader().list_topics().map_err(s)?;
    ensure(topics == [topic], format!("{topics:?}"))?;
    let all = st.reader().list_issue_dependencies().map_err(s)?;
    ensure(all == [waits], format!("{all:?}"))
}

fn read_rejects_writes(t: &StoreTarget) -> Result<(), String> {
    let ws = fresh_id("readonly");
    t.store(&ws).create().map_err(s)?;
    let op = serde_json::to_value(storage::StoreOp::put_issue { issue: issue("X") }).unwrap();
    let (code, _) = raw(
        t,
        "POST",
        &format!("/v1/store/{ws}/read"),
        &t.token,
        Some(op),
    );
    ensure(code == 400, format!("expected 400, got {code}"))
}

/// CollabI18 (host side): a write must name the host's current version.
fn files_need_base(t: &StoreTarget) -> Result<(), String> {
    let st = t.store(&fresh_id("files"));
    st.create().map_err(s)?;
    let p = "artifacts/01RUN/doc-1.prd-writer.md";
    let a = st.put_file(p, b"one".to_vec(), None).map_err(s)?;
    let stale = st.put_file(p, b"two".to_vec(), None);
    ensure(
        matches!(&stale, Err(WorkspaceError::InvalidState(m)) if m.starts_with("sync-conflict:")),
        format!("new-file write over an existing file: {stale:?}"),
    )?;
    let b = st
        .put_file(p, b"two".to_vec(), Some(&a.sha256))
        .map_err(s)?;
    let again = st.put_file(p, b"three".to_vec(), Some(&a.sha256));
    ensure(
        matches!(&again, Err(WorkspaceError::InvalidState(m)) if m.starts_with("sync-conflict:")),
        format!("stale-base write: {again:?}"),
    )?;
    ensure(st.get_file(p).map_err(s)? == b"two", "content")?;
    let listed = st.list_files(a.seq).map_err(s)?;
    ensure(
        listed.len() == 1 && listed[0].sha256 == b.sha256,
        format!("since={} → {listed:?}", a.seq),
    )
}

fn only_state_files(t: &StoreTarget) -> Result<(), String> {
    let st = t.store(&fresh_id("paths"));
    st.create().map_err(s)?;
    for p in ["state.db", "cache/modules/x", "artifacts/../state.db"] {
        if st.put_file(p, b"x".to_vec(), None).is_ok() {
            return Err(format!("{p} accepted"));
        }
    }
    Ok(())
}
