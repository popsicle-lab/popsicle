//! Topics: issues delivered together, and which issue waits for which
//! (PDR-030). Rows of the state db, and the wire form of a team host.

use serde::{Deserialize, Serialize};

/// The machine and directory a topic is worked on in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub machine: String,
    pub machine_name: String,
    pub path: String,
}

/// A member's run that has done its part and waits for joint acceptance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Awaiting {
    pub run_id: String,
    pub stage: String,
    pub commit: String,
    pub at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub issue: String,
    /// Verified on its own first, for risky changes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alone: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awaiting: Option<Awaiting>,
    /// Why the last joint acceptance sent it back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub returned: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Topic {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub created_at: String,
    #[serde(default)]
    pub closed: bool,
    pub members: Vec<Member>,
    pub branch: String,
    /// Commit the branch started from; empty until the first member starts.
    #[serde(default)]
    pub base_sha: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

impl Topic {
    pub fn member(&self, issue: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.issue == issue)
    }

    pub fn member_mut(&mut self, issue: &str) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.issue == issue)
    }
}

/// The issues one has to wait for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueDependencies {
    pub issue: String,
    pub on: Vec<String>,
}
