//! `team.intent` on held answers, merged records, runs of other machines and
//! the cache of this one.

use std::path::{Path, PathBuf};

use cli_ux::merge::{merge, NotMerged};
use cli_ux::next::{next, Next};
use cli_ux::{cache, topics, LocalWorkspace};
use serde_json::{json, Value};
use storage::remote::held::HeldAnswers;
use storage::{StoreOp, WorkspaceStore};

use crate::{git, Dir, Outcome, Rejected, SetUp};

#[derive(Debug, Clone)]
pub struct Answer {
    pub held_version: i64,
    pub host_version: i64,
    pub served: bool,
}

#[derive(Debug, Clone)]
pub struct SharedRecord {
    pub structured: bool,
    pub mine_changed: bool,
    pub theirs_changed: bool,
    pub clash: bool,
    pub mine_kept: bool,
    pub theirs_kept: bool,
}

#[derive(Debug, Clone)]
pub struct RunPlace {
    pub here: bool,
    pub offered: bool,
}

#[derive(Debug, Clone)]
pub struct Stored {
    pub regenerable: bool,
    pub in_use: bool,
    pub present: bool,
}

pub fn serve(a: &mut Answer) -> Outcome {
    let dir = Dir::new("held");
    let (held, host) = (
        u64::try_from(a.held_version)?,
        u64::try_from(a.host_version)?,
    );
    let answers = HeldAnswers::at(dir.0.clone());
    let op = StoreOp::list_issues {};
    answers.put(&op, held, &json!(["given then"]));
    let served = answers.get(&op, host).ok_or(Rejected)?;
    a.served = served == json!(["given then"]);
    Ok(())
}

fn question(text: &str, context: &str, issues: &[&str]) -> Value {
    json!({
        "id": "d-1", "question": text, "context": context, "options": [],
        "issues": issues, "blocking": true, "asked_at": "2027-01-01T00:00:00Z",
        "standing": "asked",
    })
}

pub fn merge_record(r: &mut SharedRecord) -> Outcome {
    let bytes = |v: &Value| serde_json::to_vec_pretty(v).expect("json");
    let base = question("old", "", &["PROJ-1"]);
    let side = |changed: bool, own: Value| if changed { own } else { base.clone() };
    let text = |own: &'static str| if r.clash { own } else { "old" };
    let mine = side(
        r.mine_changed,
        question(text("mine"), "why", &["PROJ-1", "PROJ-3"]),
    );
    let theirs = side(
        r.theirs_changed,
        question(text("theirs"), "", &["PROJ-1", "PROJ-2"]),
    );
    let path = if r.structured {
        "artifacts/_decisions/d-1.json"
    } else {
        "artifacts/01RUN/doc-1.prd.md"
    };
    let merged = merge(path, &bytes(&base), &bytes(&mine), &bytes(&theirs)).map_err(refused)?;
    let merged: cli_ux::decisions::Decision = serde_json::from_slice(&merged).set_up();
    r.mine_kept = merged.context == "why" && merged.issues.contains(&"PROJ-3".to_string());
    r.theirs_kept = merged.issues.contains(&"PROJ-2".to_string());
    Ok(())
}

fn refused(_: NotMerged) -> Rejected {
    Rejected
}

pub fn offer(p: &mut RunPlace) -> Outcome {
    let dir = Dir::new("elsewhere");
    let root = dir.0.join("repo");
    for d in ["products/demo", ".popsicle/pipelines"] {
        std::fs::create_dir_all(root.join(d)).expect("dir");
    }
    cli_ux::test_support::write_project_yaml(&root, "");
    std::fs::write(
        root.join(".popsicle/pipelines/one.pipeline.yaml"),
        "name: one\ndescription: d\nstages:\n  - {name: verify, description: d}\n",
    )
    .expect("pipeline");
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "one"]);
    let mut store = LocalWorkspace::open_at(root).expect("store");
    let key = store
        .create_issue(
            "technical",
            "t",
            "demo",
            Some("one"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("issue")
        .key;
    let path = dir.0.join("tree").display().to_string();
    let (run, place) = topics::start(&mut store, &key, "", Some(&path)).expect("start");
    if !p.here {
        // As another machine's run looks from here: the state names a
        // directory this machine does not have.
        std::fs::remove_dir_all(place.expect("place").path).expect("remove");
    }
    match next(&store, None, None)? {
        Next::Do { offer, .. } if offer.run_id.as_deref() == Some(&*run.run_id) => {
            p.offered = true;
            Ok(())
        }
        _ => Err(Rejected),
    }
}

const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn put(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
    std::fs::write(path, text).expect("write");
}

/// A home with one thing in it as `s` says; its path.
fn home_with(home: &Path, s: &Stored) -> PathBuf {
    let state = home.join("workspaces/W1");
    // A checkout still belongs to it.
    let root = home.join("checkout");
    std::fs::create_dir_all(&root).expect("dir");
    let roots = json!([{"path": root, "name": "p", "kind": "checkout"}]);
    if !s.regenerable {
        if s.in_use {
            put(&state.join("roots.json"), &roots.to_string());
        }
        let evidence = state.join("artifacts/01RUN/evidence/unit.log");
        if s.present {
            put(&evidence, "ok");
            // Old enough that only its content keeps it.
            let runs = state.join("runs");
            std::fs::create_dir_all(&runs).expect("dir");
            let then = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
            let dir = std::fs::File::open(&runs).expect("runs");
            dir.set_modified(then).expect("age");
        }
        return evidence;
    }
    put(&state.join("roots.json"), &roots.to_string());
    let lock = json!({"name": "demo", "version": "1.0.0", "digest": DIGEST});
    let pack = home.join("packs/demo").join(&DIGEST[..16]);
    if s.present {
        put(&pack.join("module.yaml"), "name: demo\nversion: 1.0.0\n");
        put(&pack.with_extension("json"), &lock.to_string());
    }
    if s.in_use {
        let run = json!({"pack": lock, "pipeline": "", "pipeline_in_pack": true});
        put(&state.join("artifacts/01RUN/pack.json"), &run.to_string());
    }
    pack
}

pub fn clean(s: &mut Stored) -> Outcome {
    let dir = Dir::new("cache");
    let path = home_with(&dir.0, s);
    let removed = cache::clean(&dir.0, false)?;
    if !removed.iter().any(|i| i.path == path) {
        assert_eq!(path.exists(), s.present, "removed without saying so");
        return Err(Rejected);
    }
    s.present = path.exists();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collaboration::{put, Two};
    use crate::{claim, claim_eq};

    #[test]
    fn an_answer_is_not_used_a_version_later_or_earlier() {
        for (held_version, host_version) in [(7, 8), (8, 7)] {
            let mut a = Answer {
                held_version,
                host_version,
                served: false,
            };
            claim!(serve(&mut a).is_err() && !a.served, "{a:?}");
        }
    }

    /// Not the merging alone, but two machines that synchronize.
    #[test]
    fn two_machines_keep_both_changes_and_agree() {
        let file = "artifacts/_decisions/d-1.json";
        let two = Two::new().expect("two");
        put(&two.a, file, &question("q", "", &["PROJ-1"]).to_string());
        two.sync(&two.a).expect("first");
        two.sync(&two.b).expect("first");
        put(&two.a, file, &question("q", "why", &["PROJ-1"]).to_string());
        put(
            &two.b,
            file,
            &question("q", "", &["PROJ-1", "PROJ-2"]).to_string(),
        );
        two.sync(&two.a).expect("a");
        two.sync(&two.b).expect("b merges");
        two.sync(&two.a).expect("a takes it");
        let read = |ws: &cli_ux::Workspace| -> Value {
            let bytes = std::fs::read(ws.state.join(file)).expect("question");
            serde_json::from_slice(&bytes).expect("json")
        };
        let (a, b) = (read(&two.a), read(&two.b));
        claim_eq!(a, b);
        claim_eq!(a["context"], "why");
        claim_eq!(a["issues"], json!(["PROJ-1", "PROJ-2"]));
    }

    #[test]
    fn records_and_what_is_in_use_stay() {
        for (regenerable, in_use) in [(false, false), (false, true), (true, true)] {
            let mut s = Stored {
                regenerable,
                in_use,
                present: true,
            };
            claim!(clean(&mut s).is_err() && s.present, "{s:?}");
        }
    }
}
