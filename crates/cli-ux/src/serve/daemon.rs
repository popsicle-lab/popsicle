//! `$POPSICLE_HOME/daemon.json`: where the local daemon listens and its token
//! (ADR-040 Decision 2). Readable by the current user only.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonInfo {
    pub url: String,
    pub token: String,
    pub pid: u32,
    pub started_at: String,
    #[serde(default)]
    pub project: Option<String>,
}

pub fn path() -> Option<PathBuf> {
    crate::global_config::global_home()
        .ok()
        .map(|h| h.join("daemon.json"))
}

pub fn read() -> Option<DaemonInfo> {
    serde_json::from_str(&std::fs::read_to_string(path()?).ok()?).ok()
}

pub fn write(info: &DaemonInfo) -> std::io::Result<()> {
    use std::io::Write;
    let path = path().ok_or_else(|| std::io::Error::other("no POPSICLE_HOME"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&path)?;
    f.write_all(serde_json::to_string_pretty(info)?.as_bytes())
}

/// Remove `daemon.json` if it still describes the daemon with `pid`.
pub fn remove_if_ours(pid: u32) {
    if read().is_some_and(|i| i.pid == pid) {
        if let Some(p) = path() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// The recorded daemon answers with its token.
pub fn alive(info: &DaemonInfo) -> bool {
    reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .ok()
        .and_then(|c| {
            c.get(format!("{}/v1/capabilities", info.url))
                .bearer_auth(&info.token)
                .send()
                .ok()
        })
        .is_some_and(|r| r.status().is_success())
}
