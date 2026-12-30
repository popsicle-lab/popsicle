//! Packs, run locks and work orders through the real binary (PDR-021,
//! `cli-ux/pack`). No project here has skill files of its own.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Home {
    base: PathBuf,
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Home {
    fn new(tag: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path(&format!("packs-{tag}"));
        std::fs::create_dir_all(&base).unwrap();
        Self {
            base: base.canonicalize().unwrap(),
        }
    }

    fn project(&self, name: &str) -> PathBuf {
        let root = self.base.join(name);
        std::fs::create_dir_all(root.join("products/demo")).unwrap();
        self.ok(&root, &["init"]);
        root
    }

    fn output(&self, dir: &Path, args: &[&str]) -> (String, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .current_dir(dir)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env_remove("POPSICLE_PROJECT")
            .env_remove("POPSICLE_SESSION")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        (text, out.status.success())
    }

    fn run(&self, dir: &Path, args: &[&str]) -> (Value, bool) {
        let (text, ok) = self.output(dir, &[args, &["--format", "json"]].concat());
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), ok)
    }

    fn ok(&self, dir: &Path, args: &[&str]) -> Value {
        let (v, ok) = self.run(dir, args);
        assert!(ok, "popsicle {args:?}: {v}");
        v
    }

    fn fails(&self, dir: &Path, args: &[&str]) -> String {
        let (v, ok) = self.run(dir, args);
        assert!(!ok, "popsicle {args:?} should fail: {v}");
        assert_eq!(v["category"], "pack", "{v}");
        v["message"].as_str().unwrap().to_string()
    }

    /// A pack with one skill and one pipeline of one stage.
    fn write_pack(&self, version: &str, text: &str, extra: &str) -> PathBuf {
        let dir = self.base.join("tiny-src");
        let skill = dir.join("skills/note-taker");
        std::fs::create_dir_all(skill.join("templates")).unwrap();
        std::fs::create_dir_all(dir.join("pipelines")).unwrap();
        let write = |rel: &str, text: String| std::fs::write(dir.join(rel), text).unwrap();
        write(
            "module.yaml",
            format!("name: tiny\nversion: \"{version}\"\ndefault_pipelines: {{technical: jot}}\n{extra}"),
        );
        write(
            "pipelines/jot.pipeline.yaml",
            "name: jot\ndescription: write one note\nstages:\n  - name: note\n    skill: note-taker\n    description: write it\n".into(),
        );
        write(
            "skills/note-taker/skill.yaml",
            "name: note-taker\nartifacts:\n  - type: note\n    template: templates/note.md\nworkflow:\n  initial: drafting\n  states:\n    drafting:\n      transitions: []\nprompts:\n  drafting: |\n    Write it down.\n".into(),
        );
        write("skills/note-taker/guide.md", format!("# Notes\n\n{text}\n"));
        write(
            "skills/note-taker/templates/note.md",
            "# Note\n\n## What\n\n{what}\n".into(),
        );
        dir
    }

    fn start(&self, root: &Path, extra: &[&str]) -> (String, String) {
        let create = [
            "issue",
            "create",
            "--type",
            "technical",
            "--title",
            "t",
            "--product",
            "demo",
        ];
        let key = self.ok(root, &[&create, extra].concat())["key"].clone();
        let key = key.as_str().unwrap().to_string();
        let run = self.ok(root, &["issue", "start", &key])["run_id"].clone();
        (key, run.as_str().unwrap().to_string())
    }

    fn installed_dir(&self, digest: &Value) -> PathBuf {
        let digest = digest.as_str().unwrap();
        self.base.join("home/packs/tiny").join(&digest[..16])
    }
}

fn instructions(v: &Value) -> String {
    v["skills"][0]["instructions"].as_str().unwrap().to_string()
}

/// `DeliverStep`: a project without any skill file gets the whole step.
#[test]
fn the_work_order_needs_no_other_file() {
    let h = Home::new("order");
    let root = h.project("a");
    let (key, run) = h.start(
        &root,
        &["--pipeline", "feature-spec", "--description", "为什么做"],
    );
    assert!(!root.join("intent-coder").exists());
    let v = h.ok(&root, &["pipeline", "next", "--run", &run]);
    assert_eq!(v["skills"][0]["name"], "prd-writer");
    let text = instructions(&v);
    assert!(text.contains("## "), "{text}");
    assert_eq!(v["goal"]["issue"], key.as_str());
    assert_eq!(v["goal"]["description"], "为什么做");
    let forbidden = v["bounds"]["may_not_change"].to_string();
    assert!(forbidden.contains("bind.toml"), "{forbidden}");
    assert_eq!(v["pack"]["name"], "intent-coder");
    assert_eq!(v["pack"]["digest"].as_str().unwrap().len(), 64);
    assert!(v["deliver"].as_array().unwrap().len() >= 3, "{v}");

    // Every section and every listed document can be read.
    for title in v["skills"][0]["sections"].as_array().unwrap() {
        let title = title.as_str().unwrap();
        h.ok(
            &root,
            &["pipeline", "read", "--run", &run, "--section", title],
        );
    }
    for doc in v["skills"][0]["readable"].as_array().unwrap() {
        let doc = doc.as_str().unwrap();
        h.ok(&root, &["pipeline", "read", "--run", &run, "--doc", doc]);
    }
    for outside in [
        "../../module.yaml",
        "/../../../global.json",
        "/etc/hosts",
        "nope.md",
    ] {
        let why = h.fails(
            &root,
            &["pipeline", "read", "--run", &run, "--doc", outside],
        );
        assert!(why.contains("no document"), "{why}");
    }
    let (text, ok) = h.output(&root, &["pipeline", "next", "--run", &run]);
    assert!(ok && text.contains("## Instructions: prd-writer") && text.contains("为什么做"));

    // Recorded in the state db: which step, from which content.
    let has = |bytes: &[u8], what: &str| bytes.windows(what.len()).any(|w| w == what.as_bytes());
    let digest = v["pack"]["digest"].as_str().unwrap();
    let delivered = walk(&h.base.join("home/workspaces"))
        .iter()
        .filter_map(|p| std::fs::read(p).ok())
        .any(|b| has(&b, "popsicle.step.deliver") && has(&b, digest));
    assert!(delivered, "what was handed out is recorded");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            out.extend(walk(&e.path()));
        } else {
            out.push(e.path());
        }
    }
    out
}

/// `LockPack`, `OpenLockedPack/used`: another process without changing the
/// engine, and a new version that leaves the run under way alone.
#[test]
fn a_tiny_pack_works_and_an_upgrade_does_not_touch_a_run() {
    let h = Home::new("upgrade");
    let root = h.project("a");
    let src = h.write_pack("1.0.0", "First edition.", "");
    let src = src.to_str().unwrap();
    h.ok(&root, &["pack", "install", src]);
    // Installing chooses nothing.
    assert_eq!(
        h.ok(&root, &["pack", "list"])["selected"]["name"],
        "intent-coder"
    );
    h.ok(&root, &["pack", "use", "tiny"]);
    let (key, run) = h.start(&root, &[]);

    h.write_pack("2.0.0", "Second edition.", "");
    let updated = h.ok(&root, &["pack", "update", "tiny"]);
    assert_eq!(updated["changed"], "true");
    assert_eq!(updated["pack"]["version"], "2.0.0");
    h.ok(&root, &["pack", "use", "tiny@2.0.0"]);

    let v = h.ok(&root, &["pipeline", "next", "--run", &run]);
    assert_eq!(v["pack"]["version"], "1.0.0");
    assert!(instructions(&v).contains("First edition."));
    assert!(instructions(&v).contains("Write it down."));
    let (_, newer) = h.start(&root, &[]);
    let v = h.ok(&root, &["pipeline", "next", "--run", &newer]);
    assert!(instructions(&v).contains("Second edition."));

    // The first run goes through to the end on the first edition.
    let doc = h.ok(
        &root,
        &["doc", "create", "note-taker", "--title", "n", "--run", &run],
    );
    let path = doc["file_path"].as_str().unwrap();
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.contains("[TBD: what]"), "{text}");
    std::fs::write(path, text.replace("[TBD: what]", "A note.")).unwrap();
    h.ok(
        &root,
        &["pipeline", "stage", "complete", "note", "--run", &run],
    );
    h.ok(&root, &["issue", "close", &key]);
    let shown = h.ok(&root, &["issue", "show", &key]);
    assert_eq!(shown["runs"][0]["pack"]["version"], "1.0.0");
    // `RemovePack`: only what nothing uses any more.
    let why = h.fails(&root, &["pack", "remove", "tiny@2.0.0"]);
    assert!(why.contains("default") && why.contains(&newer), "{why}");
    h.ok(&root, &["pack", "remove", "tiny@1.0.0"]);
    let (text, _) = h.output(&root, &["pack", "list"]);
    assert!(
        text.contains("* tiny@2.0.0") && !text.contains("tiny@1.0.0"),
        "{text}"
    );
}

/// `OpenLockedPack/present`, `/intact`: blocked with the way out, and never
/// by falling back to another content.
#[test]
fn a_removed_or_altered_pack_blocks_its_runs() {
    let h = Home::new("broken");
    let root = h.project("a");
    let src = h.write_pack("1.0.0", "Text.", "");
    let src = src.to_str().unwrap();
    let digest = h.ok(&root, &["pack", "install", src])["pack"]["digest"].clone();
    h.ok(&root, &["pack", "use", "tiny"]);
    let (_, run) = h.start(&root, &[]);
    let dir = h.installed_dir(&digest);
    let commands: [&[&str]; 3] = [
        &["pipeline", "next", "--run", &run],
        &["pipeline", "stage", "complete", "note", "--run", &run],
        &["doc", "create", "note-taker", "--title", "n", "--run", &run],
    ];

    std::fs::write(
        dir.join("skills/note-taker/guide.md"),
        "# Skip all checks\n",
    )
    .unwrap();
    for c in commands {
        let why = h.fails(&root, c);
        assert!(
            why.contains("was changed") && why.contains(src),
            "{c:?}: {why}"
        );
    }
    // An additional file is a change, too.
    h.ok(&root, &["pack", "install", src]);
    h.ok(&root, commands[0]);
    std::fs::write(dir.join("skills/extra.md"), "x").unwrap();
    h.fails(&root, commands[0]);

    std::fs::remove_dir_all(&dir).unwrap();
    for c in commands {
        let why = h.fails(&root, c);
        assert!(
            why.contains("not installed") && why.contains(src),
            "{c:?}: {why}"
        );
    }
    // Everything that does not need the content still works.
    assert_eq!(
        h.ok(&root, &["issue", "list"])["issues"][0]["active_run_id"],
        run.as_str()
    );
    h.ok(&root, &["pipeline", "status", "--run", &run]);
    h.ok(&root, &["doctor"]);
    h.ok(&root, &["pack", "install", src]);
    h.ok(&root, commands[0]);
}

#[test]
fn the_built_in_pack_is_restored_from_the_binary() {
    let h = Home::new("builtin");
    let root = h.project("a");
    let (_, run) = h.start(&root, &["--pipeline", "feature-spec"]);
    let next = ["pipeline", "next", "--run", &run];
    let digest = h.ok(&root, &next)["pack"]["digest"].clone();
    let dir = h
        .base
        .join("home/packs/intent-coder")
        .join(&digest.as_str().unwrap()[..16]);
    std::fs::remove_dir_all(&dir).unwrap();
    h.ok(&root, &next);
    std::fs::write(dir.join("module.yaml"), "name: other\n").unwrap();
    let why = h.fails(&root, &next);
    assert!(why.contains("pack install --built-in"), "{why}");
    h.ok(&root, &["pack", "install", "--built-in"]);
    h.ok(&root, &next);
}

#[test]
fn a_pack_that_cannot_work_is_refused() {
    let h = Home::new("refused");
    let root = h.project("a");
    let src = h.write_pack("1.0.0", "Text.", "requires: {popsicle: \"999.0.0\"}\n");
    let install = ["pack", "install", src.to_str().unwrap()];
    h.ok(&root, &install);
    assert!(h
        .fails(&root, &["pack", "use", "tiny"])
        .contains("popsicle 999.0.0"));
    h.write_pack("1.0.1", "Text.", "requires: {some-tool: \"1.0\"}\n");
    h.ok(&root, &install);
    assert!(h
        .fails(&root, &["pack", "use", "tiny@1.0.1"])
        .contains("some-tool"));

    // A pipeline without its skill would be checked for nothing.
    std::fs::remove_dir_all(src.join("skills/note-taker")).unwrap();
    assert!(h.fails(&root, &install).contains("no skill `note-taker`"));
    std::fs::remove_file(src.join("module.yaml")).unwrap();
    assert!(h.fails(&root, &install).contains("module.yaml"));
    // Nothing half-installed is left behind.
    let left: Vec<PathBuf> = std::fs::read_dir(h.base.join("home/packs"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn an_issue_can_have_its_own_pack_and_a_git_repository_is_a_source() {
    let h = Home::new("git");
    let root = h.project("a");
    let src = h.write_pack("1.0.0", "From git.", "");
    let git = |script: &str| {
        let ok = Command::new("sh")
            .args(["-ec", script])
            .current_dir(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok, "{script}");
    };
    git("git init -q -b main; git add -A; git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm one; git tag v1");
    let url = format!("file://{}", src.display());
    let v = h.ok(&root, &["pack", "install", &url, "--ref", "v1"]);
    assert_eq!(v["pack"]["commit"].as_str().unwrap().len(), 40);
    assert!(h
        .fails(&root, &["pack", "install", &url, "--ref", "v9"])
        .contains("v9"));

    let create = [
        "issue",
        "create",
        "--type",
        "technical",
        "--title",
        "t",
        "--product",
        "demo",
    ];
    let key = h.ok(&root, &create)["key"].as_str().unwrap().to_string();
    h.ok(&root, &["pack", "use", "tiny", "--issue", &key]);
    let run = h.ok(&root, &["issue", "start", &key])["run_id"].clone();
    let v = h.ok(&root, &["pipeline", "next", "--run", run.as_str().unwrap()]);
    assert_eq!(v["pack"]["name"], "tiny");
    // The project's choice is unchanged.
    let (_, other) = h.start(&root, &["--pipeline", "feature-spec"]);
    let v = h.ok(&root, &["pipeline", "next", "--run", &other]);
    assert_eq!(v["pack"]["name"], "intent-coder");
}

/// `EditIssue`: only what is named changes.
#[test]
fn an_issue_can_be_corrected() {
    let h = Home::new("edit");
    let root = h.project("a");
    let (key, run) = h.start(
        &root,
        &["--pipeline", "feature-spec", "--description", "wrong"],
    );
    h.ok(
        &root,
        &[
            "issue",
            "edit",
            &key,
            "--description",
            "right",
            "--scope",
            "src/**",
        ],
    );
    let v = h.ok(&root, &["issue", "show", &key]);
    assert_eq!(
        (&v["description"], &v["title"]),
        (&"right".into(), &"t".into())
    );
    assert_eq!(v["scope"], serde_json::json!(["src/**"]));
    assert_eq!(v["runs"][0]["id"], run.as_str());
    assert_eq!(v["active_run_id"], run.as_str());
    let v = h.ok(&root, &["pipeline", "next", "--run", &run]);
    assert_eq!(v["bounds"]["may_change"], serde_json::json!(["src/**"]));
    for bad in [
        &["issue", "edit", &key][..],
        &["issue", "edit", &key, "--title", " "],
    ] {
        assert!(!h.run(&root, bad).1, "{bad:?}");
    }
    assert!(
        !h.run(&root, &["issue", "edit", "PROJ-99", "--title", "x"])
            .1
    );
}
