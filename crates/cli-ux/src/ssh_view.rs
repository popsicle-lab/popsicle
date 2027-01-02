//! Machines looked at over SSH (PDR-037). Nothing is there yet: this is what
//! the acceptance is written against.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use storage::remote::sha256_hex;
use storage::ssh_machines::{Identity, SshMachine, SshMachines};
use storage::WorkspaceError;

use crate::snapshot::Answer;
use crate::CliError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Machines,
    Queue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub code: String,
    #[serde(default)]
    pub args: Value,
}

impl Problem {
    pub fn new(code: &str, args: Value) -> Self {
        Self {
            code: code.into(),
            args,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub at: i64,
    pub got: Result<Answer, Problem>,
}

pub fn short(identity: &Identity) -> String {
    sha256_hex(format!("{}:{}", identity.host, identity.machine_id).as_bytes())[..12].into()
}

pub fn add(
    _home: &Path,
    alias: &str,
    _reply: &Reply,
    _scope: &[String],
) -> Result<String, CliError> {
    Ok(alias.into())
}

pub fn remove(_home: &Path, _alias: &str) -> Result<(), CliError> {
    Ok(())
}

pub fn keep(
    _store: &SshMachines,
    _machine: &mut SshMachine,
    _reply: &Reply,
    _scope: &[String],
) -> Result<bool, WorkspaceError> {
    Ok(true)
}

pub fn confirm(
    _home: &Path,
    _alias: &str,
    _claimed: &str,
    _reply: &Reply,
    _scope: &[String],
) -> Result<(), CliError> {
    Ok(())
}

/// What was kept, as if it were always current.
pub fn machine_json(
    m: &SshMachine,
    _part: Part,
    _scope: &[String],
    _project: Option<&str>,
    _now: i64,
) -> Value {
    let snapshot: Value = serde_json::from_str(&m.snapshot).unwrap_or_default();
    json!({"current": true, "problem": null, "jobs": snapshot["jobs"]})
}
