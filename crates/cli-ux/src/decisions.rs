//! Questions a person has to answer, and what was decided (PDR-026).
//!
//! A question holds up the issues it is about until it is decided; being
//! shelved is not being decided. popsicle cannot tell who really answered. It
//! records who is said to have, and marks an answer that came from the session
//! that asked.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use storage::time::now_rfc3339;
use storage::{WorkspaceError, WorkspaceStore};

use crate::records::{locked, read, write};
use crate::workspace::{LocalWorkspace, Workspace};

const DECISIONS_REL: &str = "artifacts/_decisions";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Asked,
    Shelved,
    Decided,
}

/// A question with what is known around it.
#[derive(Debug, Clone, Default)]
pub struct Question {
    pub question: String,
    pub context: String,
    pub options: Vec<String>,
    pub issues: Vec<String>,
    pub not_blocking: bool,
    pub supersedes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shelved {
    pub at: String,
    pub reason: String,
    /// When to ask again, in words.
    pub until: String,
    /// When this issue is closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_issue: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub id: String,
    pub question: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub context: String,
    pub options: Vec<String>,
    pub issues: Vec<String>,
    pub blocking: bool,
    pub asked_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    pub standing: Standing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shelved: Option<Shelved>,
    /// Which option, from 1.
    #[serde(default)]
    pub choice: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub decided_by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_at: Option<String>,
    /// The session that asked also answered.
    #[serde(default)]
    pub self_answered: bool,
    /// The decision this one is to replace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
}

fn refuse<T>(why: impl std::fmt::Display) -> Result<T, WorkspaceError> {
    Err(WorkspaceError::InvalidState(format!("decision:{why}")))
}

fn path(ws: &Workspace, id: &str) -> Result<PathBuf, WorkspaceError> {
    if !crate::packs::is_plain_name(id) {
        return Err(WorkspaceError::NotFound(format!("decision {id}")));
    }
    Ok(ws.state.join(DECISIONS_REL).join(format!("{id}.json")))
}

pub fn get(ws: &Workspace, id: &str) -> Result<Decision, WorkspaceError> {
    read(&path(ws, id)?)?.ok_or_else(|| WorkspaceError::NotFound(format!("decision {id}")))
}

/// Every question, oldest first.
pub fn list(ws: &Workspace) -> Result<Vec<Decision>, WorkspaceError> {
    let mut out: Vec<Decision> = Vec::new();
    let dir = std::fs::read_dir(ws.state.join(DECISIONS_REL));
    for file in dir.into_iter().flatten().flatten() {
        if file.path().extension().is_some_and(|e| e == "json") {
            out.extend(read::<Decision>(&file.path())?);
        }
    }
    out.sort_by(|a, b| (&a.asked_at, &a.id).cmp(&(&b.asked_at, &b.id)));
    Ok(out)
}

fn change(
    ws: &Workspace,
    id: &str,
    f: impl FnOnce(&mut Decision) -> Result<(), WorkspaceError>,
) -> Result<Decision, WorkspaceError> {
    locked(ws, || {
        let mut d = get(ws, id)?;
        f(&mut d)?;
        write(&path(ws, id)?, &d)?;
        Ok(d)
    })
}

pub fn ask(
    store: &LocalWorkspace,
    q: &Question,
    session: Option<&str>,
) -> Result<Decision, WorkspaceError> {
    let ws = &store.workspace;
    if q.question.trim().is_empty() {
        return refuse("there is no question");
    }
    for issue in &q.issues {
        if store.get_issue(issue)?.status == "done" {
            return refuse(format!("{issue} is closed already"));
        }
    }
    if let Some(old) = &q.supersedes {
        if get(ws, old)?.standing != Standing::Decided {
            return refuse(format!("{old} is not decided yet; answer it instead"));
        }
    }
    let unique = ulid::Ulid::generate().to_string().to_lowercase();
    let d = Decision {
        id: format!("d-{}", &unique[unique.len() - 6..]),
        question: q.question.trim().into(),
        context: q.context.trim().into(),
        options: q.options.iter().map(|o| o.trim().to_string()).collect(),
        issues: q.issues.clone(),
        blocking: !q.not_blocking,
        asked_at: now_rfc3339(),
        asked_by: session.map(str::to_string),
        standing: Standing::Asked,
        shelved: None,
        choice: None,
        decided_by: String::new(),
        reason: String::new(),
        decided_at: None,
        self_answered: false,
        supersedes: q.supersedes.clone(),
    };
    locked(ws, || write(&path(ws, &d.id)?, &d))?;
    Ok(d)
}

/// `cli-ux/coordination#AnswerDecision`. `option` counts from 1.
pub fn answer(
    store: &LocalWorkspace,
    id: &str,
    option: u32,
    by: &str,
    reason: &str,
    session: Option<&str>,
) -> Result<Decision, WorkspaceError> {
    decide(store, id, by, reason, session, |d| {
        if option == 0 || option as usize > d.options.len() {
            return refuse(format!("{id} has the options 1 to {}", d.options.len()));
        }
        Ok(option)
    })
}

/// Decide for something that was not among the options.
pub fn answer_otherwise(
    store: &LocalWorkspace,
    id: &str,
    text: &str,
    by: &str,
    reason: &str,
    session: Option<&str>,
) -> Result<Decision, WorkspaceError> {
    decide(store, id, by, reason, session, |d| {
        if text.trim().is_empty() {
            return refuse("the answer is empty");
        }
        d.options.push(text.trim().into());
        Ok(d.options.len() as u32)
    })
}

fn decide(
    store: &LocalWorkspace,
    id: &str,
    by: &str,
    reason: &str,
    session: Option<&str>,
    choose: impl FnOnce(&mut Decision) -> Result<u32, WorkspaceError>,
) -> Result<Decision, WorkspaceError> {
    change(&store.workspace, id, |d| {
        if d.standing == Standing::Decided {
            return refuse(format!(
                "{id} is decided; ask again with `--supersedes {id}` to change it"
            ));
        }
        if by.trim().is_empty() {
            return refuse("say who decided");
        }
        d.choice = Some(choose(d)?);
        d.standing = Standing::Decided;
        d.decided_by = by.trim().into();
        d.reason = reason.trim().into();
        d.decided_at = Some(now_rfc3339());
        d.self_answered = session.is_some() && d.asked_by.as_deref() == session;
        Ok(())
    })
}

/// `cli-ux/coordination#ShelveDecision`. `until`: when to ask again, in
/// words; `until_issue`: when it is closed.
pub fn shelve(
    store: &LocalWorkspace,
    id: &str,
    reason: &str,
    until: &str,
    until_issue: Option<&str>,
) -> Result<Decision, WorkspaceError> {
    let until = match (until.trim(), until_issue) {
        ("", Some(issue)) => format!("{issue} is closed"),
        (words, _) => words.to_string(),
    };
    if let Some(issue) = until_issue {
        store.get_issue(issue)?;
    }
    change(&store.workspace, id, |d| {
        if d.standing != Standing::Asked {
            return refuse(format!("{id} is not open"));
        }
        if reason.trim().is_empty() || until.is_empty() {
            return refuse("say why it is put off, and when to come back to it");
        }
        d.standing = Standing::Shelved;
        d.shelved = Some(Shelved {
            at: now_rfc3339(),
            reason: reason.trim().into(),
            until,
            until_issue: until_issue.map(str::to_string),
        });
        Ok(())
    })
}

/// Put a shelved question again.
pub fn resume(store: &LocalWorkspace, id: &str) -> Result<Decision, WorkspaceError> {
    change(&store.workspace, id, |d| {
        if d.standing != Standing::Shelved {
            return refuse(format!("{id} is not shelved"));
        }
        d.standing = Standing::Asked;
        Ok(())
    })
}

/// A shelved question whose issue is closed: time to ask again.
pub fn is_due(store: &LocalWorkspace, d: &Decision) -> bool {
    let until = d.shelved.as_ref().and_then(|s| s.until_issue.as_deref());
    d.standing == Standing::Shelved
        && until.is_some_and(|i| store.get_issue(i).is_ok_and(|i| i.status == "done"))
}

/// Undecided questions that hold up `issue`.
///
/// `cli-ux/coordination#WorkOnIssue`.
pub fn holding_up(ws: &Workspace, issue: &str) -> Result<Vec<Decision>, WorkspaceError> {
    let mut all = list(ws)?;
    all.retain(|d| {
        d.blocking && d.standing != Standing::Decided && d.issues.iter().any(|i| i == issue)
    });
    Ok(all)
}

pub fn describe(open: &[Decision]) -> String {
    let one = |d: &Decision| {
        let state = match &d.shelved {
            Some(s) if d.standing == Standing::Shelved => format!(" (shelved until {})", s.until),
            _ => String::new(),
        };
        format!("{} {}{state}", d.id, d.question)
    };
    open.iter().map(one).collect::<Vec<_>>().join("; ")
}

/// Refuse to go on with an issue that waits for a decision.
pub(crate) fn require_decided(ws: &Workspace, issue: &str) -> Result<(), WorkspaceError> {
    let open = holding_up(ws, issue)?;
    if open.is_empty() {
        return Ok(());
    }
    refuse(format!("{issue} waits for a decision: {}", describe(&open)))
}
