//! `popsicle machine snapshot` (PDR-037): what this machine says of itself to
//! someone who looks at it over SSH.
//!
//! One question on stdin, one answer on stdout. The answer is read from the
//! registry without writing anything, speaks of this machine only, and gives
//! details only for the projects the question names. Both ends use these types,
//! so nothing else travels.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use storage::queue::JobState;

/// Raised when an older reader would misunderstand an answer.
pub const PROTOCOL: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub protocol: u32,
    /// The projects the reader has; of others it learns only how many jobs.
    #[serde(default)]
    pub workspaces: Vec<String>,
}

/// Why there is no machine in an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoAnswer {
    /// The two ends speak different protocols.
    Protocol,
    NotRegistered,
    /// The registry belongs to another version of popsicle than the one asked.
    OtherFormat,
    Unreadable,
}

/// Times are Unix seconds of the machine that answers, sizes bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub protocol: u32,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<NoAnswer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<Seen>,
    #[serde(default)]
    pub jobs: Vec<SeenJob>,
    /// Finished jobs of the reader's projects that are not listed.
    #[serde(default)]
    pub more: usize,
    /// Open jobs of other projects.
    #[serde(default)]
    pub others: Others,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub host: String,
    pub id: String,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub cpus: Option<u32>,
    pub memory_total: Option<u64>,
    pub memory_available: Option<u64>,
    /// Of the volume with popsicle's own files. Where projects work is not known.
    pub disk_total: Option<u64>,
    pub disk_available: Option<u64>,
    pub slots: u32,
    pub slots_used: u32,
    pub acceptance: String,
    pub acceptance_reason: Option<String>,
    /// The reader's projects that may use the machine.
    #[serde(default)]
    pub linked: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Others {
    pub queued: usize,
    pub running: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenJob {
    pub id: String,
    pub workspace_id: String,
    pub project: String,
    pub issue_key: String,
    pub stage: String,
    pub check: String,
    /// Its first ten characters.
    pub commit: String,
    pub state: JobState,
    pub outcome: Option<storage::queue::Outcome>,
    pub submitted_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    /// How long it waited, or has been waiting.
    pub queued_secs: i64,
    pub run_secs: Option<i64>,
    pub attempt: Option<u32>,
    /// Noted as running, but its process is not there any more.
    #[serde(default)]
    pub process_gone: bool,
    #[serde(default)]
    pub waits: Vec<SeenWait>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenWait {
    pub message: String,
    pub reasons: Vec<SeenReason>,
    /// Waiting does not help.
    pub lasting: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenReason {
    pub code: String,
    pub args: Value,
}

/// `cli-ux/ssh-view#AnswerSnapshot`: not there yet.
pub fn answer(_home: &Path, _question: &Question) -> Answer {
    Answer {
        protocol: PROTOCOL,
        version: env!("CARGO_PKG_VERSION").into(),
        problem: None,
        machine: None,
        jobs: Vec::new(),
        more: 0,
        others: Others::default(),
    }
}
