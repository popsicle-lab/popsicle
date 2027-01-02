//! Machines looked at over SSH, through the real binary on both ends (PDR-037,
//! `cli-ux/ssh-view`). Only the way there is a stand-in: a script called `ssh`
//! that runs what it is given in the home directory of a pretended machine, or
//! fails the way ssh does. No host is contacted and no SSH setting is read.
#![cfg(unix)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// `$FAR/<alias>/mode` says how the connection goes, `$FAR/<alias>/host` which
/// physical machine is pretended: in truth all are this one.
const SSH: &str = r#"#!/bin/sh
printf '%s\n' "$*" >>"$FAR/calls"
while [ "$1" != "--" ]; do shift; done
far="$FAR/$2"; command="$3"
case "$(cat "$far/mode")" in
  up) ;;
  hang) sleep 60; exit 255 ;;
  refused) echo "ssh: connect to host 192.0.2.7 port 22: Connection refused" >&2; exit 255 ;;
  auth) echo "Load key \"/home/me/.ssh/id_private\": error" >&2; echo "me@192.0.2.7: Permission denied (publickey)." >&2; exit 255 ;;
  unknown) echo "Host key verification failed." >&2; exit 255 ;;
  changed) echo "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @" >&2; echo "Host key verification failed." >&2; exit 255 ;;
  lost) printf '{"snapshot":{"protocol":1,'; echo "Connection to 192.0.2.7 closed by remote host." >&2; exit 255 ;;
  newer) echo '{"snapshot":{"protocol":7,"version":"2.0.0"}}'; exit 0 ;;
  garbage) echo "Welcome!"; exit 0 ;;
esac
echo "Last login: today"
env -i HOME="$far" PATH=/usr/bin:/bin:/usr/sbin:/sbin sh -c "$command" >"$far/out.$$"
code=$?
sed -E 's/"host":"[0-9a-f]{64}"/"host":"'"$(cat "$far/host")"'"/' "$far/out.$$"
rm "$far/out.$$"
exit $code
"#;

struct World {
    base: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let mark = self.base.display().to_string();
        let _ = Command::new("pkill").args(["-9", "-f", &mark]).status();
        let _ = Command::new("chmod").args(["-R", "u+rwX", &mark]).status();
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn write(path: &Path, text: &str, mode: u32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
    chmod(path, mode);
}

fn chmod(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn sh(dir: &Path, script: &str) {
    let done = Command::new("sh")
        .args(["-ec", script])
        .current_dir(dir)
        .status();
    assert!(done.unwrap().success(), "{script}");
}

/// Every file below `dir` with its content.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files(&path));
        } else if let Ok(bytes) = std::fs::read(&path) {
            out.insert(path, bytes);
        }
    }
    out
}

fn array(v: &Value) -> Vec<Value> {
    v.as_array()
        .unwrap_or_else(|| panic!("no list: {v}"))
        .clone()
}

impl World {
    fn new(tag: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("ssh-{tag}"));
        std::fs::create_dir_all(&base).unwrap();
        let base = base.canonicalize().unwrap();
        write(&base.join("bin/ssh"), SSH, 0o755);
        std::fs::create_dir_all(base.join("far")).unwrap();
        Self { base }
    }

    fn here(&self) -> PathBuf {
        self.base.join("here")
    }

    fn far(&self, alias: &str) -> PathBuf {
        self.base.join("far").join(alias)
    }

    /// A machine behind `alias`, with popsicle where the installer puts it.
    fn machine(&self, alias: &str, host: char, name: &str) -> PathBuf {
        let far = self.far(alias);
        self.goes(alias, "up");
        write(&far.join("host"), &host.to_string().repeat(64), 0o644);
        let bin = far.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_popsicle"), bin.join("popsicle")).unwrap();
        self.ok(&far, &far, &["machine", "register", "--name", name]);
        far
    }

    fn goes(&self, alias: &str, mode: &str) {
        write(&self.far(alias).join("mode"), mode, 0o644);
    }

    fn calls(&self) -> usize {
        std::fs::read_to_string(self.base.join("far/calls"))
            .unwrap_or_default()
            .lines()
            .count()
    }

    /// `popsicle <args>` by the owner of the home directory `of`.
    fn output(&self, of: &Path, dir: &Path, args: &[&str]) -> (String, String, bool) {
        std::fs::create_dir_all(of).unwrap();
        let path = std::env::var("PATH").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .current_dir(dir)
            .env("HOME", of)
            .env("POPSICLE_HOME", of.join(".popsicle"))
            .env(
                "PATH",
                format!("{}:{path}", self.base.join("bin").display()),
            )
            .env("FAR", self.base.join("far"))
            .env("OUT", &self.base)
            .env("POPSICLE_SSH_TIMEOUT", "3")
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned();
        (text(out.stdout), text(out.stderr), out.status.success())
    }

    fn json(&self, of: &Path, dir: &Path, args: &[&str]) -> (Value, bool) {
        let (out, err, ok) = self.output(of, dir, &[args, &["--format", "json"]].concat());
        let text = out + &err;
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), ok)
    }

    fn ok(&self, of: &Path, dir: &Path, args: &[&str]) -> Value {
        let (v, ok) = self.json(of, dir, args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    /// `popsicle <args>` on this computer, from no project.
    fn mine(&self, args: &[&str]) -> Value {
        std::fs::create_dir_all(self.here()).unwrap();
        self.ok(&self.here(), &self.here(), args)
    }

    fn refused(&self, args: &[&str]) -> Value {
        std::fs::create_dir_all(self.here()).unwrap();
        let (v, ok) = self.json(&self.here(), &self.here(), args);
        assert!(!ok, "popsicle {args:?}: {v}");
        v
    }

    fn text(&self, args: &[&str]) -> String {
        let (out, err, ok) = self.output(&self.here(), &self.here(), args);
        assert!(ok, "popsicle {args:?}: {err}");
        out
    }

    /// `machine add --ssh <alias>` by the owner of `of`, trying again when the
    /// first look only times out under load: a timed-out look registers
    /// nothing, so asking again is what the user would do.
    fn add(&self, of: &Path, dir: &Path, alias: &str) -> Value {
        let mut last = Value::Null;
        for _ in 0..3 {
            let (v, ok) = self.json(of, dir, &["machine", "add", "--ssh", alias]);
            if ok {
                return v;
            }
            let slow = v["message"]
                .as_str()
                .unwrap_or_default()
                .contains("did not answer");
            last = v;
            if !slow {
                break;
            }
        }
        panic!("machine add --ssh {alias}: {last}");
    }

    /// `machine add --ssh <alias>` on this computer, from no project.
    fn add_here(&self, alias: &str) -> Value {
        self.add(&self.here(), &self.here(), alias)
    }

    /// The SSH machine `alias` in `machine list` or `queue list`.
    fn seen(&self, list: &str, alias: &str) -> Value {
        let v = self.mine(&[list, "list"]);
        let all = array(&v["ssh_machines"]);
        let found = all.into_iter().find(|m| m["alias"] == alias);
        found.unwrap_or_else(|| panic!("no {alias}: {v}"))
    }

    /// The project `name` checked out in the home `of`, with a check that takes
    /// until `$OUT/<name>-go` is there. The same `id` is the same project.
    fn project(&self, of: &Path, name: &str, id: &str) -> PathBuf {
        let root = of.join(name);
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        write(
            &root.join(".popsicle/pipelines/gated.pipeline.yaml"),
            "name: gated\ndescription: d\nstages:\n  - name: verify\n    description: d\n    gate: [{check: slow}]\n",
            0o644,
        );
        write(
            &root.join(".popsicle/project.yaml"),
            &format!("workspace_id: {id}\n"),
            0o644,
        );
        self.ok(of, &root, &["init"]);
        let config = root.join(".popsicle/project.yaml");
        let wait = self.base.join(format!("{name}-go"));
        let yaml = std::fs::read_to_string(&config).unwrap()
            + &format!("checks:\n  slow: {{run: 'while [ ! -f {} ]; do sleep 0.1; done', background: true}}\n", wait.display());
        std::fs::write(&config, yaml).unwrap();
        sh(&root, "git init -q -b main; git add -A; git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q -m c");
        self.ok(of, &root, &["machine", "link"]);
        root
    }

    /// Submit the slow check of a new issue.
    fn submit(&self, of: &Path, root: &Path) {
        let create = "issue create --type technical --title t --product demo --pipeline gated";
        let create: Vec<&str> = create.split(' ').collect();
        let key = self.ok(of, root, &create)["key"]
            .as_str()
            .unwrap()
            .to_string();
        let run = self.ok(of, root, &["issue", "start", &key])["run_id"].clone();
        let run = run.as_str().unwrap();
        let (v, _) = self.json(
            of,
            root,
            &["pipeline", "stage", "complete", "verify", "--run", run],
        );
        assert_eq!(v["category"], "pending", "{v}");
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn keys(v: &Value) -> Vec<&str> {
    v.as_object().unwrap().keys().map(String::as_str).collect()
}

/// Two projects, two machines: one runs, one waits, and a third project there
/// is nobody's business here.
#[test]
fn one_list_shows_this_machine_and_those_over_ssh() {
    let w = World::new("lists");
    let here = w.here();
    w.mine(&["machine", "register", "--name", "desk"]);
    w.project(&here, "shop", "WSHOP");
    w.project(&here, "blog", "WBLOG");
    let build = w.machine("build", 'b', "devbox");
    w.machine("lab", 'c', "devbox");
    let shop = w.project(&build, "shop", "WSHOP");
    let blog = w.project(&build, "blog", "WBLOG");
    let secret = w.project(&build, "secret-plan", "WSECRET");
    w.submit(&build, &shop);
    let queue = |w: &World| array(&w.ok(&build, &build, &["queue", "list"])["jobs"]);
    until("the first one runs", || queue(&w)[0]["state"] == "running");
    w.submit(&build, &blog);
    w.submit(&build, &secret);

    for alias in ["build", "lab"] {
        let v = w.add_here(alias);
        assert_eq!(
            (&v["added"], &v["ssh_machine"]["alias"]),
            (&"true".into(), &alias.into())
        );
    }

    let v = w.mine(&["machine", "list"]);
    assert_eq!(
        array(&v["machines"]).len(),
        1,
        "only this machine is ours: {v}"
    );
    assert_eq!(v["machines"][0]["local"], true);
    let (b, l) = (&v["ssh_machines"][0], &v["ssh_machines"][1]);
    assert_eq!(
        (&b["name"], &l["name"]),
        (&"devbox".into(), &"devbox".into())
    );
    assert_ne!(b["identity"], l["identity"], "two machines of one name");
    for m in [b, l] {
        assert_eq!(
            (&m["view_only"], &m["current"]),
            (&true.into(), &true.into())
        );
        assert!(m["local"].is_null() && m["problem"].is_null(), "{m}");
        assert_eq!(m["disk"]["of"], "popsicle_home");
    }
    let others = json!({"queued": 1, "running": 0});
    assert_eq!(
        b["open_jobs"],
        json!({"queued": 1, "running": 1, "other_projects": others})
    );

    let v = w.mine(&["queue", "list"]);
    assert_eq!(v["jobs"], json!([]), "a job elsewhere is no job here");
    let jobs = array(&v["ssh_machines"][0]["jobs"]);
    let brief: Vec<_> = jobs
        .iter()
        .map(|j| (j["project"].as_str().unwrap(), j["state"].as_str().unwrap()))
        .collect();
    assert_eq!(brief, [("shop", "running"), ("blog", "queued")]);
    let (r, id) = (
        jobs[0]["ref"].as_str().unwrap(),
        jobs[0]["id"].as_str().unwrap(),
    );
    assert_eq!(r, format!("build/{id}"));
    assert_eq!(
        jobs[1]["waiting_for"][0]["reasons"][0]["code"],
        "slots_full"
    );

    // Nothing of the third project, and no path, command or process either.
    let all =
        v.to_string() + &w.mine(&["machine", "list"]).to_string() + &w.text(&["queue", "list"]);
    for hidden in [
        "secret-plan",
        "WSECRET",
        "-go",
        "checkouts",
        "\"pid",
        ".popsicle/",
    ] {
        assert!(!all.contains(hidden), "{hidden} in {all}");
    }

    let text = w.text(&["queue", "list"]);
    assert!(
        text.contains("on this machine\nthe queue is empty\non build"),
        "{text}"
    );
    assert!(
        text.contains(r) && text.contains("of other projects 0 running, 1 queued"),
        "{text}"
    );
    let text = w.text(&["machine", "list"]);
    assert!(
        text.contains("none of your projects") && text.contains("GitHub runners"),
        "{text}"
    );
    assert!(!text.contains("idle"), "{text}");

    // Looking is all there is.
    for verb in ["cancel", "retry", "log", "wait", "show"] {
        let e = w.refused(&["queue", verb, r]);
        assert_eq!(e["next"], format!("on build: popsicle queue {verb} {id}"));
    }
    let e = w.refused(&["machine", "pause", "--machine", "build"]);
    assert!(
        e["message"].as_str().unwrap().contains("only be looked at"),
        "{e}"
    );
    assert_eq!(queue(&w)[0]["state"], "running");

    // The check ends there; the next look shows how.
    write(&w.base.join("shop-go"), "", 0o644);
    until("it has passed", || {
        let m = w.seen("queue", "build");
        array(&m["jobs"])
            .iter()
            .any(|j| j["id"] == id && j["outcome"] == "passed")
    });
}

/// The web UI and the CLI say the same.
#[test]
fn the_api_gives_what_the_cli_prints() {
    let w = World::new("api");
    w.mine(&["machine", "register", "--name", "desk"]);
    w.machine("build", 'b', "devbox");
    w.add_here("build");
    let path = std::env::var("PATH").unwrap();
    let mut daemon = Command::new(env!("CARGO_BIN_EXE_popsicle"))
        .args(["serve", "--port", "0"])
        .current_dir(w.here())
        .env("HOME", w.here())
        .env("POPSICLE_HOME", w.here().join(".popsicle"))
        .env("PATH", format!("{}:{path}", w.base.join("bin").display()))
        .env("FAR", w.base.join("far"))
        .env("POPSICLE_SSH_TIMEOUT", "3")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let info = w.here().join(".popsicle/daemon.json");
    until("the daemon is up", || info.is_file());
    std::thread::sleep(Duration::from_millis(300));
    let info: Value = serde_json::from_slice(&std::fs::read(&info).unwrap()).unwrap();
    let get = |path: &str| -> Value {
        let url = format!("{}{path}", info["url"].as_str().unwrap());
        let answer = reqwest::blocking::Client::new()
            .get(url)
            .bearer_auth(info["token"].as_str().unwrap())
            .send();
        answer.unwrap().json().unwrap()
    };
    let before = w.calls();
    for (path, args) in [
        ("/v1/machines", ["machine", "list", "--cached"]),
        ("/v1/queue", ["queue", "list", "--cached"]),
    ] {
        let (a, b) = (get(path), w.mine(&args));
        assert_eq!(a["ssh_machines"], b["ssh_machines"], "{path}");
        assert_eq!(array(&a["ssh_machines"]).len(), 1);
        let none = get(&format!("{path}?ssh=none"));
        assert!(none["ssh_machines"].is_null());
    }
    assert_eq!(w.calls(), before, "a page does not wait for other machines");
    w.goes("build", "refused");
    std::thread::sleep(Duration::from_millis(3100));
    let looked = get("/v1/machines?ssh=look");
    assert_eq!(looked["ssh_machines"][0]["problem"]["code"], "refused");
    assert_eq!(w.calls(), before + 1);
    assert_eq!(
        get("/v1/queue")["ssh_machines"][0]["problem"]["code"],
        "refused"
    );
    assert_eq!(get("/v1/queue?ssh=everything")["category"], "invalid-args");
    daemon.kill().unwrap();
    daemon.wait().unwrap();
}

#[test]
fn a_machine_out_of_sight_keeps_its_jobs_and_comes_back() {
    let w = World::new("lost");
    w.mine(&["machine", "register", "--name", "desk"]);
    let here = w.here();
    w.project(&here, "shop", "WSHOP");
    let build = w.machine("build", 'b', "devbox");
    w.machine("lab", 'c', "lab");
    let shop = w.project(&build, "shop", "WSHOP");
    w.submit(&build, &shop);
    for alias in ["build", "lab"] {
        w.add_here(alias);
    }
    until("it is seen running", || {
        w.seen("queue", "build")["jobs"][0]["state"] == "running"
    });
    let before = w.seen("queue", "build");
    let registry = std::fs::read(here.join(".popsicle/machines.db")).unwrap();
    // What was seen just now is not asked for again.
    std::thread::sleep(Duration::from_millis(3100));
    for (mode, code) in [
        ("refused", "refused"),
        ("auth", "auth_failed"),
        ("unknown", "host_key_unknown"),
        ("changed", "host_key_changed"),
        ("lost", "disconnected"),
        ("newer", "here_too_old"),
        ("garbage", "bad_answer"),
        ("hang", "timeout"),
    ] {
        w.goes("build", mode);
        let started = Instant::now();
        let v = w.mine(&["queue", "list"]);
        assert!(started.elapsed() < Duration::from_secs(8), "{mode}");
        let (b, l) = (&v["ssh_machines"][0], &v["ssh_machines"][1]);
        assert_eq!(
            (&b["problem"]["code"], &b["current"]),
            (&code.into(), &false.into())
        );
        assert!(!b["problem"]["next"].as_str().unwrap().is_empty());
        assert_eq!(l["current"], true, "the other one is not held up by {mode}");
        assert_eq!(v["jobs"], json!([]));
        // What was seen stays what it was: nothing failed and no slot is free.
        assert_eq!(b["seen_at"], before["seen_at"], "{mode}");
        assert_eq!(b["jobs"][0]["state"], "running");
        assert_eq!(b["jobs"][0]["id"], before["jobs"][0]["id"]);
    }
    let same = std::fs::read(here.join(".popsicle/machines.db")).unwrap() == registry;
    assert!(same, "looking is not written into the registry");
    let text = w.text(&["machine", "list", "--cached"]);
    assert!(
        text.contains("out of date") && text.contains("did not answer within 3 seconds"),
        "{text}"
    );

    w.goes("build", "up");
    let back = w.seen("queue", "build");
    assert_eq!(
        (&back["current"], &back["problem"]),
        (&true.into(), &Value::Null)
    );
    assert_ne!(back["seen_at"], before["seen_at"]);
    assert_eq!(
        array(&w.mine(&["machine", "list"])["ssh_machines"]).len(),
        2
    );

    // What ssh printed names keys, accounts and addresses: it is not kept.
    let kept = std::fs::read(here.join(".popsicle/ssh-machines.db")).unwrap();
    let kept = String::from_utf8_lossy(&kept).into_owned();
    for private in ["id_private", "192.0.2.7", "me@"] {
        assert!(!kept.contains(private), "{private}");
    }
}

/// `cli-ux/ssh-view#ShowKeptJobs`: what is here decides what is listed, and
/// never how many jobs there are.
#[test]
fn a_project_gone_from_here_is_counted_while_the_machine_is_out_of_sight() {
    let w = World::new("scope");
    let here = w.here();
    w.mine(&["machine", "register", "--name", "desk"]);
    w.project(&here, "shop", "WSHOP");
    let blog = w.project(&here, "blog", "WBLOG");
    w.mine(&["project", "add", blog.to_str().unwrap()]);
    let build = w.machine("build", 'b', "devbox");
    for (name, id) in [
        ("blog", "WBLOG"),
        ("shop", "WSHOP"),
        ("secret-plan", "WSECRET"),
    ] {
        let root = w.project(&build, name, id);
        w.submit(&build, &root);
    }
    w.add_here("build");
    // `(listed, running, queued, other projects running, and queued)`.
    let numbers = |v: &Value| {
        let (m, n) = (&v["ssh_machines"][0], |v: &Value| v.as_u64().unwrap());
        let (open, jobs) = (&m["open_jobs"], array(&m["jobs"]));
        let others = &open["other_projects"];
        (
            jobs.iter()
                .map(|j| j["project"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
                .join(" "),
            [
                n(&open["running"]),
                n(&open["queued"]),
                n(&others["running"]),
                n(&others["queued"]),
            ],
        )
    };
    let cached = || w.mine(&["queue", "list", "--cached"]);
    until("blog runs", || {
        numbers(&w.mine(&["queue", "list"])) == ("blog shop".into(), [1, 1, 0, 1])
    });

    w.goes("build", "refused");
    std::thread::sleep(Duration::from_millis(3100));
    w.mine(&["queue", "list"]);
    assert_eq!(numbers(&cached()), ("blog shop".into(), [1, 1, 0, 1]));
    let store = here.join(".popsicle/ssh-machines.db");
    let kept = std::fs::read(&store).unwrap();

    // Gone here: not listed, but counted, and looking again adds nothing.
    w.mine(&["project", "remove", "blog", "--purge"]);
    for _ in 0..2 {
        let v = cached();
        assert_eq!(numbers(&v), ("shop".into(), [0, 1, 1, 1]));
        assert_eq!(v["ssh_machines"][0]["current"], false);
        assert!(!v.to_string().contains("blog"), "{v}");
    }
    let machines = w.mine(&["machine", "list", "--cached"]);
    assert_eq!(
        machines["ssh_machines"][0]["open_jobs"],
        cached()["ssh_machines"][0]["open_jobs"]
    );
    let text = w.text(&["queue", "list", "--cached"]);
    assert!(
        text.contains("0 running, 1 queued; of other projects 1 running, 1 queued")
            && text.contains("out of date"),
        "{text}"
    );
    assert!(
        std::fs::read(&store).unwrap() == kept,
        "showing is no change"
    );

    // New here: nothing is made up from what was seen before.
    w.project(&here, "secret-plan", "WSECRET");
    assert_eq!(numbers(&cached()), ("shop".into(), [0, 1, 1, 1]));

    // Seen again, the newest answer is all that counts.
    w.goes("build", "up");
    let v = w.mine(&["queue", "list"]);
    assert_eq!(numbers(&v), ("shop secret-plan".into(), [0, 2, 1, 0]));
    assert_eq!(v["ssh_machines"][0]["current"], true);
}

#[test]
fn slow_machines_are_waited_for_together() {
    let w = World::new("slow");
    for (alias, host) in [("a", 'a'), ("b", 'b'), ("c", 'c')] {
        w.machine(alias, host, alias);
        w.add_here(alias);
    }
    for alias in ["a", "b"] {
        w.goes(alias, "hang");
    }
    std::thread::sleep(Duration::from_millis(3100));
    let started = Instant::now();
    let v = w.mine(&["machine", "list"]);
    assert!(
        started.elapsed() < Duration::from_secs(6),
        "{:?}",
        started.elapsed()
    );
    let current: Vec<_> = array(&v["ssh_machines"])
        .iter()
        .map(|m| m["current"] == true)
        .collect();
    assert_eq!(current, [false, false, true]);
    // Nobody is asked when nobody wants to know.
    let calls = w.calls();
    let started = Instant::now();
    assert_eq!(
        array(&w.mine(&["queue", "list", "--cached"])["ssh_machines"]).len(),
        3
    );
    assert!(w.mine(&["queue", "list", "--local"])["ssh_machines"].is_null());
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(w.calls(), calls);
}

#[test]
fn one_machine_is_listed_once_and_a_changed_one_is_confirmed() {
    let w = World::new("identity");
    w.machine("build", 'b', "devbox");
    w.add_here("build");
    // A second alias of the same machine.
    std::os::unix::fs::symlink(w.far("build"), w.far("build-lan")).unwrap();
    let v = w.add_here("build-lan");
    assert_eq!(
        (&v["added"], &v["ssh_machine"]["alias"]),
        (&"false".into(), &"build".into())
    );
    let v = w.add_here("build");
    assert_eq!(v["added"], "false");
    assert_eq!(
        array(&w.mine(&["machine", "list"])["ssh_machines"]).len(),
        1
    );

    // Now someone else answers.
    let was = w.seen("machine", "build");
    write(&w.far("build").join("host"), &"d".repeat(64), 0o644);
    std::thread::sleep(Duration::from_millis(3100));
    let m = w.seen("machine", "build");
    assert_eq!(
        (&m["problem"]["code"], &m["current"]),
        (&"identity_changed".into(), &false.into())
    );
    assert_eq!(
        (&m["identity"], &m["seen_at"]),
        (&was["identity"], &was["seen_at"])
    );
    let now = m["problem"]["args"]["now"].as_str().unwrap().to_string();
    assert!(m["problem"]["next"]
        .as_str()
        .unwrap()
        .ends_with(&format!("confirm --ssh build --identity {now}")));
    w.refused(&[
        "machine",
        "confirm",
        "--ssh",
        "build",
        "--identity",
        was["identity"].as_str().unwrap(),
    ]);
    assert_eq!(
        w.seen("machine", "build")["current"],
        false,
        "asking again is no consent"
    );
    w.mine(&["machine", "confirm", "--ssh", "build", "--identity", &now]);
    let m = w.seen("machine", "build");
    assert_eq!(
        (&m["identity"], &m["current"]),
        (&now.as_str().into(), &true.into())
    );

    // An alias of this very computer.
    let e = {
        let far = w.far("build");
        let real = storage::machines::host_key(&far.join(".popsicle")).unwrap();
        write(
            &far.join("host"),
            &storage::machines::view_key(&real),
            0o644,
        );
        w.refused(&["machine", "add", "--ssh", "build-lan"])
    };
    assert!(
        e["message"]
            .as_str()
            .unwrap()
            .contains("leads back to this machine"),
        "{e}"
    );

    w.goes("build", "refused");
    assert_eq!(
        w.mine(&["machine", "remove", "--ssh", "build"])["ssh_removed"],
        "build"
    );
    assert!(w.mine(&["machine", "list"])["ssh_machines"].is_null());
    assert_eq!(
        w.refused(&["machine", "remove", "--ssh", "build"])["category"],
        "not-found"
    );
}

#[test]
fn what_cannot_be_looked_at_is_not_added_and_says_what_to_do() {
    let w = World::new("refused");
    let build = w.machine("build", 'b', "devbox");
    // Every refusal asked about here comes back at once; only a machine slow
    // under load times out, and asking again is what the user would do.
    let add = |w: &World| {
        for _ in 0..3 {
            let e = w.refused(&["machine", "add", "--ssh", "build"]);
            let what = e["message"].as_str().unwrap().to_string();
            if !what.contains("did not answer") {
                return (what, e["next"].as_str().unwrap().to_string());
            }
        }
        panic!("build never answered");
    };
    let home = build.join(".popsicle");
    let away = build.join("away");
    std::fs::rename(&home, &away).unwrap();
    let (what, next) = add(&w);
    assert!(what.contains("not registered there"), "{what}");
    assert_eq!(next, "on build: popsicle machine register");
    assert!(!home.exists(), "asking makes nothing there");
    std::fs::rename(&away, &home).unwrap();

    chmod(&home.join("machines.db"), 0o000);
    assert!(add(&w).0.contains("cannot read the machine registry"));
    chmod(&home.join("machines.db"), 0o644);

    let binary = build.join(".local/bin/popsicle");
    std::fs::remove_file(&binary).unwrap();
    assert!(add(&w).0.contains("is not installed on build"));
    // What 0.15.0 says to a command it does not know.
    let old = "#!/bin/sh\necho '{\"category\":\"invalid-args\",\"message\":\"unknown machine subcommand\"}' >&2\nexit 2\n";
    write(&binary, old, 0o755);
    let (what, next) = add(&w);
    assert!(what.contains("0.15.0 and older"), "{what}");
    assert_eq!(next, "on build: upgrade popsicle");
    w.goes("build", "newer");
    assert!(add(&w).1.contains("on this computer: upgrade popsicle"));
    w.goes("build", "auth");
    assert!(add(&w).1.contains("ssh-agent"));

    let calls = w.calls();
    for bad in ["me@build", "-oProxyCommand=touch x", "build; rm"] {
        let (_, _, ok) = w.output(&w.here(), &w.here(), &["machine", "add", "--ssh", bad]);
        assert!(!ok, "{bad}");
    }
    assert_eq!(w.calls(), calls);
    assert!(w.mine(&["machine", "list"])["ssh_machines"].is_null());
}

/// `cli-ux/ssh-view#AnswerSnapshot`: one hop, and not a byte changes.
#[test]
fn looking_changes_nothing_there_and_goes_no_further() {
    let w = World::new("readonly");
    let build = w.machine("build", 'b', "devbox");
    w.machine("beyond", 'e', "beyond");
    w.add(&build, &build, "beyond");
    let before = files(&build);
    let calls = w.calls();
    w.add_here("build");
    let v = w.mine(&["machine", "list"]).to_string() + &w.mine(&["queue", "list"]).to_string();
    assert!(!v.contains("beyond"), "{v}");
    assert!(w.calls() > calls);
    let asked = std::fs::read_to_string(w.base.join("far/calls")).unwrap();
    assert!(!asked.lines().skip(calls).any(|l| l.contains("beyond")));
    assert!(files(&build) == before, "the other machine's files changed");

    // Where nothing can be written it answers all the same.
    chmod(&build.join(".popsicle/machines.db"), 0o400);
    chmod(&build.join(".popsicle"), 0o500);
    std::thread::sleep(Duration::from_millis(3100));
    assert_eq!(w.seen("machine", "build")["current"], true);
    chmod(&build.join(".popsicle"), 0o700);

    // Here nothing can be kept: it is shown, and said.
    let store = w.here().join(".popsicle/ssh-machines.db");
    chmod(&store, 0o400);
    std::thread::sleep(Duration::from_millis(3100));
    let v = w.mine(&["queue", "list"]);
    assert_eq!(v["ssh_machines"][0]["current"], true);
    assert!(
        v["ssh_error"]
            .as_str()
            .unwrap()
            .contains("could not be kept"),
        "{v}"
    );
}

/// Who never adds a machine notices nothing.
#[test]
fn without_any_the_lists_are_what_they_were() {
    let w = World::new("none");
    let home = w.here();
    let shop = {
        w.mine(&["machine", "register", "--name", "desk"]);
        w.project(&home, "shop", "WSHOP")
    };
    let v = w.ok(&home, &shop, &["machine", "list"]);
    assert_eq!(keys(&v), ["machines", "next", "project", "status"]);
    let v = w.ok(&home, &shop, &["queue", "list"]);
    assert_eq!(keys(&v), ["jobs", "more", "next", "status"]);
    assert_eq!(w.text(&["queue", "list"]), "the queue is empty\n");
    let text = w.text(&["machine", "list"]);
    assert!(
        text.starts_with("desk (") && !text.contains("SSH"),
        "{text}"
    );
    assert_eq!(w.calls(), 0);
    assert!(!home.join(".popsicle/ssh-machines.db").exists());
}
