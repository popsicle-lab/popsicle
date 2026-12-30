//! `product changes` through the real binary, with a stand-in for intent-lang
//! that shows what it was asked to compare (`cli-ux/artifacts`).
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct Ws {
    base: PathBuf,
    root: PathBuf,
}

impl Drop for Ws {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn sh(dir: &Path, script: &str) {
    let ok = Command::new("sh")
        .args(["-ec", script])
        .current_dir(dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "{script}");
}

impl Ws {
    /// Requirements in two versions: `x.intent` says `old` in the first
    /// commit and `new` in the working tree, which also has a new file.
    fn new(intent: &str) -> Self {
        let base = cli_ux::test_support::unique_temp_path("spec-changes");
        let ws = Self {
            root: base.join("repo"),
            base,
        };
        std::fs::create_dir_all(ws.root.join("products/demo/intents")).unwrap();
        let stub = ws.base.join("intent");
        std::fs::write(&stub, intent).unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(ws.run(&["init"]).1);
        sh(
            &ws.root,
            "git init -q -b main; echo old > products/demo/intents/x.intent
             git add -A; git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm init
             echo new > products/demo/intents/x.intent; echo new > products/demo/intents/规则.intent",
        );
        ws
    }

    fn run(&self, args: &[&str]) -> (Value, bool) {
        let out = Command::new(env!("CARGO_BIN_EXE_popsicle"))
            .args(args)
            .args(["--format", "json"])
            .current_dir(&self.root)
            .env("POPSICLE_HOME", self.base.join("home"))
            .env("INTENT_BIN", self.base.join("intent"))
            .env_remove("POPSICLE_PROJECT")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).into_owned();
        let line = text.lines().find(|l| l.starts_with('{')).unwrap_or("null");
        (serde_json::from_str(line).unwrap(), out.status.success())
    }
}

/// Prints the `intent.impact` fixture, after saving what it was given.
fn stub() -> String {
    format!(
        "#!/bin/sh\n[ \"$1\" = --version ] && echo 'intent 0.6.0 (stub)' && exit\n[ \"$3\" = impact ] || exit 1\n\
         (cd \"$4\" && grep -r . .) > \"$(dirname \"$0\")/old\"; (cd \"$5\" && grep -r . .) > \"$(dirname \"$0\")/new\"\n\
         cat {}/tests/fixtures/intent/impact.json\n",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn compares_a_commit_with_the_working_tree() {
    let ws = Ws::new(&stub());
    let (v, ok) = ws.run(&[
        "product", "changes", "demo", "--base", "HEAD", "--lang", "en",
    ]);
    assert!(ok, "{v}");
    let read = |name: &str| std::fs::read_to_string(ws.base.join(name)).unwrap();
    assert_eq!(read("old").trim(), "./x.intent:old");
    let mut new: Vec<String> = read("new").lines().map(str::to_string).collect();
    new.sort();
    assert_eq!(new, ["./x.intent:new", "./规则.intent:new"]);
    let md = v["markdown"].as_str().unwrap();
    assert!(md.contains("May refuse calls that used to succeed"), "{md}");
    assert!(md.contains("→ working tree"), "{md}");
    assert_eq!(v["impact"]["kind"], "intent.impact");
    // Grouped for the page; no evidence can be read here, and that is said.
    let refused = &v["groups"]["refuses"][0];
    assert_eq!(
        (&refused["name"], &refused["evidence"]),
        (&"Withdraw".into(), &Value::Null)
    );

    let (v, ok) = ws.run(&["product", "changes", "demo"]);
    assert!(!ok);
    assert!(v["message"].as_str().unwrap().contains("--base"), "{v}");
}

#[test]
fn an_intent_lang_that_cannot_compare_gives_no_partial_result() {
    for (output, expected) in [
        (
            r#"{"kind":"intent.error","schema_version":1,"tool":{"name":"intent","version":"0.5.0"},"diagnostics":[{"message":"Is a directory"}]}"#,
            "version 2",
        ),
        (
            r#"{"kind":"intent.impact","schema_version":3,"tool":{"name":"intent","version":"0.9.0"}}"#,
            "upgrade popsicle",
        ),
    ] {
        let ws = Ws::new(&format!(
            "#!/bin/sh\n[ \"$1\" = --version ] && echo 'intent 0.5.0' && exit\necho '{output}'\n"
        ));
        let (v, ok) = ws.run(&["product", "changes", "demo", "--base", "HEAD"]);
        assert!(!ok);
        assert!(v["message"].as_str().unwrap().contains(expected), "{v}");
        assert!(v.get("markdown").is_none());
    }
}
