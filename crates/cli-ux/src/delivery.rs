//! Where a delivery is, and what comes next (PDR-032). One judgement for
//! `next`, `wrapup`, topics and the pages.
//!
//! What GitHub says is asked by `wrapup` and `topic show` and kept on this
//! machine; `next` answers at once and goes by the last answer, as long as it
//! is about the branch as it is now. Nothing here pushes, opens or merges.

use serde::Serialize;

use crate::reason::Reason;
use crate::wrapup::Seen;

/// In the order a delivery goes through them; the first that fits is where it
/// is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Unfinished,
    /// What the next step depends on could not be found out.
    Unknown,
    Committing,
    Verifying,
    Reverifying,
    Pushing,
    Opening,
    Checking,
    Reviewing,
    Merging,
    Deciding,
    Closing,
    Delivered,
}

/// What the joint acceptance of a topic says about the commit it is at now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Joint {
    /// A single issue: its own stages verified it.
    #[default]
    NotNeeded,
    Applies {
        commit: String,
    },
    Never,
    /// Verified, but not what is there now.
    Before {
        commit: String,
        status: String,
        /// Commits since, when they can be counted.
        commits: Option<u64>,
        why: Vec<Reason>,
    },
    /// This very commit failed.
    Failed {
        commit: String,
        detail: String,
    },
}

/// `cli-ux/coordination#PlaceDelivery`.
pub fn phase(_seen: &Seen) -> Phase {
    Phase::Unfinished
}
