//! Team mode through the real binary (ADR-042): two `POPSICLE_HOME`s play two
//! machines sharing one workspace on a test host. CollabI14–I18.

use std::path::{Path, PathBuf};
use std::process::Command;

use api_spec::test_host::TestHost;
use serde_json::Value;

const TOKEN: &str = "team-test-token";

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_popsicle")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = cli_ux::test_support::unique_temp_path(&format!("team-{tag}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// One machine: a checkout and its own `POPSICLE_HOME`.
struct Machine {
    root: PathBuf,
    home: PathBuf,
}

impl Machine {
    fn run(&self, args: &[&str]) -> (Value, i32) {
        let out = Command::new(bin())
            .args(args)
            .arg("--format")
            .arg("json")
            .current_dir(&self.root)
            .env("POPSICLE_HOME", &self.home)
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .env_remove("POPSICLE_TEAM_TOKEN")
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let v = serde_json::from_str(text.trim()).unwrap_or(Value::String(text));
        (v, out.status.code().unwrap_or(-1))
    }

    fn ok(&self, args: &[&str]) -> Value {
        let (v, code) = self.run(args);
        assert_eq!(code, 0, "{args:?}: {v}");
        v
    }

    fn state_dir(&self) -> PathBuf {
        let yaml = std::fs::read_to_string(self.root.join(".popsicle/project.yaml")).unwrap();
        let id = yaml
            .lines()
            .find_map(|l| l.strip_prefix("workspace_id:"))
            .unwrap()
            .trim()
            .trim_matches('"')
            .to_string();
        self.home.join("workspaces").join(id)
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(e.file_name());
        if e.path().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), target).unwrap();
        }
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str()
        .map(str::to_string)
        .unwrap_or_else(|| v[k].to_string())
}

fn two_machines(host: &TestHost) -> (Machine, Machine) {
    let a = Machine {
        root: temp_dir("a").join("repo"),
        home: temp_dir("a-home"),
    };
    std::fs::create_dir_all(a.root.join("products/demo")).unwrap();
    std::fs::create_dir_all(a.root.join(".popsicle/pipelines")).unwrap();
    std::fs::write(
        a.root.join(".popsicle/pipelines/team-flow.pipeline.yaml"),
        "name: team-flow\ndescription: a documented stage then an open one\nstages:\n  - name: write\n    description: write a record\n    skill: arch-debate\n  - name: ship\n    description: second\n    depends_on: [write]\n",
    )
    .unwrap();
    a.ok(&["init"]);
    let cfg = a.root.join(".popsicle/project.yaml");
    let yaml = std::fs::read_to_string(&cfg)
        .unwrap()
        .replace("  approval_mode: manual\n", "  approval_mode: auto\n");
    std::fs::write(&cfg, yaml).unwrap();
    // Machine B clones the same repository (same workspace_id).
    let b = Machine {
        root: temp_dir("b").join("repo"),
        home: temp_dir("b-home"),
    };
    copy_dir(&a.root, &b.root);
    b.ok(&["init"]);
    for m in [&a, &b] {
        let v = m.ok(&["team", "connect", &host.url, "--token", TOKEN]);
        assert_eq!(s(&v, "mode"), "team", "{v}");
    }
    (a, b)
}

fn new_issue(m: &Machine) -> String {
    let args = "issue create --type technical --title t --product demo --pipeline team-flow";
    s(&m.ok(&args.split(' ').collect::<Vec<_>>()), "key")
}

/// How many requests `args` takes, and that it works.
fn requests(m: &Machine, args: &[&str]) -> u32 {
    let out = Command::new(bin())
        .args(args)
        .current_dir(&m.root)
        .env("POPSICLE_HOME", &m.home)
        .env("POPSICLE_TEAM_TRACE", "1")
        .env_remove("POPSICLE_PROJECT")
        .env_remove("POPSICLE_SESSION")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {err}");
    err.split("popsicle team: ")
        .nth(1)
        .and_then(|t| t.split(' ').next()?.parse().ok())
        .unwrap_or_else(|| panic!("no count in {err}"))
}

/// PDR-030: two machines change topics at the same moment. Nothing is lost,
/// and no issue ends up in two of them.
#[test]
fn topics_changed_on_both_machines_hold_their_rules() {
    let host = TestHost::start(TOKEN);
    let (a, b) = two_machines(&host);
    let keys: Vec<String> = (0..8).map(|_| new_issue(&a)).collect();
    let create = |title: &str| s(&a.ok(&["topic", "create", title])["topic"], "id");
    let (one, two) = (create("one"), create("two"));
    std::thread::scope(|sc| {
        for (m, part) in [(&a, &keys[..3]), (&b, &keys[3..6])] {
            let one = &one;
            sc.spawn(move || {
                for key in part {
                    m.ok(&["topic", "add", one, "--issue", key]);
                }
            });
        }
    });
    let members = |m: &Machine, id: &str| -> Vec<String> {
        let topic = m.ok(&["topic", "show", id])["topic"].clone();
        let all = topic["members"].as_array().unwrap();
        let mut keys: Vec<String> = all.iter().map(|m| s(m, "issue")).collect();
        keys.sort();
        keys
    };
    for m in [&a, &b] {
        assert_eq!(members(m, &one), keys[..6]);
    }

    // The same issue into two topics: one of them gets it.
    let (x, y) = std::thread::scope(|sc| {
        let key = &keys[6];
        let join = |m, id| move || Machine::run(m, &["topic", "add", id, "--issue", key]).1;
        let (x, y) = (sc.spawn(join(&a, &one)), sc.spawn(join(&b, &two)));
        (x.join().unwrap(), y.join().unwrap())
    });
    assert_eq!([x, y].iter().filter(|c| **c == 0).count(), 1);
    let times = [&one, &two].map(|id| members(&b, id).contains(&keys[6]));
    assert_ne!(times[0], times[1]);

    // Each waits for the other: one of them is refused.
    let (x, y) = std::thread::scope(|sc| {
        let wait = |m, k, on| move || Machine::run(m, &["issue", "depend", k, "--on", on]).1;
        let x = sc.spawn(wait(&a, &keys[0], &keys[7]));
        let y = sc.spawn(wait(&b, &keys[7], &keys[0]));
        (x.join().unwrap(), y.join().unwrap())
    });
    assert_eq!([x, y].iter().filter(|c| **c == 0).count(), 1);
    assert!(!a.state_dir().join("artifacts/_topics").exists());
}

/// PDR-029 Decision 7, now for questions: changes to different things are
/// both kept; the same thing set to two values is left to a person.
#[test]
fn a_question_changed_on_both_machines_is_merged() {
    let host = TestHost::start(TOKEN);
    let (a, b) = two_machines(&host);
    let asked = a.ok(&["decision", "ask", "why?", "--option", "x"]);
    let id = s(&asked["decision"], "id");
    let rel = format!("artifacts/_decisions/{id}.json");
    let file = |m: &Machine| m.state_dir().join(&rel);
    let read = |m: &Machine| -> Value {
        serde_json::from_slice(&std::fs::read(file(m)).unwrap()).unwrap()
    };
    b.ok(&["decision", "list"]);
    let edit = |m: &Machine, k: &str, v: Value| {
        let mut all = read(m);
        all[k] = v;
        std::fs::write(file(m), all.to_string()).unwrap();
    };
    let sync = |m: &Machine| m.ok(&["issue", "list"]);
    edit(&b, "context", "more".into());
    edit(&a, "options", serde_json::json!(["x", "y"]));
    sync(&a);
    sync(&b);
    sync(&a);
    for m in [&a, &b] {
        assert_eq!(read(m)["context"], "more");
        assert_eq!(read(m)["options"], serde_json::json!(["x", "y"]));
    }

    edit(&b, "question", "b".into());
    edit(&a, "question", "a".into());
    sync(&a);
    let (v, code) = b.run(&["issue", "list"]);
    assert_ne!(code, 0);
    assert!(v.to_string().contains("sync-conflict"), "{v}");
    assert_eq!(read(&b)["question"], "b", "not overwritten");
    b.ok(&["team", "resolve", &rel, "--keep", "theirs"]);
    assert_eq!(read(&b)["question"], "a");
    sync(&b);
}

/// PDR-029: what has not changed is not asked for again, what has is seen at
/// once, and nothing is answered while the host is away.
#[test]
fn unchanged_state_takes_one_request_and_is_never_outdated() {
    let host = TestHost::start(TOKEN);
    let (a, b) = two_machines(&host);
    let key = new_issue(&a);
    let list = ["issue", "list"];
    requests(&b, &list);
    assert_eq!(requests(&b, &list), 1, "only the version");
    a.ok(&["issue", "edit", &key, "--title", "changed"]);
    assert_eq!(b.ok(&list)["issues"][0]["title"], "changed");
    assert_eq!(requests(&b, &list), 1);

    // A machine that starts over gets every file; later ones only what is new.
    let run = s(&a.ok(&["issue", "start", &key]), "run_id");
    let dir = a.state_dir().join("artifacts").join(&run);
    std::fs::create_dir_all(&dir).unwrap();
    for n in 0..300 {
        std::fs::write(dir.join(format!("f{n}.txt")), format!("text {n}")).unwrap();
    }
    a.ok(&list);
    b.ok(&list);
    let there = b.state_dir().join("artifacts").join(&run);
    for n in 0..300 {
        let text = std::fs::read_to_string(there.join(format!("f{n}.txt"))).unwrap();
        assert_eq!(text, format!("text {n}"));
    }
    // Interrupted before it could note what it had: nothing is fetched twice.
    std::fs::remove_file(b.state_dir().join("sync.json")).unwrap();
    std::fs::remove_file(b.state_dir().join("sync.version")).unwrap();
    std::fs::remove_file(there.join("f7.txt")).unwrap();
    assert_eq!(requests(&b, &list), 3, "version, list of files, one file");
    assert!(there.join("f7.txt").exists());

    drop(host);
    let (v, code) = b.run(&list);
    assert_ne!(code, 0, "{v}");
    assert!(v.to_string().contains("team-unreachable"), "{v}");
}

/// PDR-029 Decision 10: the directory of a run is on the machine it was
/// started on.
#[test]
fn a_run_on_another_machine_is_not_offered_here() {
    let host = TestHost::start(TOKEN);
    let (a, b) = two_machines(&host);
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "-A"],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "one",
        ],
    ] {
        let git = Command::new("git").args(args).current_dir(&a.root).status();
        assert!(git.unwrap().success());
    }
    let key = new_issue(&a);
    let run = s(&a.ok(&["issue", "start", &key, "--worktree"]), "run_id");
    let here = a.ok(&["next"])["next_work"].clone();
    assert_eq!(here["offer"]["run_id"], run.as_str(), "{here}");
    assert_eq!(here["offer"]["reason"]["code"], "under_way");
    // Another directory layout, as on another machine.
    std::fs::rename(
        a.root.with_file_name("repo.wt"),
        a.root.with_file_name("moved"),
    )
    .unwrap();
    let there = b.ok(&["next"])["next_work"].clone();
    assert_eq!(there["answer"], "wait", "{there}");
    let why = &there["waiting"][0]["reason"];
    assert_eq!(why["code"], "elsewhere");
    assert!(s(&why["args"], "path").ends_with(&key), "{there}");
}

/// PDR-021 Decision 6: the second machine never installed the pack; its
/// content comes with the state and is used only when it is what was locked.
#[test]
fn a_teammate_gets_the_pack_a_run_is_locked_to() {
    let host = TestHost::start(TOKEN);
    let (a, b) = two_machines(&host);
    let src = temp_dir("pack");
    let write = |rel: &str, text: &str| {
        let path = src.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("module.yaml", "name: tiny\nversion: \"1\"\n");
    write(
        "pipelines/jot.pipeline.yaml",
        "name: jot\ndescription: d\nstages:\n  - {name: note, skill: jotter, description: d}\n",
    );
    write(
        "skills/jotter/skill.yaml",
        "name: jotter\nworkflow: {initial: a, states: {a: {transitions: []}}}\n",
    );
    write("skills/jotter/guide.md", "# Jot\n\nOnly here.\n");
    a.ok(&["pack", "install", src.to_str().unwrap()]);
    a.ok(&["pack", "use", "tiny"]);
    let start = || {
        let create = [
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "t",
            "--product",
            "demo",
            "--pipeline",
            "jot",
        ];
        let key = s(&a.ok(&create), "key");
        s(&a.ok(&["issue", "start", &key]), "run_id")
    };
    let run = start();
    std::fs::remove_dir_all(&src).unwrap();
    let next = b.ok(&["pipeline", "next", "--run", &run]);
    let text = s(&next["skills"][0], "instructions");
    assert!(text.contains("Only here."), "{next}");
    // The project's choice is the team's.
    assert_eq!(b.ok(&["pack", "list"])["selected"]["name"], "tiny");

    // A shared copy that is not what was locked is not used.
    std::fs::remove_dir_all(b.home.join("packs/tiny")).unwrap();
    let digest = s(&next["pack"], "digest");
    let shared = format!("artifacts/_packs/content/tiny/{}", &digest[..16]);
    let guide = b.state_dir().join(shared).join("skills/jotter/guide.md");
    std::fs::write(guide, "# Changed\n").unwrap();
    let (v, code) = b.run(&["pipeline", "next", "--run", &run]);
    assert_ne!(code, 0);
    assert_eq!(s(&v, "category"), "pack", "{v}");
}

#[test]
fn two_machines_share_numbers_runs_and_documents() {
    let host = TestHost::start(TOKEN);
    let (a, b) = two_machines(&host);
    assert!(
        !a.state_dir().join("state.db").exists(),
        "local db left in use"
    );

    // CollabI15: both machines create issues at once; numbers never collide.
    let create = |m: &Machine, i: usize| {
        m.ok(&[
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            &format!("t{i}"),
            "--product",
            "demo",
            "--pipeline",
            "team-flow",
        ])
    };
    let keys: Vec<String> = std::thread::scope(|sc| {
        let ha = sc.spawn(|| (0..4).map(|i| s(&create(&a, i), "key")).collect::<Vec<_>>());
        let hb = sc.spawn(|| (4..8).map(|i| s(&create(&b, i), "key")).collect::<Vec<_>>());
        let mut k = ha.join().unwrap();
        k.extend(hb.join().unwrap());
        k
    });
    let distinct: std::collections::BTreeSet<_> = keys.iter().collect();
    assert_eq!(distinct.len(), 8, "{keys:?}");
    assert_eq!(s(&b.ok(&["issue", "list"]), "count"), "8");

    // A starts a run and writes the stage document; B reads it.
    let run = s(&a.ok(&["issue", "start", &keys[0]]), "run_id");
    a.ok(&[
        "doc",
        "create",
        "arch-debate",
        "--title",
        "shared record",
        "--run",
        &run,
    ]);
    let listed = b.ok(&["doc", "list", "--run", &run]);
    let b_doc = PathBuf::from(s(&listed["docs"][0], "file_path"));
    assert!(b_doc.starts_with(b.state_dir()), "{}", b_doc.display());
    let a_doc = a
        .state_dir()
        .join(b_doc.strip_prefix(b.state_dir()).unwrap());
    assert_eq!(
        std::fs::read_to_string(&a_doc).unwrap(),
        std::fs::read_to_string(&b_doc).unwrap()
    );

    // CollabI18: both edit the document; the second machine to sync gets a
    // conflict instead of losing either side.
    let original = std::fs::read_to_string(&a_doc).unwrap();
    std::fs::write(&b_doc, format!("{original}\nfrom B\n")).unwrap();
    b.ok(&["issue", "list"]);
    std::fs::write(&a_doc, format!("{original}\nfrom A\n")).unwrap();
    let (v, code) = a.run(&["issue", "list"]);
    assert_ne!(code, 0);
    assert_eq!(s(&v, "category"), "sync-conflict", "{v}");
    let theirs = PathBuf::from(format!("{}.theirs", a_doc.display()));
    assert!(std::fs::read_to_string(&theirs).unwrap().contains("from B"));
    assert!(std::fs::read_to_string(&a_doc).unwrap().contains("from A"));
    let rel = a_doc
        .strip_prefix(a.state_dir())
        .unwrap()
        .display()
        .to_string();
    a.ok(&["team", "resolve", &rel, "--keep", "mine"]);
    assert!(!theirs.exists());
    a.ok(&["issue", "list"]);
    b.ok(&["issue", "list"]);
    assert!(std::fs::read_to_string(&b_doc).unwrap().contains("from A"));

    // B fills the document and completes the stage A started; A sees both.
    let doc_id = s(&listed["docs"][0], "id");
    let current = std::fs::read_to_string(&b_doc).unwrap();
    let front = &current[..current[3..].find("---").unwrap() + 6];
    assert!(front.contains(&doc_id), "{front}");
    let body = "\n# Record\n\n## Topic\n\nWhere state lives.\n\n## Participants\n\n- client\n- host\n\n## Phase 1\n\nProblem.\n\n## Phase 2\n\nOptions.\n\n## Phase 3\n\nTrade-offs.\n\n## Phase 4\n\nConverge.\n\n## Decision\n\nClient engine, host state.\n\n## Setup Checklist\n\n- [x] topic\n\n## Phase Coverage\n\n- [x] phases\n\n## Output Checklist\n\n- [x] decision\n";
    std::fs::write(&b_doc, format!("{front}{body}")).unwrap();
    b.ok(&[
        "pipeline",
        "stage",
        "complete",
        "write",
        "--run",
        &run,
        "--confirm",
    ]);
    let status = a.ok(&["pipeline", "status", "--run", &run]);
    assert_eq!(s(&status, "current_stage"), "ship", "{status}");
    assert!(std::fs::read_to_string(&a_doc)
        .unwrap()
        .contains("Client engine, host state."));
    assert_eq!(s(&a.ok(&["team", "status"]), "reachable"), "true");
}

/// Regression (PROJ-126): editing a file this machine just uploaded is not a
/// conflict; the edit reaches the other machine.
#[test]
fn editing_own_upload_is_not_a_conflict() {
    let host = TestHost::start(TOKEN);
    let (a, b) = two_machines(&host);
    let key = s(
        &a.ok(&[
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "own",
            "--product",
            "demo",
            "--pipeline",
            "team-flow",
        ]),
        "key",
    );
    let run = s(&a.ok(&["issue", "start", &key]), "run_id");
    // Edit right after `doc create` uploaded the template, with no command
    // in between (that one would pull and move the cursor past the upload).
    let id = s(
        &a.ok(&[
            "doc",
            "create",
            "arch-debate",
            "--title",
            "mine",
            "--run",
            &run,
        ]),
        "id",
    );
    let a_doc = a
        .state_dir()
        .join("artifacts")
        .join(&run)
        .join(format!("{id}.arch-debate.md"));
    assert!(a_doc.is_file(), "{}", a_doc.display());
    let edited = format!(
        "{}\nedited on A\n",
        std::fs::read_to_string(&a_doc).unwrap()
    );
    std::fs::write(&a_doc, &edited).unwrap();
    a.ok(&["issue", "list"]);
    a.ok(&["issue", "list"]);
    let b_doc = b
        .state_dir()
        .join(a_doc.strip_prefix(a.state_dir()).unwrap());
    b.ok(&["issue", "list"]);
    assert_eq!(std::fs::read_to_string(&b_doc).unwrap(), edited);
}

/// Regression (PROJ-127): commands running at once on one machine (the web
/// UI's parallel requests, several agents) all sync without I/O errors.
#[test]
fn parallel_commands_sync_without_errors() {
    let host = TestHost::start(TOKEN);
    let (a, _b) = two_machines(&host);
    let key = s(
        &a.ok(&[
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "par",
            "--product",
            "demo",
            "--pipeline",
            "team-flow",
        ]),
        "key",
    );
    let run = s(&a.ok(&["issue", "start", &key]), "run_id");
    a.ok(&[
        "doc",
        "create",
        "arch-debate",
        "--title",
        "x",
        "--run",
        &run,
    ]);
    let codes: Vec<(i32, String)> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..12)
            .map(|_| {
                sc.spawn(|| {
                    let (v, code) = a.run(&["issue", "list"]);
                    (code, v.to_string())
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let failed: Vec<_> = codes.iter().filter(|(c, _)| *c != 0).collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn unreachable_host_fails_closed() {
    let host = TestHost::start(TOKEN);
    let (a, _b) = two_machines(&host);
    a.ok(&[
        "issue",
        "create",
        "--type",
        "technical",
        "--title",
        "x",
        "--product",
        "demo",
    ]);
    drop(host);
    let (v, code) = a.run(&["issue", "list"]);
    assert_ne!(code, 0);
    assert_eq!(s(&v, "category"), "team-unreachable", "{v}");
    assert!(s(&v, "next").contains("ssh -N -L"), "{v}");
    let (v, _) = a.run(&[
        "issue",
        "create",
        "--type",
        "technical",
        "--title",
        "y",
        "--product",
        "demo",
    ]);
    assert_eq!(s(&v, "category"), "team-unreachable", "{v}");
    assert!(!a.state_dir().join("state.db").exists(), "wrote a local db");
    let (v, code) = a.run(&["team", "status"]);
    assert_ne!(code, 0);
    assert_eq!(s(&v, "reachable"), "false", "{v}");
}

#[test]
fn connect_refuses_to_strand_local_state() {
    let host = TestHost::start(TOKEN);
    let m = Machine {
        root: temp_dir("strand").join("repo"),
        home: temp_dir("strand-home"),
    };
    std::fs::create_dir_all(m.root.join("products/demo")).unwrap();
    m.ok(&["init"]);
    m.ok(&[
        "issue",
        "create",
        "--type",
        "technical",
        "--title",
        "local",
        "--product",
        "demo",
    ]);
    let (v, code) = m.run(&["team", "connect", &host.url, "--token", TOKEN]);
    assert_ne!(code, 0);
    assert_eq!(s(&v, "category"), "team-import-required", "{v}");
    assert!(m.state_dir().join("state.db").exists());
    assert_eq!(s(&m.ok(&["team", "status"]), "mode"), "personal");
}

/// Round trips per command on a copy of a real workspace:
/// `POPSICLE_TEAM_PROFILE=<state dir> cargo test -p cli-ux --test team_mode profile -- --ignored --nocapture`.
#[test]
#[ignore]
fn profile_round_trips() {
    let Some(src) = std::env::var_os("POPSICLE_TEAM_PROFILE") else {
        return;
    };
    let src = PathBuf::from(src);
    let host = TestHost::start(TOKEN);
    let ws_id = src.file_name().unwrap().to_string_lossy().to_string();
    let target = host.data_dir.join("workspaces").join(&ws_id);
    std::fs::create_dir_all(&target).unwrap();
    std::fs::copy(src.join("state.db"), target.join("state.db")).unwrap();
    let repo = std::env::var("POPSICLE_TEAM_PROFILE_REPO").unwrap();
    let m = Machine {
        root: PathBuf::from(repo),
        home: temp_dir("profile-home"),
    };
    m.ok(&["init"]);
    m.ok(&["team", "connect", &host.url, "--token", TOKEN]);
    let created = m.ok(&[
        "issue",
        "create",
        "--type",
        "technical",
        "--title",
        "profile",
        "--product",
        "cli-ux",
        "--pipeline",
        "feature-spec",
    ]);
    let key = s(&created, "key");
    let run = s(&m.ok(&["issue", "start", &key]), "run_id");
    for args in [
        vec!["issue", "list"],
        vec!["issue", "show", "PROJ-100"],
        vec!["context"],
        vec!["doctor"],
        vec![
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "p2",
            "--product",
            "cli-ux",
        ],
        vec!["pipeline", "next", "--run", &run],
        vec!["doc", "create", "prd-writer", "--title", "x", "--run", &run],
        vec!["doc", "check", "doc-1"],
        vec!["pipeline", "status", "--run", &run],
    ] {
        let started = std::time::Instant::now();
        let out = Command::new(bin())
            .args(&args)
            .arg("--format")
            .arg("json")
            .current_dir(&m.root)
            .env("POPSICLE_HOME", &m.home)
            .env("POPSICLE_TEAM_TRACE", "1")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err
            .lines()
            .find(|l| l.starts_with("popsicle team:"))
            .unwrap_or("");
        println!(
            "{args:?}: {line} in {:?} (exit {:?})",
            started.elapsed(),
            out.status.code()
        );
    }
}
