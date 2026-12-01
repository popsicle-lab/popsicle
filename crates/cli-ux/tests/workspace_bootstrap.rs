//! Runtime workspace bootstrap (UI open, `popsicle init`); CLI commands never bootstrap implicitly.

use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use cli_ux::global_config::{open_project_or_bootstrap, workspace_needs_bootstrap};
use cli_ux::{bootstrap_workspace_at, WorkspaceDomain};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn env_lock() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("popsicle-bootstrap-{name}-{nanos}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn with_isolated_home<F: FnOnce()>(f: F) {
    let home = temp_dir("home");
    let prev_home = std::env::var("POPSICLE_HOME").ok();
    let prev_proj = std::env::var("POPSICLE_PROJECT").ok();
    std::env::set_var("POPSICLE_HOME", &home);
    std::env::remove_var("POPSICLE_PROJECT");
    f();
    if let Some(h) = prev_home {
        std::env::set_var("POPSICLE_HOME", h);
    } else {
        std::env::remove_var("POPSICLE_HOME");
    }
    if let Some(p) = prev_proj {
        std::env::set_var("POPSICLE_PROJECT", p);
    } else {
        std::env::remove_var("POPSICLE_PROJECT");
    }
    let _ = fs::remove_dir_all(home);
}

#[test]
fn workspace_needs_bootstrap_detects_missing_popsicle() {
    let _lock = env_lock();
    with_isolated_home(|| {
        let root = temp_dir("needs");
        assert!(workspace_needs_bootstrap(root.display().to_string().as_str()).unwrap());
        bootstrap_workspace_at(&root).expect("bootstrap");
        assert!(!workspace_needs_bootstrap(root.display().to_string().as_str()).unwrap());
        let _ = fs::remove_dir_all(root);
    });
}

/// CollabI9: after `init` the repository's `.popsicle/` holds only config;
/// state and the module cache live in the workspace state directory.
#[test]
fn bootstrap_leaves_only_config_in_the_repository() {
    let _lock = env_lock();
    with_isolated_home(|| {
        let root = temp_dir("layout");
        let outcome = bootstrap_workspace_at(&root).expect("bootstrap");
        assert!(outcome.created);
        let entries: Vec<String> = fs::read_dir(root.join(".popsicle"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["project.yaml".to_string()]);
        let id = storage::workspace_dir::read_workspace_id(&root).expect("workspace_id");
        let state = storage::workspace_dir::state_dir_for_id(&id).unwrap();
        assert!(state.join("state.db").is_file());
        assert!(state
            .join("cache/modules/intent-coder/module.yaml")
            .is_file());
        let _ = fs::remove_dir_all(root);
    });
}

#[test]
fn open_project_or_bootstrap_registers_new_directory() {
    let _lock = env_lock();
    with_isolated_home(|| {
        let root = temp_dir("ui-open");
        let entry = open_project_or_bootstrap(root.display().to_string().as_str(), Some("ui-test"))
            .expect("open");
        assert!(root.join(".popsicle").is_dir());
        assert_eq!(entry.name, "ui-test");
        assert!(entry.path.contains("popsicle-bootstrap-ui-open"));
        let _ = fs::remove_dir_all(root);
    });
}

#[test]
fn open_without_workspace_id_points_at_init() {
    let _lock = env_lock();
    with_isolated_home(|| {
        let root = temp_dir("cli-no-init");
        let path = root.display().to_string();
        let err = WorkspaceDomain::open_with(Some(path.as_str()))
            .err()
            .expect("an uninitialized directory is not a workspace");
        assert!(err.next_step.contains("popsicle init"), "{err:?}");
        assert!(
            !root.join(".popsicle").exists(),
            "nothing is created implicitly"
        );
        let _ = fs::remove_dir_all(root);
    });
}
