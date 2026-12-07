//! Scratch directories for unit tests.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// `<temp>/storage-<label>-<pid>-<nanos>-<seq>`, created. The sequence number
/// keeps parallel tests apart: the system clock on macOS only has microsecond
/// resolution, so the timestamp alone repeats.
pub(crate) fn unique_dir(label: &str) -> PathBuf {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock is after the Unix epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "storage-{label}-{}-{nanos}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("create a scratch directory under the temp dir");
    dir
}
