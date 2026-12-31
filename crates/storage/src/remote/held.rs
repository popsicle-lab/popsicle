//! Answers of the host kept on this machine (PDR-029).

use std::path::PathBuf;

use serde_json::Value;

use crate::StoreOp;

/// Answers of one workspace's host, each with the data version it was given at.
pub struct HeldAnswers {
    #[allow(dead_code)]
    dir: PathBuf,
}

impl HeldAnswers {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The answer to `op`, if the host still has the data it was given from.
    pub fn get(&self, _op: &StoreOp, _version: u64) -> Option<Value> {
        None
    }

    pub fn put(&self, _op: &StoreOp, _version: u64, _answer: &Value) {}
}
