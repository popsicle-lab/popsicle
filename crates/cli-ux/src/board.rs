//! Where each issue is, in one word (PDR-031 Decision 14): the columns of the
//! board in the web UI. Decided here from what the inbox, topics and `next` go
//! by, so that the pages cannot say anything else.

use std::collections::BTreeMap;

use serde::Serialize;
use storage::{WorkspaceError, WorkspaceStore};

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

/// `cli-ux/topic#PlaceIssue`: the column of every issue, by its key.
pub fn place(store: &LocalWorkspace) -> Result<BTreeMap<String, Column>, WorkspaceError> {
    let issues = store.list_issues()?;
    let column = |status: &str| match status {
        "done" => Column::Done,
        "in_progress" => Column::UnderWay,
        _ => Column::Ready,
    };
    Ok(issues
        .into_iter()
        .map(|i| (i.key, column(&i.status)))
        .collect())
}
