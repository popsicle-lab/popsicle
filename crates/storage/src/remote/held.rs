//! Answers of the host kept on this machine (PDR-029).
//!
//! An answer is kept with the host's data version from *before* it was asked
//! for, so it may be newer than its label but never older: whoever finds the
//! host still at that version gets what the host would say.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::sha256_hex;
use crate::StoreOp;

/// Answers of one workspace's host: `<dir>/<data version>/<op>-<hash>.json`.
pub struct HeldAnswers {
    dir: PathBuf,
}

/// Names an answer. Those that depend on the time of asking are not kept.
pub(super) fn key(op: &StoreOp) -> Option<String> {
    if op.is_write()
        || matches!(
            op,
            StoreOp::live_claim { .. }
                | StoreOp::expired_claim { .. }
                | StoreOp::live_claims { .. }
        )
    {
        return None;
    }
    let text = serde_json::to_string(op).ok()?;
    Some(format!(
        "{}-{}",
        op.name(),
        &sha256_hex(text.as_bytes())[..16]
    ))
}

impl HeldAnswers {
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn of(&self, version: u64) -> PathBuf {
        self.dir.join(version.to_string())
    }

    /// The answer to `op`, if the host still has the data it was given from.
    pub fn get(&self, op: &StoreOp, version: u64) -> Option<Value> {
        let file = self.of(version).join(format!("{}.json", key(op)?));
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()
    }

    /// Keep an answer. Not being able to only costs a request later.
    pub fn put(&self, op: &StoreOp, version: u64, answer: &Value) {
        let Some(key) = key(op) else { return };
        let dir = self.of(version);
        if !dir.is_dir() {
            if std::fs::create_dir_all(&dir).is_err() {
                return;
            }
            self.drop_before(version);
        }
        let _ = write_whole(&dir.join(format!("{key}.json")), &answer.to_string());
    }

    /// Versions only grow, so nobody asks for the earlier ones again.
    fn drop_before(&self, version: u64) {
        for old in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let number = old.file_name().to_string_lossy().parse::<u64>();
            if number.is_ok_and(|n| n < version) {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
    }
}

/// Readers see the old content or the new one.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "{}-{}.tmp",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_answer_serves_its_version_only() {
        let dir = crate::test_dirs::unique_dir("held");
        let held = HeldAnswers::at(dir.clone());
        let (list, one) = (
            StoreOp::list_issues {},
            StoreOp::get_issue {
                key: "PROJ-1".into(),
            },
        );
        held.put(&list, 4, &json!(["then"]));
        assert_eq!(held.get(&list, 4), Some(json!(["then"])));
        assert_eq!(held.get(&list, 5), None);
        assert_eq!(held.get(&list, 3), None);
        assert_eq!(held.get(&one, 4), None);

        held.put(&one, 5, &json!(null));
        assert_eq!(held.get(&one, 5), Some(json!(null)));
        assert_eq!(held.get(&list, 4), None, "earlier versions are dropped");

        let now = StoreOp::live_claims { now: "n".into() };
        held.put(&now, 5, &json!([]));
        assert_eq!(held.get(&now, 5), None, "it depends on when one asks");
        let _ = std::fs::remove_dir_all(dir);
    }
}
