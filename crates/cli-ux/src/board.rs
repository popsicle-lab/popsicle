//! Where each issue is, in one word (PDR-031 Decision 14): the columns of the
//! board in the web UI. Decided here from what the inbox, topics and `next` go
//! by, so that the pages cannot say anything else.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use storage::{WorkspaceError, WorkspaceStore};

use crate::decisions::{self, Standing};
use crate::topics;
use crate::workspace::LocalWorkspace;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Column {
    Ready,
    UnderWay,
    Waiting,
    AwaitingJoint,
    NeedsPerson,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    pub column: Column,
    /// Issues that have to be done before this one can start.
    pub waits_for: Vec<String>,
}

/// Issues a person has something to do about: what the inbox lists, and every
/// issue an open question is about, not only the first one.
fn needing_a_person(store: &LocalWorkspace) -> Result<BTreeSet<String>, WorkspaceError> {
    let mut out: BTreeSet<String> = store.inbox()?.into_iter().map(|i| i.issue_key).collect();
    for d in decisions::list(&store.workspace)? {
        if d.standing == Standing::Asked || decisions::is_due(store, &d) {
            out.extend(d.issues);
        }
    }
    Ok(out)
}

/// `cli-ux/topic#PlaceIssue`: the place of every issue, by its key; of several
/// columns that fit, the first one counts.
pub fn place(store: &LocalWorkspace) -> Result<BTreeMap<String, Place>, WorkspaceError> {
    let person = needing_a_person(store)?;
    let topics = topics::list(store)?;
    let depending: BTreeSet<String> = store
        .read(|db| db.list_issue_dependencies())?
        .into_iter()
        .filter(|d| !d.on.is_empty())
        .map(|d| d.issue)
        .collect();
    let mut out = BTreeMap::new();
    for issue in store.list_issues()? {
        let key = issue.key;
        let open = issue.status != "done";
        let awaiting = || -> Result<bool, WorkspaceError> {
            let mut members = topics
                .iter()
                .filter(|t| !t.closed)
                .filter_map(|t| t.member(&key));
            members.try_fold(false, |found, m| {
                Ok(found || matches!(&m.awaiting, Some(a) if store.run_is_open(&a.run_id)?))
            })
        };
        let started = open && store.active_run_id(&key)?.is_some();
        let waits_for = if open && !started && depending.contains(&key) {
            topics::unmet(store, &key)?
        } else {
            Vec::new()
        };
        let column = if !open {
            Column::Done
        } else if person.contains(&key) {
            Column::NeedsPerson
        } else if awaiting()? {
            Column::AwaitingJoint
        } else if started {
            Column::UnderWay
        } else if !waits_for.is_empty() {
            Column::Waiting
        } else {
            Column::Ready
        };
        let waits_for = waits_for.into_iter().map(|u| u.issue).collect();
        out.insert(key, Place { column, waits_for });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use storage::ClaimRow;

    /// `cli-ux/topic#PlaceIssue/joint`: waiting for the others is not something
    /// to do, also when the claim on the stage has run out meanwhile.
    #[test]
    fn a_member_that_waits_for_the_others_is_not_in_the_inbox() {
        let base = crate::test_support::unique_temp_path("board");
        let root = base.join("repo");
        for d in ["products/demo", ".popsicle/pipelines"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        crate::test_support::write_project_yaml(&root, "checks:\n  accept: {run: \"true\"}\n");
        std::fs::write(
            root.join(".popsicle/pipelines/one.pipeline.yaml"),
            "name: one\ndescription: d\nstages:\n  - {name: verify, description: d, gate: [check: accept]}\n",
        )
        .unwrap();
        let git = "git init -q -b main && git add -A && git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm c";
        let done = std::process::Command::new("sh")
            .args(["-c", git])
            .current_dir(&root)
            .status();
        assert!(done.unwrap().success());
        let mut store = LocalWorkspace::open_at(root).unwrap();
        let mut issue = || {
            let pipeline = Some("one");
            let made =
                store.create_issue("technical", "t", "demo", pipeline, "medium", "", &[], &[]);
            made.unwrap().key
        };
        let (key, other) = (issue(), issue());
        topics::create(&mut store, "t", "", &[key.clone(), other]).unwrap();
        let (run, place) = topics::start(&mut store, &key, "", None).unwrap();
        let session = store.start_session("gone").unwrap();
        let expired = ClaimRow {
            id: "C1".into(),
            run_id: run.run_id.clone(),
            stage: "verify".into(),
            session_id: session.id,
            claimed_at: "2026-01-01T00:00:00Z".into(),
            expires_at: "2026-01-01T00:30:00Z".into(),
            released_at: None,
        };
        store.write(|tx| tx.insert_claim(&expired)).unwrap();
        let kinds = |s: &LocalWorkspace| -> Vec<String> {
            let items = s.inbox().unwrap();
            items.into_iter().map(|i| i.kind).collect()
        };
        assert_eq!(kinds(&store), ["claim_expired"]);

        let mut there = LocalWorkspace::open_at(place.unwrap().path).unwrap();
        assert!(there.complete_stage("verify", &run.run_id, false).is_err());
        assert!(kinds(&store).is_empty());
        assert_eq!(
            super::place(&store).unwrap()[&key].column,
            Column::AwaitingJoint
        );
        let _ = std::fs::remove_dir_all(base);
    }
}
