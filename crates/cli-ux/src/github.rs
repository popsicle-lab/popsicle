//! GitHub as popsicle sees it (PDR-025): through `gh` and the login it has.
//! popsicle keeps no credentials of its own.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;
use storage::WorkspaceError;

/// What popsicle needs of a hosting service.
pub trait Host {
    /// `owner/name`.
    fn repository(&self) -> &str;
    fn default_branch(&self) -> &str;
    /// Call the REST or GraphQL API; an empty answer is `null`.
    fn api(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, WorkspaceError>;
    /// Unpack one artifact of a workflow run into `dir`.
    fn download(&self, run_id: u64, artifact: &str, dir: &Path) -> Result<(), WorkspaceError>;
}

/// `gh`, run in a checkout of the repository.
pub struct GitHub {
    root: PathBuf,
    repository: String,
    default_branch: String,
}

fn problem(why: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::InvalidState(format!("github:{why}"))
}

fn gh(root: &Path, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>, WorkspaceError> {
    use std::io::Write as _;
    let mut child = Command::new("gh")
        .args(args)
        .current_dir(root)
        .env("GH_PROMPT_DISABLED", "1")
        .env("NO_COLOR", "1")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            problem(format!(
                "cannot run `gh` ({e}); install it and run `gh auth login`"
            ))
        })?;
    if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(bytes).map_err(problem)?;
    }
    let out = child.wait_with_output().map_err(problem)?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(problem(format!(
        "`gh {}` failed: {}",
        args[..args.len().min(4)].join(" "),
        said.trim().lines().next().unwrap_or("no reason given")
    )))
}

impl GitHub {
    pub fn open(root: &Path) -> Result<Self, WorkspaceError> {
        let args = ["repo", "view", "--json", "nameWithOwner,defaultBranchRef"];
        let v: Value = serde_json::from_slice(&gh(root, &args, None)?).map_err(problem)?;
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        Ok(Self {
            root: root.to_path_buf(),
            repository: text(&v["nameWithOwner"]),
            default_branch: text(&v["defaultBranchRef"]["name"]),
        })
    }
}

impl Host for GitHub {
    fn repository(&self) -> &str {
        &self.repository
    }

    fn default_branch(&self) -> &str {
        &self.default_branch
    }

    fn api(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, WorkspaceError> {
        let mut args = vec!["api", "-X", method, path];
        let input = body.map(|b| b.to_string().into_bytes());
        if input.is_some() {
            args.extend(["--input", "-"]);
        }
        let out = gh(&self.root, &args, input.as_deref())?;
        if out.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&out).map_err(problem)
    }

    fn download(&self, run_id: u64, artifact: &str, dir: &Path) -> Result<(), WorkspaceError> {
        let (id, dir) = (run_id.to_string(), dir.display().to_string());
        let args = ["run", "download", &id, "-n", artifact, "-D", &dir];
        gh(&self.root, &args, None).map(|_| ())
    }
}
