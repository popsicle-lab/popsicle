//! A throwaway checkout whose state directory lives under a per-process
//! `POPSICLE_HOME`, so tests never touch `~/.popsicle`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;

pub fn checkout(label: &str) -> PathBuf {
    static HOME: Once = Once::new();
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let base = std::env::temp_dir().join(format!("telemetry-test-{}", std::process::id()));
    HOME.call_once(|| std::env::set_var("POPSICLE_HOME", base.join("home")));
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let root = base.join(format!("{label}-{n}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join(".popsicle")).unwrap();
    std::fs::write(
        root.join(".popsicle/project.yaml"),
        format!("workspace_id: test-{label}-{n}-{}\n", std::process::id()),
    )
    .unwrap();
    let state = storage::workspace_dir::state_dir(&root).unwrap();
    std::fs::create_dir_all(&state).unwrap();
    storage::SqliteStateDb::open(&state.join("state.db")).unwrap();
    root
}
