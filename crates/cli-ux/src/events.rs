//! `popsicle events`: facts seen for the first time (PDR-026).

use serde::{Deserialize, Serialize};

/// Something that holds now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub kind: String,
    /// The same as long as it is the same fact.
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub seq: u64,
    pub at: String,
    #[serde(flatten)]
    pub fact: Fact,
}

/// What was seen last time, and the events so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub events: Vec<Event>,
}

/// Note what holds now, of the kinds that were looked at.
pub fn observe(_ledger: &mut Ledger, _facts: &[Fact], _kinds: &[&str], _at: &str) {}
