//! What a bounded search and a replay found (PDR-026): evidence of its own
//! kind, never added to the clauses an acceptance verified.

use serde::{Deserialize, Serialize};

/// Searches and replays a check reported.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traces {
    pub explorations: u32,
}
