//! Test helpers: a per-process `POPSICLE_HOME` and checkouts with a
//! `workspace_id`, so tests never touch `~/.popsicle` (ADR-034).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Once;

/// Point `POPSICLE_HOME` at a per-process temp dir (once per process).
pub fn isolate_home() -> PathBuf {
    static HOME: Once = Once::new();
    let home = std::env::temp_dir().join(format!("popsicle-test-home-{}", std::process::id()));
    HOME.call_once(|| std::env::set_var("POPSICLE_HOME", &home));
    home
}

/// Give `root` a `.popsicle/project.yaml` with a fresh `workspace_id` unless it
/// already has one; keeps any other content already in the file.
pub fn ensure_checkout(root: &Path) {
    isolate_home();
    let path = root.join(".popsicle/project.yaml");
    std::fs::create_dir_all(root.join(".popsicle")).unwrap();
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    if existing.lines().any(|l| l.starts_with("workspace_id:")) {
        return;
    }
    std::fs::write(&path, format!("workspace_id: {}\n{existing}", unique_id())).unwrap();
}

/// A new empty checkout directory.
pub fn new_checkout(label: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("popsicle-test-{label}-{}", unique_id()));
    std::fs::create_dir_all(&root).unwrap();
    ensure_checkout(&root);
    root
}

/// `<temp>/popsicle-<label>-<unique id>`, not created. The id includes a
/// per-process sequence number: the system clock on macOS only has microsecond
/// resolution, so a timestamp alone repeats across tests running in parallel.
pub fn unique_temp_path(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("popsicle-{label}-{}", unique_id()))
}

fn unique_id() -> String {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!(
        "t{}-{nanos}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    )
}

/// `root` (for example the repository itself) paired with a fresh temp state
/// directory, for tests that read repo files without touching its real state.
pub fn workspace_with_temp_state(root: PathBuf) -> crate::Workspace {
    isolate_home();
    let state = storage::workspace_dir::state_dir_for_id(&unique_id()).unwrap();
    crate::Workspace { root, state }
}

/// Overwrite `root/.popsicle/project.yaml` with `content`, keeping its
/// `workspace_id` (creating one when there is none).
pub fn write_project_yaml(root: &Path, content: &str) {
    ensure_checkout(root);
    let path = root.join(".popsicle/project.yaml");
    let id_line = std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .find(|l| l.starts_with("workspace_id:"))
        .unwrap()
        .to_string();
    std::fs::write(&path, format!("{id_line}\n{content}")).unwrap();
}

/// Make `root` (created if needed) a checkout with a fresh `workspace_id`.
pub fn new_checkout_at(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    ensure_checkout(root);
}
