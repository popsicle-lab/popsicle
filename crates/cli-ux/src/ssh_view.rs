//! Machines looked at over SSH (PDR-037): the user registers an alias of their
//! SSH configuration once; `machine list`, `queue list` and the web page then
//! show that machine beside this one.
//!
//! It is a view. What another machine says is kept in a file of its own
//! ([`storage::ssh_machines`]), never in the registry, so it takes no part in
//! scheduling or in gates. Each look is one `ssh` that runs one fixed, read-only
//! command and ends.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use storage::queue::JobState;
use storage::remote::sha256_hex;
use storage::ssh_machines::{Identity, SshMachine, SshMachines};
use storage::time::rfc3339;
use storage::workspace_dir::is_valid_workspace_id;
use storage::WorkspaceError;

use crate::snapshot::{Answer, NoAnswer, Question, Seen, SeenJob, PROTOCOL};
use crate::workspace::ws_err;
use crate::{CliError, CommandResponse};

/// What is run over there. Installers put popsicle in `~/.local/bin`, which a
/// shell that is not interactive often does not know.
const REMOTE_COMMAND: &str = "sh -c 'PATH=\"$PATH:$HOME/.local/bin\"; export PATH; exec popsicle machine snapshot --format json'";
/// How long one look may take, in seconds.
const LIMIT_VAR: &str = "POPSICLE_SSH_TIMEOUT";
const LIMIT_SECS: u64 = 8;
const MOST_ANSWER_BYTES: u64 = 4 * 1024 * 1024;
const MOST_ERROR_BYTES: u64 = 16 * 1024;
/// What was seen this recently is not asked for again: `machine list` and
/// `queue list` in a row, or two open pages.
const RECENT_MS: i64 = 3_000;
/// Nothing heard for this long is out of date, whatever the reason.
const CURRENT_MS: i64 = storage::machines::CONTACT_TTL_SECS * 1000;
const MAX_ALIAS: usize = 64;

/// What a list does about the machines looked at over SSH.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ssh {
    /// Look now.
    Look,
    /// Show what was seen last.
    Cached,
    /// This machine only.
    Leave,
}

impl Ssh {
    /// The `ssh` parameter of the HTTP API; absent is `Cached`: a page does not
    /// wait for other machines.
    pub fn of_query(value: Option<&str>) -> Option<Self> {
        match value {
            None | Some("cached") => Some(Self::Cached),
            Some("look") => Some(Self::Look),
            Some("none") => Some(Self::Leave),
            Some(_) => None,
        }
    }

    pub fn query(self) -> &'static str {
        match self {
            Self::Look => "look",
            Self::Cached => "cached",
            Self::Leave => "none",
        }
    }

    /// `--local` and `--cached` of the lists.
    pub fn of_flags(args: &[String]) -> Result<Self, String> {
        let has = |flag: &str| args.iter().any(|a| a == flag);
        match (has("--local"), has("--cached")) {
            (true, true) => Err("give either --local or --cached".into()),
            (true, _) => Ok(Self::Leave),
            (_, true) => Ok(Self::Cached),
            _ => Ok(Self::Look),
        }
    }
}

/// Which list the machines are added to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Machines,
    Queue,
}

/// Why there is nothing new from a machine: a code with its arguments, which
/// the web UI words itself. What `ssh` printed is not kept: it names files and
/// accounts.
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

    fn plain(code: &str) -> Self {
        Self::new(code, json!({}))
    }

    /// `(what is the matter, what to do about it)`.
    pub fn words(&self, alias: &str) -> (String, String) {
        let arg = |k: &str| match &self.args[k] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let again = format!("when `ssh {alias}` works in a terminal, look again");
        match self.code.as_str() {
            "timeout" => (
                format!("{alias} did not answer within {} seconds", arg("secs")),
                again,
            ),
            "unknown_host" => (
                format!("ssh finds no address for {alias}"),
                "check the alias in your SSH configuration, and the network".into(),
            ),
            "refused" => (format!("{alias} refused the connection"), again),
            "unreachable" => (format!("there is no network route to {alias}"), again),
            "disconnected" => (
                format!("the connection to {alias} ended before it answered"),
                again,
            ),
            "auth_failed" => (
                format!("{alias} did not accept the login"),
                format!("make `ssh {alias}` work without a question, for example with ssh-agent"),
            ),
            "host_key_unknown" => (
                format!("the host key of {alias} is not known here yet"),
                format!("run `ssh {alias}` in a terminal and compare the key it shows; popsicle does not accept one for you"),
            ),
            "host_key_changed" => (
                format!("the host key of {alias} is not the one known here"),
                format!("find out whether {alias} was replaced before you accept its new key with ssh; popsicle does not do it for you"),
            ),
            "ssh_missing" => (
                "there is no `ssh` on this computer".into(),
                "install OpenSSH, or put it on the PATH".into(),
            ),
            "ssh_config" => (
                "ssh does not accept its configuration".into(),
                format!("`ssh -G {alias}` says what is wrong"),
            ),
            "not_installed" => (
                format!("popsicle is not installed on {alias}, or its shell does not find it"),
                format!("on {alias}: install popsicle into ~/.local/bin, or onto the PATH of a shell that is not interactive"),
            ),
            "remote_too_old" => (
                format!("the popsicle on {alias} cannot be looked at: 0.15.0 and older have no `machine snapshot`"),
                format!("on {alias}: upgrade popsicle"),
            ),
            "remote_older" => (
                format!("the popsicle on {alias} ({}) answers in an older format", arg("version")),
                format!("on {alias}: upgrade popsicle"),
            ),
            "here_too_old" => (
                format!("the popsicle on {alias} ({}) is newer than this one can read", arg("version")),
                "on this computer: upgrade popsicle".into(),
            ),
            "not_registered" => (
                format!("popsicle is installed on {alias}, but the machine is not registered there"),
                format!("on {alias}: popsicle machine register"),
            ),
            "registry_format" => (
                format!("the machine registry on {alias} belongs to another version of popsicle"),
                format!("on {alias}: run `popsicle machine list` with the newest popsicle installed there"),
            ),
            "registry_unreadable" => (
                format!("the login on {alias} cannot read the machine registry there"),
                format!("on {alias}: see what `popsicle machine list` says, and who owns ~/.popsicle"),
            ),
            "identity_changed" => (
                format!("{alias} is another machine now: {} ({}); it was {}", arg("name"), arg("now"), arg("was")),
                format!("if that is right: popsicle machine confirm --ssh {alias} --identity {}", arg("now")),
            ),
            "remote_failed" => (
                format!("popsicle on {alias} ended with exit code {}", arg("exit")),
                format!("on {alias}: see what `popsicle machine list` says"),
            ),
            "bad_answer" => (
                format!("{alias} gave an answer that is no snapshot"),
                format!("see what `ssh {alias} popsicle --version` prints"),
            ),
            _ => (format!("ssh could not connect to {alias}"), again),
        }
    }

    fn json(&self, alias: &str) -> Value {
        let (message, next) = self.words(alias);
        json!({"code": self.code, "args": self.args, "message": message, "next": next})
    }

    fn error(&self, alias: &str) -> CliError {
        let (message, next) = self.words(alias);
        CliError::actionable("ssh", alias, next, message)
    }
}

/// What came of asking a machine at `at` (Unix milliseconds here).
#[derive(Debug, Clone)]
pub struct Reply {
    pub at: i64,
    pub got: Result<Answer, Problem>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// An alias and nothing else: options, accounts and addresses stay in the SSH
/// configuration, where the user has them already.
fn valid_alias(alias: &str) -> Result<&str, CliError> {
    let fine = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    if alias.is_empty()
        || alias.len() > MAX_ALIAS
        || alias.starts_with(['-', '.'])
        || alias == crate::machine::LOCAL
        || !alias.chars().all(fine)
    {
        return Err(CliError::actionable(
            "invalid-args",
            "--ssh",
            "popsicle machine add --ssh <alias>, with a `Host` of your SSH configuration",
            "an alias has letters, digits, `.`, `_` and `-` only, and is not `local`; account, port and key belong in the SSH configuration",
        ));
    }
    Ok(alias)
}

/// Names an identity to people, and in `machine confirm --identity`.
pub fn short(identity: &Identity) -> String {
    sha256_hex(format!("{}:{}", identity.host, identity.machine_id).as_bytes())[..12].into()
}

fn identity_of(seen: &Seen) -> Identity {
    Identity {
        host: seen.host.clone(),
        machine_id: seen.id.clone(),
    }
}

/// The projects with a state directory here: whose jobs may be shown.
fn scope(home: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(home.join("workspaces"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| is_valid_workspace_id(id))
        .collect();
    all.sort();
    all
}

// ---- asking ----

fn limit() -> Duration {
    let secs = std::env::var(LIMIT_VAR)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(LIMIT_SECS);
    Duration::from_secs(secs.clamp(1, 60))
}

/// Only ever stricter than what the user configured: no questions, no key
/// accepted or written, nothing forwarded, nothing left running.
fn options(limit: Duration) -> Vec<String> {
    let connect = format!("ConnectTimeout={}", limit.as_secs());
    let mut out: Vec<String> = ["-T", "-a", "-x"].map(str::to_string).into();
    for option in [
        "BatchMode=yes",
        "StrictHostKeyChecking=yes",
        "UpdateHostKeys=no",
        "ClearAllForwardings=yes",
        "PermitLocalCommand=no",
        "RemoteCommand=none",
        "ControlMaster=no",
        "ControlPersist=no",
        "Tunnel=no",
        "LogLevel=ERROR",
        "ServerAliveInterval=5",
        "ServerAliveCountMax=1",
        connect.as_str(),
    ] {
        out.extend(["-o".into(), option.into()]);
    }
    out
}

struct Ended {
    /// `None`: a signal ended it.
    exit: Option<i32>,
    out: Vec<u8>,
    err: Vec<u8>,
}

fn kill(child: &mut Child) {
    // Its own group: a `ProxyCommand` goes with it.
    #[cfg(unix)]
    let _ = Command::new("sh")
        .args(["-c", &format!("kill -s KILL -- -{}", child.id())])
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

fn run(mut command: Command, input: &[u8], limit: Duration) -> Result<Ended, Problem> {
    let deadline = Instant::now() + limit;
    let late = || Problem::new("timeout", json!({"secs": limit.as_secs()}));
    command
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Problem::plain("ssh_missing"),
        _ => Problem::plain("ssh_failed"),
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_vec();
        // On a thread: one who does not read must not hold us up.
        std::thread::spawn(move || stdin.write_all(&input));
    }
    let (send, got) = mpsc::channel();
    let read = |from: Option<Box<dyn Read + Send>>, most: u64, which: usize| {
        let send = send.clone();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(from) = from {
                let _ = from.take(most + 1).read_to_end(&mut bytes);
            }
            let _ = send.send((which, bytes));
        });
    };
    let out = child.stdout.take().map(|s| Box::new(s) as _);
    let err = child.stderr.take().map(|s| Box::new(s) as _);
    read(out, MOST_ANSWER_BYTES, 0);
    read(err, MOST_ERROR_BYTES, 1);
    let mut parts = [Vec::new(), Vec::new()];
    for _ in 0..2 {
        let left = deadline.saturating_duration_since(Instant::now());
        match got.recv_timeout(left) {
            Ok((which, bytes)) => parts[which] = bytes,
            Err(_) => {
                kill(&mut child);
                return Err(late());
            }
        }
        // It may still be writing what nobody will read.
        if parts[0].len() as u64 > MOST_ANSWER_BYTES {
            kill(&mut child);
            return Err(Problem::plain("bad_answer"));
        }
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let [out, err] = parts;
                return Ok(Ended {
                    exit: status.code(),
                    out,
                    err,
                });
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                kill(&mut child);
                return Err(late());
            }
        }
    }
}

/// What `ssh` says when it could not do its part (exit code 255).
fn ssh_problem(err: &str, limit: Duration) -> Problem {
    let says = |texts: &[&str]| texts.iter().any(|t| err.contains(t));
    let code = if says(&["IDENTIFICATION HAS CHANGED", "Offending "]) {
        "host_key_changed"
    } else if says(&["Host key verification failed", "host key is known"]) {
        "host_key_unknown"
    } else if says(&["Permission denied", "Too many authentication failures"]) {
        "auth_failed"
    } else if says(&["Could not resolve hostname"]) {
        "unknown_host"
    } else if says(&["Connection refused"]) {
        "refused"
    } else if says(&["timed out", "not responding"]) {
        return Problem::new("timeout", json!({"secs": limit.as_secs()}));
    } else if says(&[
        "No route to host",
        "Network is unreachable",
        "Network is down",
    ]) {
        "unreachable"
    } else if says(&["onfiguration option", "Bad owner or permissions"]) {
        "ssh_config"
    } else if says(&["closed", "reset by peer", "Broken pipe"]) {
        "disconnected"
    } else {
        "ssh_failed"
    };
    Problem::plain(code)
}

/// The snapshot among what came back; a login shell may print more than that.
fn snapshot_in(out: &[u8]) -> Option<Value> {
    String::from_utf8_lossy(out)
        .lines()
        .filter(|l| l.starts_with('{'))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|mut v| v["snapshot"].take())
        .find(|v| v["protocol"].is_u64())
}

fn read_answer(ended: &Ended, limit: Duration) -> Result<Answer, Problem> {
    let Some(snapshot) = snapshot_in(&ended.out) else {
        return Err(match ended.exit {
            Some(255) => ssh_problem(&String::from_utf8_lossy(&ended.err), limit),
            Some(126 | 127) => Problem::plain("not_installed"),
            // It does not know the command: every popsicle says so with 2.
            Some(2) => Problem::plain("remote_too_old"),
            Some(0) => Problem::plain("bad_answer"),
            Some(exit) => Problem::new("remote_failed", json!({"exit": exit})),
            None => Problem::plain("disconnected"),
        });
    };
    let version = snapshot["version"].as_str().unwrap_or("unknown");
    let version: String = version
        .chars()
        .filter(|c| !c.is_control())
        .take(20)
        .collect();
    let version = json!({ "version": version });
    let spoken = snapshot["protocol"].as_u64().unwrap_or_default();
    match spoken.cmp(&u64::from(PROTOCOL)) {
        std::cmp::Ordering::Less => return Err(Problem::new("remote_older", version)),
        std::cmp::Ordering::Greater => return Err(Problem::new("here_too_old", version)),
        std::cmp::Ordering::Equal => {}
    }
    let answer: Answer =
        serde_json::from_value(snapshot).map_err(|_| Problem::plain("bad_answer"))?;
    Err(Problem::plain(match answer.problem {
        None if answer.machine.is_some() => return Ok(answer),
        None | Some(NoAnswer::Protocol) => "bad_answer",
        Some(NoAnswer::NotRegistered) => "not_registered",
        Some(NoAnswer::OtherFormat) => "registry_format",
        Some(NoAnswer::Unreadable) => "registry_unreadable",
    }))
}

/// Ask `alias` once.
fn ask(alias: &str, scope: &[String]) -> Reply {
    let at = now_ms();
    let limit = limit();
    let question = Question {
        protocol: PROTOCOL,
        workspaces: scope.to_vec(),
    };
    let mut command = Command::new("ssh");
    command
        .args(options(limit))
        .args(["--", alias, REMOTE_COMMAND]);
    let input = json!(question).to_string() + "\n";
    let got = run(command, input.as_bytes(), limit).and_then(|ended| read_answer(&ended, limit));
    Reply { at, got }
}

// ---- what is kept ----

/// The answer and who gave it, with nothing outside `scope`.
fn heard(reply: &Reply, scope: &[String]) -> Result<(Identity, Answer), Problem> {
    let answer = reply.got.clone()?.cleaned(scope);
    let who = answer.machine.as_ref().map(identity_of);
    match who {
        Some(who) if !who.host.is_empty() && !who.machine_id.is_empty() => Ok((who, answer)),
        _ => Err(Problem::plain("bad_answer")),
    }
}

/// `cli-ux/ssh-view#LookAtSshMachine`: take `reply` into `machine` and keep it.
/// An answer of someone else, or none, changes only what is said about it.
/// `false` when it came too late: the machine was asked again, or removed.
pub fn keep(
    store: &SshMachines,
    machine: &mut SshMachine,
    reply: &Reply,
    scope: &[String],
) -> Result<bool, WorkspaceError> {
    if reply.at < machine.asked_at {
        return Ok(false);
    }
    machine.asked_at = reply.at;
    let taken = heard(reply, scope).and_then(|(who, answer)| {
        if who == machine.identity {
            return Ok(answer);
        }
        let name = answer.machine.map(|m| m.name).unwrap_or_default();
        Err(Problem::new(
            "identity_changed",
            json!({"was": short(&machine.identity), "now": short(&who), "name": name}),
        ))
    });
    let (alias, who) = (&machine.alias, &machine.identity);
    match taken {
        Ok(answer) => {
            machine.snapshot = json!(answer).to_string();
            machine.seen_at = reply.at;
            machine.problem = None;
            store.saw(alias, who, &machine.snapshot, reply.at)
        }
        Err(problem) => {
            let problem = json!(problem).to_string();
            let kept = store.missed(alias, who, &problem, reply.at);
            machine.problem = Some(problem);
            kept
        }
    }
}

/// Refuse an alias that leads back to this computer.
fn elsewhere(home: &Path, alias: &str, who: &Identity) -> Result<(), CliError> {
    let here = storage::machines::host_key(home).map_err(ws_err)?;
    if storage::machines::view_key(&here) != who.host {
        return Ok(());
    }
    Err(CliError::actionable(
        "invalid-args",
        alias,
        "popsicle machine register, for this machine",
        format!("{alias} leads back to this machine; register it without --ssh"),
    ))
}

/// `cli-ux/ssh-view#AddSshMachine`: take the machine that gave `reply` in under
/// `alias`. Returns the alias it is here under: another one, when it was here
/// already.
pub fn add(home: &Path, alias: &str, reply: &Reply, scope: &[String]) -> Result<String, CliError> {
    let alias = valid_alias(alias)?;
    let (who, answer) = heard(reply, scope).map_err(|p| p.error(alias))?;
    elsewhere(home, alias, &who)?;
    let store = SshMachines::open(home).map_err(ws_err)?;
    let machine = SshMachine {
        alias: alias.into(),
        identity: who.clone(),
        added_at: reply.at,
        asked_at: reply.at,
        problem: None,
        seen_at: reply.at,
        snapshot: json!(answer).to_string(),
    };
    if store.add(&machine).map_err(ws_err)? {
        return Ok(alias.into());
    }
    let same = store.of_host(&who.host).map_err(ws_err)?;
    let mut known = match same {
        Some(known) => known,
        // The alias is taken, by another machine.
        None => existing(home, alias)?.1,
    };
    keep(&store, &mut known, reply, scope).map_err(ws_err)?;
    Ok(known.alias)
}

/// `cli-ux/ssh-view#ConfirmSshMachine`: `alias` stands for whoever gave `reply`,
/// if that is who the user says it is.
pub fn confirm(
    home: &Path,
    alias: &str,
    claimed: &str,
    reply: &Reply,
    scope: &[String],
) -> Result<(), CliError> {
    let (store, _) = existing(home, alias)?;
    let (who, answer) = heard(reply, scope).map_err(|p| p.error(alias))?;
    let now = short(&who);
    if now != claimed {
        return Err(CliError::actionable(
            "invalid-args",
            "--identity",
            format!("find out which machine {alias} is, then confirm --identity {now}"),
            format!("{alias} is {now} now, not {claimed}"),
        ));
    }
    elsewhere(home, alias, &who)?;
    let snapshot = json!(answer).to_string();
    let bound = store.rebind(alias, &who, &snapshot, reply.at);
    if bound.map_err(ws_err)? {
        return Ok(());
    }
    Err(match store.of_host(&who.host).map_err(ws_err)? {
        Some(other) if other.alias != alias => CliError::actionable(
            "invalid-args",
            alias,
            format!("popsicle machine remove --ssh {alias}"),
            format!("that machine is here already, as {}", other.alias),
        ),
        _ => CliError::actionable(
            "lock",
            alias,
            "popsicle machine list",
            format!("{alias} was asked again meanwhile"),
        ),
    })
}

/// `cli-ux/ssh-view#RemoveSshMachine`. Nothing is sent to the machine.
pub fn remove(home: &Path, alias: &str) -> Result<(), CliError> {
    let (store, _) = existing(home, alias)?;
    store.remove(alias).map(|_| ()).map_err(ws_err)
}

fn existing(home: &Path, alias: &str) -> Result<(SshMachines, SshMachine), CliError> {
    let none = || {
        CliError::actionable(
            "not-found",
            alias,
            "popsicle machine list",
            format!("no machine was added as `{alias}`"),
        )
    };
    let store = SshMachines::open_existing(home).map_err(ws_err)?;
    let store = store.ok_or_else(none)?;
    let machine = store.get(alias).map_err(ws_err)?.ok_or_else(none)?;
    Ok((store, machine))
}

/// Whether `name` names a machine that can only be looked at.
pub fn is_known(name: &str) -> bool {
    crate::global_config::global_home().is_ok_and(|home| existing(&home, name).is_ok())
}

/// For a command that would act on a machine or a job that is only shown here.
pub fn view_only(object: &str, alias: &str, command: &str) -> CliError {
    CliError::actionable(
        "invalid-args",
        object,
        format!("on {alias}: {command}"),
        format!("{alias} can only be looked at from here"),
    )
}

/// Ask every machine that was not seen just now, side by side: the slowest one
/// sets how long it takes, and no longer than the limit. The second part tells
/// what could not be kept.
fn look(
    store: &SshMachines,
    scope: &[String],
) -> Result<(Vec<SshMachine>, Vec<String>), WorkspaceError> {
    let mut all = store.list()?;
    let now = now_ms();
    let is_due =
        |m: &SshMachine| m.problem.is_some() || !(0..RECENT_MS).contains(&(now - m.seen_at));
    let replies: Vec<Option<Reply>> = std::thread::scope(|s| {
        let asked: Vec<_> = all
            .iter()
            .map(|m| is_due(m).then(|| s.spawn(|| ask(&m.alias, scope))))
            .collect();
        asked
            .into_iter()
            .map(|t| t.and_then(|t| t.join().ok()))
            .collect()
    });
    let (mut lost, mut gone) = (Vec::new(), Vec::new());
    for (m, reply) in all.iter_mut().zip(replies) {
        let Some(reply) = reply else { continue };
        match keep(store, m, &reply, scope) {
            Ok(true) => {}
            // Someone asked later, or removed it.
            Ok(false) => match store.get(&m.alias)? {
                Some(newer) => *m = newer,
                None => gone.push(m.alias.clone()),
            },
            Err(e) => lost.push(format!("what {} said could not be kept: {e}", m.alias)),
        }
    }
    all.retain(|m| !gone.contains(&m.alias));
    Ok((all, lost))
}

// ---- showing ----

fn job_json(alias: &str, j: &SeenJob) -> Value {
    json!({
        "ref": format!("{alias}/{}", j.id),
        "id": j.id,
        "project": j.project,
        "workspace_id": j.workspace_id,
        "issue_key": j.issue_key,
        "stage": j.stage,
        "check": j.check,
        "commit": j.commit,
        "state": j.state,
        "outcome": j.outcome,
        "submitted_at": rfc3339(j.submitted_at),
        "started_at": j.started_at.map(rfc3339),
        "finished_at": j.finished_at.map(rfc3339),
        "queued_secs": j.queued_secs,
        "run_secs": j.run_secs,
        "waiting_secs": (j.state == JobState::Queued).then_some(j.queued_secs),
        "attempt": j.attempt,
        "process_gone": j.process_gone,
        "waiting_for": j.waits,
        "no_compatible_machine": !j.waits.is_empty() && j.waits.iter().all(|w| w.lasting),
    })
}

/// One machine as every reader sees it at `now`. `current` is false as soon as
/// there is any doubt that the rest still holds.
pub fn machine_json(
    m: &SshMachine,
    part: Part,
    scope: &[String],
    project: Option<&str>,
    now: i64,
) -> Value {
    let problem = m.problem.as_deref().map(|p| {
        serde_json::from_str::<Problem>(p).unwrap_or_else(|_| Problem::plain("ssh_failed"))
    });
    let mut out = json!({
        "alias": m.alias,
        "identity": short(&m.identity),
        "view_only": true,
        "current": problem.is_none() && (now - m.seen_at).abs() <= CURRENT_MS,
        "seen_at": rfc3339(m.seen_at.div_euclid(1000)),
        "asked_at": rfc3339(m.asked_at.div_euclid(1000)),
        "problem": problem.map(|p| p.json(&m.alias)),
    });
    let answer = serde_json::from_str::<Answer>(&m.snapshot);
    let Ok(Answer {
        version,
        machine: Some(seen),
        jobs,
        more,
        others,
        ..
    }) = answer.map(|a| a.cleaned(scope))
    else {
        out["current"] = false.into();
        return out;
    };
    let count = |state| jobs.iter().filter(|j| j.state == state).count();
    out["name"] = seen.name.into();
    out["version"] = version.into();
    out["open_jobs"] = json!({
        "queued": count(JobState::Queued),
        "running": count(JobState::Running),
        "other_projects": others,
    });
    match part {
        Part::Queue => {
            out["jobs"] = jobs.iter().map(|j| job_json(&m.alias, j)).collect();
            out["more"] = more.into();
        }
        Part::Machines => {
            out["id"] = seen.id.into();
            out["system"] = json!({
                "os": seen.os,
                "arch": seen.arch,
                "cpus": seen.cpus,
                "memory_total_bytes": seen.memory_total,
                "memory_available_bytes": seen.memory_available,
            });
            out["disk"] = json!({
                "of": "popsicle_home",
                "total_bytes": seen.disk_total,
                "available_bytes": seen.disk_available,
            });
            out["capacity"] = json!({"slots": seen.slots, "slots_used": seen.slots_used});
            out["acceptance"] = json!({"state": seen.acceptance, "reason": seen.acceptance_reason});
            out["project_linked"] = json!(project.map(|p| seen.linked.iter().any(|w| w == p)));
        }
    }
    out
}

/// Add the SSH machines to a list, as `ssh_machines`. Without any, the list
/// stays what it was; whatever goes wrong here leaves the rest of it alone.
pub fn attach(
    fields: &mut BTreeMap<String, String>,
    home: &Path,
    how: Ssh,
    part: Part,
    project: Option<&str>,
) {
    if how == Ssh::Leave {
        return;
    }
    let scope = scope(home);
    let found = || -> Result<(Vec<SshMachine>, Vec<String>), WorkspaceError> {
        match SshMachines::open_existing(home)? {
            None => Ok((Vec::new(), Vec::new())),
            Some(store) if how == Ssh::Look => look(&store, &scope),
            Some(store) => Ok((store.list()?, Vec::new())),
        }
    };
    let (all, lost) = found().unwrap_or_else(|e| (Vec::new(), vec![e.to_string()]));
    if !all.is_empty() {
        let now = now_ms();
        let all: Vec<Value> = all
            .iter()
            .map(|m| machine_json(m, part, &scope, project, now))
            .collect();
        fields.insert("ssh_machines".into(), Value::from(all).to_string());
    }
    if !lost.is_empty() {
        fields.insert("ssh_error".into(), lost.join("; "));
    }
}

// ---- commands ----

fn response(home: &Path, alias: &str) -> Result<CommandResponse, CliError> {
    let (_, m) = existing(home, alias)?;
    let m = machine_json(&m, Part::Machines, &scope(home), None, now_ms());
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle machine list".into()),
        fields: BTreeMap::from([("ssh_machine".into(), m.to_string())]),
    })
}

/// `machine add --ssh <alias>`.
pub fn run_add(home: &Path, alias: &str) -> Result<CommandResponse, CliError> {
    let alias = valid_alias(alias)?;
    let before = SshMachines::open_existing(home)
        .and_then(|s| s.map_or(Ok(Vec::new()), |s| s.list()))
        .map_err(ws_err)?;
    let scope = scope(home);
    let here_as = add(home, alias, &ask(alias, &scope), &scope)?;
    let added = !before.iter().any(|m| m.alias == here_as);
    let mut response = response(home, &here_as)?;
    response.fields.insert("added".into(), added.to_string());
    Ok(response)
}

/// `machine confirm --ssh <alias> --identity <id>`.
pub fn run_confirm(home: &Path, alias: &str, claimed: &str) -> Result<CommandResponse, CliError> {
    // Who is not here is not asked.
    existing(home, alias)?;
    let scope = scope(home);
    confirm(home, alias, claimed, &ask(alias, &scope), &scope)?;
    response(home, alias)
}

/// `machine remove --ssh <alias>`.
pub fn run_remove(home: &Path, alias: &str) -> Result<CommandResponse, CliError> {
    remove(home, alias)?;
    Ok(CommandResponse {
        status: "ok",
        next_step: Some("popsicle machine list".into()),
        fields: BTreeMap::from([("ssh_removed".into(), alias.into())]),
    })
}

// ---- terminal ----

/// An empty queue must not read as an idle machine.
const NOT_SEEN: &str =
    "only popsicle's jobs are seen: GitHub runners, locks taken by hand and other load are not\n";

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("unknown")
}

/// The lines under a machine's name that say how old the rest is, and why.
fn seen_text(m: &Value) -> String {
    let at = s(&m["seen_at"]);
    if m["current"] == true {
        return format!("  seen:     {at}\n");
    }
    let mut out = format!("  seen:     {at}, out of date; the rest is how it was then\n");
    if !m["problem"].is_null() {
        let (what, next) = (s(&m["problem"]["message"]), s(&m["problem"]["next"]));
        let _ = write!(out, "  now:      {what}\n  to do:    {next}\n");
    }
    out
}

fn jobs_text(open: &Value) -> String {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let others = &open["other_projects"];
    let mine = match (n(&open["running"]), n(&open["queued"])) {
        (0, 0) => "none of your projects".to_string(),
        (running, queued) => format!("{running} running, {queued} queued"),
    };
    match (n(&others["running"]), n(&others["queued"])) {
        (0, 0) => mine,
        (running, queued) => {
            format!("{mine}; of other projects {running} running, {queued} queued")
        }
    }
}

/// The terminal form of `ssh_machines` in `machine list`.
pub fn machines_text(all: &[Value]) -> String {
    let size = |v: &Value| match v.as_u64() {
        Some(b) => format!("{:.1} GiB", b as f64 / (1u64 << 30) as f64),
        None => "unknown".into(),
    };
    let mut out = String::new();
    for m in all {
        let name = match m["name"].as_str() {
            Some(name) if m["name"] != m["alias"] => format!(", calls itself {name}"),
            _ => String::new(),
        };
        let _ = writeln!(
            out,
            "{} (over SSH, view only{name}, identity {})",
            s(&m["alias"]),
            s(&m["identity"])
        );
        out.push_str(&seen_text(m));
        if m["system"].is_null() {
            continue;
        }
        let (system, disk, capacity) = (&m["system"], &m["disk"], &m["capacity"]);
        let cpus = system["cpus"].as_u64();
        let cpus = cpus.map_or("unknown".into(), |n| n.to_string());
        let _ = writeln!(
            out,
            "  system:   {} {}, {cpus} CPUs, popsicle {}\n  memory:   {} available of {}\n  disk:     {} available of {} where popsicle keeps its files; the disk projects work on is not known\n  slots:    {} of {} in use\n  jobs:     {}",
            s(&system["os"]),
            s(&system["arch"]),
            s(&m["version"]),
            size(&system["memory_available_bytes"]),
            size(&system["memory_total_bytes"]),
            size(&disk["available_bytes"]),
            size(&disk["total_bytes"]),
            capacity["slots_used"],
            capacity["slots"],
            jobs_text(&m["open_jobs"]),
        );
        let acceptance = &m["acceptance"];
        if acceptance["state"] != "accepting" {
            let reason = acceptance["reason"].as_str();
            let reason = reason.map_or(String::new(), |r| format!(": {r}"));
            let _ = writeln!(out, "  there:    {}{reason}", s(&acceptance["state"]));
        }
        if m["project_linked"] == false {
            out.push_str("  this project is not linked to it there\n");
        }
    }
    out + NOT_SEEN
}

/// The terminal form of `ssh_machines` in `queue list`; `line` is how the queue
/// writes one job.
pub fn queue_text(all: &[Value], line: impl Fn(&Value) -> String) -> String {
    let mut out = String::new();
    for m in all {
        let _ = writeln!(out, "on {} (over SSH, view only)", s(&m["alias"]));
        out.push_str(&seen_text(m));
        if !m["open_jobs"].is_null() {
            let _ = writeln!(out, "  jobs:     {}", jobs_text(&m["open_jobs"]));
        }
        for j in m["jobs"].as_array().into_iter().flatten() {
            out.push_str(&line(j));
            if j["process_gone"] == true {
                out.push_str("    noted as running, but its process is gone; that machine settles it when its queue is used next\n");
            }
        }
        if let Some(more) = m["more"].as_u64().filter(|n| *n > 0) {
            let _ = writeln!(out, "  {more} more finished there");
        }
    }
    out + NOT_SEEN
}

/// The terminal form of `machine add`, `confirm` and `remove`.
pub fn text(response: &CommandResponse) -> Option<String> {
    let f = &response.fields;
    if let Some(alias) = f.get("ssh_removed") {
        return Some(format!(
            "{alias} is not looked at any more; nothing changed there\n"
        ));
    }
    let m: Value = serde_json::from_str(f.get("ssh_machine")?).ok()?;
    let alias = s(&m["alias"]);
    let head = match f.get("added").map(String::as_str) {
        Some("true") => format!("{alias} was added\n"),
        Some(_) => format!("this machine is here already, as {alias}\n"),
        None => format!("{alias} is confirmed\n"),
    };
    Some(head + &machines_text(&[m]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ended(exit: i32, out: &str, err: &str) -> Ended {
        Ended {
            exit: Some(exit),
            out: out.into(),
            err: err.into(),
        }
    }

    fn code(exit: i32, out: &str, err: &str) -> String {
        match read_answer(&ended(exit, out, err), Duration::from_secs(8)) {
            Ok(_) => "ok".into(),
            Err(p) => p.code,
        }
    }

    #[test]
    fn what_ssh_says_becomes_a_reason() {
        for (err, expected) in [
            ("ssh: connect to host b port 22: Operation timed out", "timeout"),
            ("ssh: Could not resolve hostname b: nodename nor servname provided", "unknown_host"),
            ("ssh: connect to host b port 22: Connection refused", "refused"),
            ("ssh: connect to host b port 22: No route to host", "unreachable"),
            ("me@b: Permission denied (publickey).", "auth_failed"),
            ("No ED25519 host key is known for b and you have requested strict checking.\nHost key verification failed.", "host_key_unknown"),
            ("@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nOffending ED25519 key in /x/known_hosts:3\nHost key verification failed.", "host_key_changed"),
            ("/x/.ssh/config: line 3: Bad configuration option: hots", "ssh_config"),
            ("Connection closed by 10.0.0.9 port 22", "disconnected"),
            ("client_loop: send disconnect: Broken pipe", "disconnected"),
            ("something else", "ssh_failed"),
        ] {
            assert_eq!(code(255, "", err), expected, "{err}");
        }
    }

    #[test]
    fn what_the_other_end_says_becomes_a_reason() {
        let says = |rest: &str| format!("{{\"snapshot\":{{\"version\":\"9\",{rest}}}}}");
        let same = format!("\"protocol\":{PROTOCOL}");
        for (exit, out, expected) in [
            (127, String::new(), "not_installed"),
            (2, String::new(), "remote_too_old"),
            (1, String::new(), "remote_failed"),
            (0, "Welcome to b\n".into(), "bad_answer"),
            (0, says("\"protocol\":0"), "remote_older"),
            (0, says("\"protocol\":99,\"shape\":[]"), "here_too_old"),
            (0, says(&same), "bad_answer"),
            (
                0,
                says(&format!("{same},\"problem\":\"not_registered\"")),
                "not_registered",
            ),
            (
                0,
                says(&format!("{same},\"problem\":\"other_format\"")),
                "registry_format",
            ),
            (
                0,
                says(&format!("{same},\"problem\":\"unreadable\"")),
                "registry_unreadable",
            ),
        ] {
            assert_eq!(code(exit, &out, ""), expected, "{out}");
        }
    }

    #[test]
    fn every_reason_says_what_to_do_and_where() {
        for code in [
            "timeout",
            "unknown_host",
            "refused",
            "unreachable",
            "disconnected",
            "auth_failed",
            "host_key_unknown",
            "host_key_changed",
            "not_installed",
            "remote_too_old",
            "remote_older",
            "here_too_old",
            "not_registered",
            "registry_format",
            "registry_unreadable",
            "identity_changed",
            "remote_failed",
            "bad_answer",
            "ssh_failed",
        ] {
            let args =
                json!({"secs": 8, "version": "9", "exit": 1, "was": "a", "now": "b", "name": "n"});
            let (what, next) = Problem::new(code, args).words("build");
            assert!(what.contains("build"), "{what}");
            assert!(
                !next.is_empty() && !format!("{what}{next}").contains("null"),
                "{what} {next}"
            );
            let other = Problem::plain("ssh_failed").words("build");
            assert!(
                code == "ssh_failed" || what != other.0,
                "{code} has words of its own"
            );
        }
    }

    #[test]
    fn an_alias_is_no_option_no_account_and_no_command() {
        for good in ["build", "dev-2", "a.b_c"] {
            assert_eq!(valid_alias(good).unwrap(), good);
        }
        for bad in [
            "",
            "-oProxyCommand=x",
            "me@build",
            "ssh://build",
            "a b",
            "a;b",
            "$(x)",
            "a\nb",
            "local",
            "a/b",
            "构建",
            &"x".repeat(65),
        ] {
            assert!(valid_alias(bad).is_err(), "{bad:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_connection_that_hangs_is_ended_with_everything_it_started() {
        let mark = format!("{}.5", 300 + std::process::id() % 1000);
        let mut command = Command::new("sh");
        command.args(["-c", &format!("sleep {mark} & sleep {mark}")]);
        let started = Instant::now();
        let problem = run(command, b"", Duration::from_secs(1)).err().unwrap();
        assert_eq!(problem.code, "timeout");
        assert!(started.elapsed() < Duration::from_secs(5));
        let pattern = format!("sleep {mark}");
        let left = Command::new("pgrep").args(["-f", &pattern]).output();
        assert!(left.unwrap().stdout.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn an_answer_without_end_is_cut_off() {
        let mut command = Command::new("sh");
        command.args(["-c", "yes"]);
        let problem = run(command, b"", Duration::from_secs(20)).err().unwrap();
        assert_eq!(problem.code, "bad_answer");
    }
}
