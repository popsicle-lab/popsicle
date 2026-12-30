//! `popsicle problem`: a failed check as material for whoever maintains the
//! tool, without what is nobody else's business (PDR-027).
//!
//! It is written to a directory and stays there: popsicle sends nothing. The
//! rules below know how secrets and identities look, not what a project's own
//! text means, so a person has to read it before passing it on.

use std::path::Path;
use std::process::Command;

use serde_json::{json, Value};
use storage::WorkspaceError;

use crate::gate::{CheckRecord, GateContext};
use crate::workspace::{load_evidence, LocalWorkspace};

const SECRET: &str = "<secret>";
const LOG_LINES: usize = 200;
/// Names of things whose value is a secret.
const SECRET_NAMES: &[&str] = &[
    "token",
    "secret",
    "passw",
    "pwd",
    "apikey",
    "api_key",
    "api-key",
    "access_key",
    "access-key",
    "private_key",
    "private-key",
    "credential",
    "authorization",
    "cookie",
];
/// How well-known tokens start, and how long they are at least.
const SECRET_PREFIXES: &[(&str, usize)] = &[
    ("ghp_", 20),
    ("gho_", 20),
    ("ghu_", 20),
    ("ghs_", 20),
    ("ghr_", 20),
    ("github_pat_", 20),
    ("glpat-", 20),
    ("sk-", 20),
    ("xoxb-", 20),
    ("xoxp-", 20),
    ("xoxa-", 20),
    ("xapp-", 20),
    ("AKIA", 20),
    ("ASIA", 20),
    ("AIza", 30),
    ("npm_", 20),
    ("eyJ", 30),
];

/// What must not leave this machine, besides what looks like a secret.
#[derive(Debug, Clone, Default)]
pub struct Private {
    /// Values with what is written instead of them.
    pub values: Vec<(String, String)>,
}

fn problem(why: impl std::fmt::Display) -> WorkspaceError {
    WorkspaceError::InvalidState(format!("problem:{why}"))
}

fn is_secret_name(name: &str) -> bool {
    let name = name.to_lowercase();
    SECRET_NAMES.iter().any(|s| name.contains(s))
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '+' | '/' | '=' | '@' | ':' | '%' | '~')
}

/// `$NAME` or `${NAME}`: where a value comes from, not the value.
fn is_variable(value: &str) -> bool {
    let name = value.strip_prefix('$').unwrap_or_default();
    let name = name
        .strip_prefix('{')
        .and_then(|n| n.strip_suffix('}'))
        .unwrap_or(name);
    name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// A whole word that is a secret or an address by the look of it.
fn looks_private(word: &str) -> Option<&'static str> {
    let known = |(prefix, len): &(&str, usize)| word.starts_with(prefix) && word.len() >= *len;
    if SECRET_PREFIXES.iter().any(known) {
        return Some(SECRET);
    }
    if let Some((name, host)) = word.split_once('@') {
        let host = host.trim_end_matches(['.', ':']);
        if !name.is_empty() && host.contains('.') && !host.contains('/') {
            return Some("<email>");
        }
    }
    let host = word.rsplit_once(':').map_or(word, |(host, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) {
            host
        } else {
            word
        }
    });
    let is_v4 = |s: &str| s.parse::<std::net::Ipv4Addr>().is_ok();
    let host = host.split('/').next().unwrap_or(host).trim_end_matches('.');
    // `a::b` is a path in Rust, and an address as well.
    let is_v6 = word.matches(':').count() >= 4 && word.parse::<std::net::Ipv6Addr>().is_ok();
    if (is_v4(host) && host != "127.0.0.1" && host != "0.0.0.0") || is_v6 {
        return Some("<address>");
    }
    let has = |f: fn(&char) -> bool| word.chars().any(|c| f(&c));
    let plain = word
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '='));
    let random = plain
        && word.len() >= 32
        && has(char::is_ascii_uppercase)
        && has(char::is_ascii_lowercase)
        && has(char::is_ascii_digit);
    random.then_some(SECRET)
}

/// Replace `from` where it is not part of a longer word.
fn replace_value(text: &str, from: &str, to: &str, count: &mut usize) -> String {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let (mut out, mut rest, mut before) = (String::new(), text, None);
    while let Some(at) = rest.find(from) {
        let (head, tail) = (&rest[..at], &rest[at + from.len()..]);
        let last = head.chars().next_back().or(before);
        let whole = to == SECRET || (edge(last) && edge(tail.chars().next()));
        out.push_str(head);
        out.push_str(if whole { to } else { from });
        *count += usize::from(whole);
        before = from.chars().next_back();
        rest = tail;
    }
    out + rest
}

/// `://user:password@host`: without who and with what.
fn redact_urls(text: &str, count: &mut usize) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '/' || c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ')'))
            .unwrap_or(tail.len());
        rest = tail;
        if let Some(at) = tail[..end].rfind('@') {
            if !tail.starts_with('<') {
                out.push_str("<credentials>");
                *count += 1;
                rest = &tail[at..];
            }
        }
    }
    out + rest
}

/// The value after `name=`, `name: ` or `"name": "`.
fn redact_named(line: &str, count: &mut usize) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(at) = rest.find(['=', ':']) {
        let (head, tail) = rest.split_at(at + 1);
        out.push_str(head);
        rest = tail;
        let name = head[..head.len() - 1].trim_end_matches(['"', '\'', '\\', ' ']);
        let name = name
            .rsplit(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.')))
            .next()
            .unwrap_or_default();
        if !is_secret_name(name) {
            continue;
        }
        let quoted = tail.trim_start_matches(' ');
        // Inside a string that is itself quoted, `\` comes before the quote.
        let value = quoted.trim_start_matches(['"', '\'', '\\']);
        let in_quotes = value.len() < quoted.len();
        let name = name.to_lowercase();
        let whole_line = name.contains("authorization") || name.contains("cookie");
        let ends = |c: char| {
            matches!(c, '"' | '\'' | '\\' | '\n')
                || (!whole_line && !in_quotes && (c.is_whitespace() || matches!(c, ',' | ';')))
        };
        let end = value.find(ends).unwrap_or(value.len());
        if end == 0 || value.starts_with('<') || is_variable(&value[..end]) {
            continue;
        }
        out.push_str(&tail[..tail.len() - value.len()]);
        out.push_str(SECRET);
        *count += 1;
        rest = &value[end..];
    }
    out + rest
}

fn redact_words(line: &str, count: &mut usize) -> String {
    let mut out = String::new();
    let mut rest = line;
    let mut after_scheme = false;
    while !rest.is_empty() {
        let start = rest.find(is_word).unwrap_or(rest.len());
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
        let word = &rest[..end];
        rest = &rest[end..];
        let replaced = out.ends_with('<') && word == "secret";
        if after_scheme && word.len() >= 6 && !replaced {
            out.push_str(SECRET);
            *count += 1;
        } else {
            // `key=value` and `a/b` hold words of their own.
            let mut part = word;
            while let Some(at) = part.find(['=', '/']) {
                push_word(&part[..at], &mut out, count);
                out.push_str(&part[at..=at]);
                part = &part[at + 1..];
            }
            push_word(part, &mut out, count);
        }
        after_scheme = word == "Bearer" || word == "Basic";
    }
    out
}

fn push_word(word: &str, out: &mut String, count: &mut usize) {
    match looks_private(word) {
        Some(instead) => {
            out.push_str(instead);
            *count += 1;
        }
        None => out.push_str(word),
    }
}

/// `text` without secrets and `private` values, and how many were replaced.
pub fn redact(private: &Private, text: &str) -> (String, usize) {
    let mut count = 0;
    let mut whole = String::new();
    let mut in_key = false;
    for line in text.split_inclusive('\n') {
        if line.contains("-----BEGIN ") && line.contains("PRIVATE KEY") {
            in_key = true;
            count += 1;
            whole.push_str("<private key>\n");
        }
        if !in_key {
            whole.push_str(line);
        }
        if line.contains("-----END ") {
            in_key = false;
        }
    }
    let mut text = redact_urls(&whole, &mut count);
    let mut values: Vec<&(String, String)> = private.values.iter().collect();
    // A path before the name in it.
    values.sort_by_key(|(v, _)| std::cmp::Reverse(v.len()));
    for (value, instead) in values.into_iter().filter(|(v, _)| !v.is_empty()) {
        text = replace_value(&text, value, instead, &mut count);
    }
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        let line = redact_named(line, &mut count);
        out.push_str(&redact_words(&line, &mut count));
    }
    (out, count)
}

/// Write `texts` (file name, content) to `out`, redacted. Returns how many
/// places were replaced. When a second look still finds something, nothing is
/// written.
///
/// `cli-ux/metrics#PrepareProblem`.
pub fn write(
    private: &Private,
    texts: &[(&str, String)],
    out: &Path,
) -> Result<usize, WorkspaceError> {
    if out.exists() && std::fs::read_dir(out).map_or(true, |mut d| d.next().is_some()) {
        return Err(problem(format!(
            "{} exists and is not empty",
            out.display()
        )));
    }
    let mut total = 0;
    let mut clean = Vec::new();
    for (name, text) in texts {
        let (text, count) = redact(private, text);
        let (_, left) = redact(private, &text);
        if left > 0 {
            return Err(problem(format!(
                "{left} place(s) in {name} still look private after replacing them; nothing was written"
            )));
        }
        total += count;
        clean.push((name, text));
    }
    std::fs::create_dir_all(out).map_err(problem)?;
    for (name, text) in clean {
        std::fs::write(out.join(name), text).map_err(problem)?;
    }
    Ok(total)
}

fn said(root: &Path, program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).current_dir(root).output();
    let out = out.ok().filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Who and where this is.
fn private_here(store: &LocalWorkspace) -> Private {
    let ws = &store.workspace;
    let mut values: Vec<(String, String)> = Vec::new();
    let mut add = |value: String, instead: &str| {
        // One or two letters are words of many texts.
        if value.chars().count() >= 3 && !values.iter().any(|(v, _)| *v == value) {
            values.push((value, instead.to_string()));
        }
    };
    let mut paths = vec![(ws.root.clone(), "<repo>"), (ws.state.clone(), "<state>")];
    if let Ok(home) = storage::workspace_dir::popsicle_home() {
        paths.push((home, "<popsicle>"));
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        paths.push((home.into(), "<home>"));
    }
    paths.push((std::env::temp_dir(), "<tmp>"));
    for (path, instead) in paths {
        if let Ok(real) = std::fs::canonicalize(&path) {
            add(real.display().to_string(), instead);
        }
        let text = path.display().to_string();
        add(text.trim_end_matches('/').to_string(), instead);
    }
    for name in ["USER", "LOGNAME", "USERNAME"] {
        add(std::env::var(name).unwrap_or_default(), "<user>");
    }
    if let Some(host) = said(&ws.root, "hostname", &[]) {
        add(
            host.split('.').next().unwrap_or_default().to_string(),
            "<host>",
        );
        add(host, "<host>");
    }
    for key in ["user.name", "user.email"] {
        add(
            said(&ws.root, "git", &["config", key]).unwrap_or_default(),
            "<user>",
        );
    }
    if let Some(remotes) = said(
        &ws.root,
        "git",
        &["config", "--get-regexp", r"^remote\..*\.url$"],
    ) {
        for url in remotes
            .lines()
            .filter_map(|l| l.split_once(' '))
            .map(|(_, u)| u)
        {
            let short = url.trim_end_matches(".git");
            let mut parts = short.rsplit(['/', ':']);
            if let (Some(name), Some(owner)) = (parts.next(), parts.next()) {
                add(format!("{owner}/{name}"), "<repository>");
            }
            add(url.to_string(), "<repository>");
        }
    }
    add(
        storage::remote::config::workspace_id_of(&ws.state),
        "<workspace>",
    );
    for (name, value) in std::env::vars() {
        if is_secret_name(&name) && value.len() >= 6 {
            add(value, SECRET);
        }
    }
    Private { values }
}

/// Put the last execution of `check` in `run_id` together in `out`.
pub fn prepare(
    store: &LocalWorkspace,
    run_id: &str,
    check: &str,
    out: &Path,
) -> Result<Value, WorkspaceError> {
    let ws = &store.workspace;
    let evidence = load_evidence(ws, run_id);
    let record: &CheckRecord = evidence
        .checks
        .iter()
        .rev()
        .find(|c| c.check == check)
        .ok_or_else(|| {
            WorkspaceError::NotFound(format!("a result of `{check}` in run {run_id}"))
        })?;
    let config = crate::project_config::load_project_config(&ws.root).map_err(problem)?;
    let binding = config.checks.get(check).cloned();
    let ctx = GateContext {
        root: &ws.root,
        state_dir: &ws.state,
        product: "",
        run_id,
        stage: &record.stage,
        base_sha: "",
        checks: &config.checks,
        machine: None,
        finished: Vec::new(),
        no_reuse: true,
    };
    let environment = binding
        .as_ref()
        .filter(|b| b.environment.is_some())
        .and_then(|b| crate::check_reuse::environment(&ctx, b).ok().flatten());
    let log = record
        .log
        .as_ref()
        .map(|l| crate::check_reuse::evidence_path(&ws.root, &ws.state, run_id, l));
    let log = log.and_then(|p| std::fs::read(p).ok());
    let log = log.map(|b| String::from_utf8_lossy(&b).into_owned());
    let facts = json!({
        "popsicle": env!("CARGO_PKG_VERSION"),
        "intent": crate::intent_cli::intent_binary()
            .and_then(|b| crate::intent_cli::intent_version(&b))
            .map(|(text, _)| text),
        "system": { "os": std::env::consts::OS, "arch": std::env::consts::ARCH },
        "pack": crate::packs::run_lock(ws, run_id)?.map(|l| json!({
            "name": l.pack.name, "version": l.pack.version,
        })),
        "check": check,
        "stage": record.stage,
        "configured": binding,
        "environment": environment,
        "status": record.status,
        "exit_code": record.exit_code,
        "secs": record.finished_at.saturating_sub(record.started_at),
        "uncommitted_changes": record.dirty,
        "detail": record.detail,
        "acceptance": record.acceptance,
    });
    let facts = serde_json::to_string_pretty(&facts).map_err(problem)?;
    let readme = format!(
        "# `{check}` {}\n\n\
         What happened, what was expected, and how to get there:\n\n\
         (write it here)\n\n\
         - `facts.json`: versions, how the check is configured, what it reported\n\
         - `log.txt`: the last {LOG_LINES} lines it printed\n\n\
         Secrets, paths, names and addresses were replaced by their look. Read both files before \
         you pass them on: text of your own that should stay private is not recognized.\n",
        record.status
    );
    let log = log.map_or("(no log was kept)\n".to_string(), |l| {
        crate::gate::tail(&l, LOG_LINES) + "\n"
    });
    let replaced = write(
        &private_here(store),
        &[
            ("README.md", readme),
            ("facts.json", facts),
            ("log.txt", log),
        ],
        out,
    )?;
    Ok(json!({ "out": out.display().to_string(), "replaced": replaced, "sent": false }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        let private = Private {
            values: vec![
                ("/Users/mia".into(), "<home>".into()),
                ("mia".into(), "<user>".into()),
                ("hunter2".into(), SECRET.into()),
            ],
        };
        let (out, _) = redact(&private, text);
        assert_eq!(redact(&private, &out).1, 0, "again: {out}");
        out
    }

    #[test]
    fn secrets_and_identities_are_replaced() {
        for (text, expected) in [
            ("API_TOKEN=abc", "API_TOKEN=<secret>"),
            (
                "--token=$API_TOKEN pwd=$ecret",
                "--token=$API_TOKEN pwd=<secret>",
            ),
            (
                "{\"password\": \"a b\", \"n\": 1}",
                "{\"password\": \"<secret>\", \"n\": 1}",
            ),
            (
                r#""log": "{\"token\": \"a b\"}""#,
                r#""log": "{\"token\": \"<secret>\"}""#,
            ),
            ("Authorization: Bearer abc def", "Authorization: <secret>"),
            (
                "curl -H 'X: Bearer abcdef123'",
                "curl -H 'X: Bearer <secret>'",
            ),
            (
                "https://bot:pw@git.example/a/b",
                "https://<credentials>@git.example/a/b",
            ),
            (
                "at /Users/mia/x/mia.rs by mia, not miami",
                "at <home>/x/<user>.rs by <user>, not miami",
            ),
            ("mail mia@corp.example.", "mail <user>@corp.example."),
            ("mail noor@corp.example now", "mail <email> now"),
            ("10.1.2.3:8080 refused", "<address> refused"),
            ("xhunter2x", "x<secret>x"),
            ("use ghp_0123456789abcdefghij!", "use <secret>!"),
        ] {
            assert_eq!(clean(text), expected);
        }
        let key = "a\n-----BEGIN RSA PRIVATE KEY-----\nMIIE\n-----END RSA PRIVATE KEY-----\nb\n";
        assert_eq!(clean(key), "a\n<private key>\nb\n");
    }

    #[test]
    fn what_is_needed_to_understand_it_stays() {
        for text in [
            "error[E0433]: cannot find `a::b::c` in scope",
            "intent 0.5.0 (c9d569a) at 2026-12-31T00:00:05Z on 127.0.0.1:4200",
            "assertion `left == right` failed: 12:34:56",
            "sha256:6344b66b91c353d40eb9b65ba62ed3c785b3d0161372384e864a8b025b06610b",
            "products/cli-ux/intents/queue.intent#StartJob/fits",
        ] {
            assert_eq!(clean(text), text);
        }
    }

    #[test]
    fn nothing_goes_into_a_directory_with_files() {
        let dir = crate::test_support::unique_temp_path("problem");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x"), "").unwrap();
        assert!(write(&Private::default(), &[("a", "b".into())], &dir).is_err());
        assert!(!dir.join("a").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
