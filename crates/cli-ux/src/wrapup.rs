//! `popsicle wrapup`: is a delivery really finished (PDR-026).

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Good,
    Bad,
    /// It could not be found out, which is not good.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    pub what: String,
    pub answer: Answer,
    pub detail: String,
}

/// A review as the hosting service has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Review {
    /// Login the service authenticated; empty when it names none.
    pub by: String,
    pub approves: bool,
    pub commit: String,
}

/// The pull request of a delivery.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pull {
    pub url: String,
    pub merged: bool,
    pub head: String,
    /// Logins of its author and of its commits' authors.
    pub authors: Vec<String>,
    pub reviews: Vec<Review>,
}

/// Everything looked at; `None`: it could not be found out.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub open_stages: Option<Vec<String>>,
    pub uncommitted: Option<bool>,
    pub unpushed: Option<u64>,
    /// `Some(None)`: there is no pull request.
    pub pull: Option<Option<Pull>>,
    pub may_merge: Option<bool>,
    pub undecided: Option<Vec<String>>,
    pub review_required: bool,
}

/// Why the pull request has no independent review of its head.
pub fn unreviewed(_pull: &Pull) -> Option<String> {
    Some("not there yet".into())
}

pub fn items(_seen: &Seen) -> Vec<Item> {
    vec![Item {
        what: "all".into(),
        answer: Answer::Unknown,
        detail: "not there yet".into(),
    }]
}
