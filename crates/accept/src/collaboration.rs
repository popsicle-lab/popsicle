//! The team rules of `collaboration.intent`, against a host on this machine.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use api_spec::test_host::TestHost;
use cli_ux::{team, LocalWorkspace, Workspace};
use storage::remote::RemoteStore;
use storage::{Counter, IssueRow, StateRead, WorkspaceError, WorkspaceStore};

use crate::{Dir, Outcome, Rejected, SetUp};

#[derive(Debug, Clone)]
pub struct RemoteTx {
    pub failed_midway: bool,
    pub committed: bool,
    pub partial_rows_visible: bool,
}

#[derive(Debug, Clone)]
pub struct MachineBatch {
    pub machines: i64,
    pub requested: i64,
    pub succeeded: i64,
    pub distinct_numbers: bool,
}

#[derive(Debug, Clone)]
pub struct TeamCommand {
    pub server_reachable: bool,
    pub schema_matches: bool,
    pub ran: bool,
    pub wrote_local_state: bool,
}

#[derive(Debug, Clone)]
pub struct SyncedFile {
    pub local_edited: bool,
    pub remote_changed: bool,
    pub overwritten: bool,
    pub conflict_reported: bool,
}

const TOKEN: &str = "accept";

fn host() -> &'static TestHost {
    static HOST: OnceLock<TestHost> = OnceLock::new();
    HOST.get_or_init(|| TestHost::start(TOKEN))
}

/// A client of a workspace of its own.
pub(crate) fn remote(id: &str) -> RemoteStore {
    RemoteStore::new(&host().url, id, TOKEN).with_identity("m", None)
}

fn fresh_id() -> String {
    let path = cli_ux::test_support::unique_temp_path("ws");
    let name = path.file_name().expect("name").to_string_lossy();
    name.replace('_', "-")
}

fn issue(key: &str) -> IssueRow {
    IssueRow {
        key: key.into(),
        issue_type: "bug".into(),
        priority: "low".into(),
        status: "open".into(),
        title: "t".into(),
        product_id: "demo".into(),
        spec_id: "demo".into(),
        pipeline: None,
        description: String::new(),
        scope: vec![],
    }
}

pub fn write(t: &mut RemoteTx) -> Outcome {
    let id = fresh_id();
    let (mine, other) = (remote(&id), remote(&id));
    mine.create().set_up();
    let result = mine.write(|tx| {
        tx.put_issue(&issue("PROJ-1"))?;
        if t.failed_midway {
            return Err(WorkspaceError::Io("midway".into()));
        }
        Ok(())
    });
    if result.is_ok() {
        // Nothing failed, so there is nothing to roll back.
        return Err(Rejected);
    }
    t.partial_rows_visible = !other.reader().list_issues()?.is_empty();
    t.committed = t.partial_rows_visible;
    Ok(())
}

pub fn number(b: &mut MachineBatch) -> Outcome {
    let (machines, requested) = (u32::try_from(b.machines)?, u32::try_from(b.requested)?);
    if machines < 2 || requested == 0 {
        return Err(Rejected);
    }
    let id = fresh_id();
    remote(&id).create().set_up();
    let (machines, asked) = (machines.min(4), requested.min(12));
    let numbers: Vec<Result<u32, WorkspaceError>> = std::thread::scope(|s| {
        let all: Vec<_> = (0..asked)
            .map(|i| {
                let id = &id;
                s.spawn(move || {
                    let client = remote(id).with_identity(&(i % machines).to_string(), None);
                    client.write(|tx| tx.next_counter(Counter::Issue))
                })
            })
            .collect();
        all.into_iter().map(|h| h.join().expect("join")).collect()
    });
    let got: Vec<u32> = numbers.into_iter().collect::<Result<_, _>>()?;
    let distinct: std::collections::BTreeSet<_> = got.iter().collect();
    b.distinct_numbers = distinct.len() == got.len();
    b.succeeded = b.requested - i64::from(asked) + got.len() as i64;
    Ok(())
}

/// Answers every request as a host of another release would.
fn other_release() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("addr"));
    std::thread::spawn(move || {
        for stream in listener.incoming().take(8) {
            let Ok(mut stream) = stream else { return };
            let _ = stream.read(&mut [0; 4096]);
            let body =
                r#"{"workspace_id":"w","schema_version":"other","data_version":1,"server":"old"}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
        }
    });
    url
}

/// Create an issue in a checkout with such a host.
fn command(c: &mut TeamCommand, reachable: bool, same_schema: bool) -> Outcome {
    cli_ux::test_support::isolate_home();
    let dir = Dir::new("team");
    let root = dir.0.join("repo");
    std::fs::create_dir_all(root.join("products/demo")).expect("dir");
    cli_ux::test_support::write_project_yaml(&root, "");
    let ws = Workspace::at(root.clone()).set_up();
    let url = match (reachable, same_schema) {
        (false, _) => "http://127.0.0.1:9".to_string(),
        (true, false) => other_release(),
        (true, true) => {
            remote(&ws.workspace_id()).create().set_up();
            host().url.clone()
        }
    };
    {
        let _one_at_a_time = tokens_lock();
        storage::remote::config::save_token(&url, TOKEN).set_up();
    }
    std::fs::create_dir_all(&ws.state).expect("state");
    storage::remote::config::save_config(
        &ws.state,
        &storage::remote::config::TeamConfig {
            url,
            connected_at: "2027-01-01T00:00:00Z".into(),
        },
    )?;
    let made = LocalWorkspace::open_at(root)
        .and_then(|mut store| store.create_issue("bug", "t", "demo", None, "low", "", &[], &[]));
    c.wrote_local_state = ws.db_path().exists();
    if let Err(e) = &made {
        // Failing over something else later on is not a refusal: it went on.
        let why = if reachable {
            "team-schema:"
        } else {
            "team-unreachable:"
        };
        let refused = e.to_string().contains(why);
        if refused || (reachable && same_schema) {
            eprintln!("{e}");
            return Err(Rejected);
        }
    }
    c.ran = true;
    Ok(())
}

fn tokens_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// About reaching it: whether the versions match is the other rule.
pub fn reach(c: &mut TeamCommand) -> Outcome {
    command(c, c.server_reachable, true)
}

pub fn same_schema(c: &mut TeamCommand) -> Outcome {
    command(c, true, c.schema_matches)
}

/// Two machines that share one workspace, each with its state directory.
pub(crate) struct Two {
    _dir: Dir,
    pub a: Workspace,
    pub b: Workspace,
    id: String,
}

impl Two {
    pub(crate) fn new() -> Result<Self, Rejected> {
        let dir = Dir::new("two");
        let id = fresh_id();
        remote(&id).create().set_up();
        let machine = |name: &str| Workspace {
            root: dir.0.join(name),
            state: dir.0.join(name).join(&id),
        };
        let (a, b) = (machine("a"), machine("b"));
        for ws in [&a, &b] {
            std::fs::create_dir_all(&ws.state).expect("state");
        }
        Ok(Self {
            _dir: dir,
            a,
            b,
            id,
        })
    }

    /// What a command does before and after.
    pub(crate) fn sync(&self, ws: &Workspace) -> Result<(), WorkspaceError> {
        let remote = remote(&self.id);
        team::pull(ws, &remote)?;
        team::push(ws, &remote)
    }
}

pub(crate) fn put(ws: &Workspace, rel: &str, text: &str) -> PathBuf {
    let path = ws.state.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(&path, text).expect("write");
    path
}

fn text(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn sync(f: &mut SyncedFile) -> Outcome {
    const DOC: &str = "artifacts/01RUN/doc-1.prd.md";
    let two = Two::new().set_up();
    put(&two.a, DOC, "at first");
    two.sync(&two.a)?;
    two.sync(&two.b)?;
    let there = two.b.state.join(DOC);
    if f.local_edited {
        put(&two.b, DOC, "edited here, longer");
    }
    if f.remote_changed {
        put(&two.a, DOC, "edited there, longest");
        two.sync(&two.a)?;
    }
    let result = two.sync(&two.b);
    if result.is_ok() {
        let expected = match (f.local_edited, f.remote_changed) {
            (true, _) => "edited here, longer",
            (_, true) => "edited there, longest",
            _ => "at first",
        };
        // Anything else there, and it went on where it has to stop.
        if text(&there) == expected {
            return Err(Rejected);
        }
    }
    let theirs = PathBuf::from(format!("{}.theirs", there.display()));
    f.overwritten =
        text(&there) != "edited here, longer" || text(&theirs) != "edited there, longest";
    f.conflict_reported = result.is_err_and(|e| e.to_string().contains("sync-conflict"));
    Ok(())
}
