//! `pack.intent` on packs, runs and work orders (`cli_ux::packs`, the store).

use std::path::PathBuf;

use cli_ux::packs::{self, PackAction};
use cli_ux::{IssueEdit, LocalWorkspace, Workspace};
use storage::{StateRead, WorkspaceStore};

use crate::{Dir, Outcome, Rejected, SetUp};

#[derive(Debug, Clone)]
pub struct PackLock {
    pub run_started: bool,
    pub locked: i64,
    pub selected: i64,
    pub installed: bool,
    pub content_matches: bool,
    pub complete: bool,
    pub used: i64,
}

#[derive(Debug, Clone)]
pub struct OldRun {
    pub stages: i64,
    pub now_in_pipeline: i64,
    pub known: bool,
    pub shown: i64,
}

#[derive(Debug, Clone)]
pub struct PackUse {
    pub locked_by_open_run: bool,
    pub is_default: bool,
    pub installed: bool,
}

#[derive(Debug, Clone)]
pub struct WorkOrder {
    pub has_step: bool,
    pub text_given: bool,
    pub goal_given: bool,
    pub bounds_given: bool,
    pub version_recorded: bool,
}

#[derive(Debug, Clone)]
pub struct IssueText {
    pub present: bool,
    pub description: i64,
    pub key: i64,
    pub linked_tasks: i64,
    pub runs: i64,
}

/// A project of its own in the shared store of packs; contents are told apart
/// by their version, a number.
struct World {
    dir: Dir,
    ws: Workspace,
    store: LocalWorkspace,
    pack: String,
}

impl World {
    fn new() -> Self {
        let dir = Dir::new("pack");
        let root = dir.0.join("repo");
        std::fs::create_dir_all(root.join("products/demo")).expect("product");
        cli_ux::test_support::ensure_checkout(&root);
        let ws = Workspace::at(root.clone()).expect("workspace");
        let store = LocalWorkspace::open_at(root).expect("store");
        let unique = dir
            .0
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        Self {
            pack: unique,
            dir,
            ws,
            store,
        }
    }

    fn pack_command(&self, action: PackAction) -> Outcome {
        packs::run(&action, Some(&self.ws))?;
        Ok(())
    }

    fn install(&self, version: i64, complete: bool) -> Outcome {
        let src = self.dir.0.join(format!("src-{version}-{complete}"));
        let write = |rel: &str, text: String| {
            let path = src.join(rel);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
            std::fs::write(path, text).expect("write");
        };
        write(
            "module.yaml",
            format!("name: {}\nversion: \"{version}\"\n", self.pack),
        );
        write(
            "pipelines/one.pipeline.yaml",
            "name: one\ndescription: d\nstages:\n  - {name: note, skill: jotter, description: d}\n  - {name: rest, description: no skill}\n".into(),
        );
        if complete {
            write(
                "skills/jotter/skill.yaml",
                "name: jotter\nworkflow: {initial: a, states: {a: {transitions: []}}}\n".into(),
            );
            write("skills/jotter/guide.md", format!("# Version {version}\n"));
        }
        self.pack_command(PackAction::Install {
            source: Some(src.display().to_string()),
            reference: None,
        })
    }

    fn choose(&self, version: i64) -> Outcome {
        self.pack_command(PackAction::Use {
            pack: Some(format!("{}@{version}", self.pack)),
            issue: None,
            topic: None,
        })
    }

    fn choose_built_in(&self) {
        let action = PackAction::Use {
            pack: None,
            issue: None,
            topic: None,
        };
        self.pack_command(action).expect("built-in");
    }

    fn new_issue(&mut self, description: &str) -> String {
        self.store
            .create_issue(
                "technical",
                "t",
                "demo",
                Some("one"),
                "medium",
                description,
                &[],
                &[],
            )
            .expect("issue")
            .key
    }

    fn start(&mut self, key: &str) -> Result<String, Rejected> {
        Ok(self.store.start_issue(key, "", "")?.run_id)
    }

    /// Where the store keeps a version.
    fn content(&self, version: i64) -> Option<PathBuf> {
        let base = cli_ux::test_support::isolate_home()
            .join("packs")
            .join(&self.pack);
        let marker = format!("version: \"{version}\"");
        std::fs::read_dir(base)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                std::fs::read_to_string(p.join("module.yaml")).is_ok_and(|t| t.contains(&marker))
            })
    }

    fn locked_version(&self, run: &str) -> Option<i64> {
        packs::run_lock(&self.ws, run)
            .expect("lock")?
            .pack
            .version
            .parse()
            .ok()
    }
}

pub fn lock(p: &mut PackLock) -> Outcome {
    let mut w = World::new();
    let key = w.new_issue("");
    if p.run_started {
        let version = p.locked.max(1);
        w.install(version, true).set_up();
        w.choose(version).set_up();
        w.start(&key).expect("set-up run");
    }
    if p.selected > 0 {
        // A pack without a skill its pipeline needs does not even get in.
        w.install(p.selected, p.complete)?;
        w.choose(p.selected)?;
    } else {
        // What was chosen is not there any more.
        w.install(1, true).set_up();
        w.choose(1).set_up();
        std::fs::remove_dir_all(w.content(1).expect("content")).expect("remove");
    }
    let run = w.start(&key)?;
    p.locked = w.locked_version(&run).ok_or(Rejected)?;
    p.run_started = w.store.active_run_id(&key)?.is_some();
    Ok(())
}

pub fn open_locked(p: &mut PackLock) -> Outcome {
    let mut w = World::new();
    let key = w.new_issue("");
    let mut run = "never-started".to_string();
    if p.run_started && p.locked > 0 {
        w.install(p.locked, true).set_up();
        w.choose(p.locked).set_up();
        run = w.start(&key).expect("set-up run");
        if p.selected > 0 && p.selected != p.locked {
            w.install(p.selected, true).set_up();
            w.choose(p.selected).set_up();
        }
        let content = w.content(p.locked).expect("content");
        if !p.content_matches {
            std::fs::write(content.join("skills/jotter/guide.md"), "# Other\n").expect("alter");
        }
        if !p.installed {
            std::fs::remove_dir_all(&content).expect("remove");
        }
    }
    packs::run_lock(&w.ws, &run)?.ok_or(Rejected)?;
    let order = w.store.stage_work_package(&run)?;
    let skills: serde_json::Value = serde_json::from_str(&order["skills"]).set_up();
    let text = skills[0]["instructions"].as_str().ok_or(Rejected)?;
    // What is none of our versions was altered, and used all the same.
    let version = text.trim().trim_start_matches("# Version ").parse();
    p.used = version.unwrap_or(-1);
    Ok(())
}

pub fn remove(u: &mut PackUse) -> Outcome {
    let mut w = World::new();
    if u.installed {
        w.install(1, true).set_up();
        if u.locked_by_open_run {
            w.choose(1).set_up();
            let key = w.new_issue("");
            w.start(&key).expect("set-up run");
            w.choose_built_in();
        }
        if u.is_default {
            w.choose(1).set_up();
        }
    }
    w.pack_command(PackAction::Remove {
        pack: format!("{}@1", w.pack),
    })?;
    u.installed = w.content(1).is_some();
    Ok(())
}

pub fn deliver(o: &mut WorkOrder) -> Outcome {
    let mut w = World::new();
    w.install(1, true).set_up();
    w.choose(1).set_up();
    let key = w.new_issue("why");
    let run = w.start(&key).expect("run");
    if !o.has_step {
        // The second stage has no skill, hence no instructions.
        let doc = w.store.create_doc("jotter", "n", &run).expect("doc");
        let text = std::fs::read_to_string(&doc.file_path).expect("doc");
        std::fs::write(&doc.file_path, format!("{text}\nDone.\n")).expect("doc");
        w.store
            .complete_stage("note", &run, false)
            .expect("complete");
    }
    w.store.read_step(&run, None, None, None)?;
    let order = w.store.stage_work_package(&run)?;
    let field = |k: &str| -> serde_json::Value {
        serde_json::from_str(order.get(k).map_or("null", String::as_str)).expect("json")
    };
    let text = field("skills")[0]["instructions"].clone();
    o.text_given = text.as_str().is_some_and(|t| t.contains("Version 1"));
    o.goal_given = field("goal")["description"] == "why";
    o.bounds_given = field("bounds")["may_not_change"].is_array();
    let digest = packs::run_lock(&w.ws, &run)?
        .and_then(|l| l.pack.digest)
        .expect("digest");
    let db = storage::SqliteStateDb::open(&w.ws.db_path()).set_up();
    o.version_recorded = db
        .telemetry_events(&run)?
        .iter()
        .any(|e| e.span == "popsicle.step.deliver" && e.payload.contains(&digest));
    Ok(())
}

pub fn edit(i: &mut IssueText, new_description: i64) -> Outcome {
    let mut w = World::new();
    w.install(1, true).set_up();
    w.choose(1).set_up();
    let key = w.new_issue(&i.description.to_string());
    if i.runs > 0 {
        w.start(&key).expect("run");
    }
    let count = |w: &World| -> Result<(i64, i64), Rejected> {
        Ok((
            w.store.list_issue_tasks(&key).set_up().len() as i64,
            w.store.run_ids_for_issue(&key).len() as i64,
        ))
    };
    let before = count(&w).set_up();
    let asked = if i.present { key.as_str() } else { "PROJ-404" };
    let edit = IssueEdit {
        description: Some(new_description.to_string()),
        ..Default::default()
    };
    w.store.edit_issue(asked, &edit)?;
    let issue = w.store.get_issue(&key).set_up();
    i.description = issue.description.parse().expect("a number");
    let after = count(&w).set_up();
    i.linked_tasks += after.0 - before.0;
    i.runs += after.1 - before.1;
    i.key += i64::from(issue.key != key);
    Ok(())
}
/// The project's pipeline `one` with these stages, each after the one before.
fn write_pipeline(root: &std::path::Path, stages: &[String]) {
    let mut text = String::from("name: one\ndescription: d\nstages:\n");
    let mut before = "[]".to_string();
    for stage in stages {
        text.push_str(&format!(
            "  - {{name: {stage}, description: d, depends_on: {before}}}\n"
        ));
        before = format!("[{stage}]");
    }
    let dir = root.join(".popsicle/pipelines");
    std::fs::create_dir_all(&dir).expect("dir");
    std::fs::write(dir.join("one.pipeline.yaml"), text).expect("pipeline");
}

pub fn continue_old(r: &mut OldRun) -> Outcome {
    let (stages, now) = (
        u32::try_from(r.stages)?.min(5),
        u32::try_from(r.now_in_pipeline)?.min(9),
    );
    let mut w = World::new();
    let root = w.ws.root.clone();
    let old: Vec<String> = (0..stages).map(|i| format!("s{i}")).collect();
    write_pipeline(&root, &old);
    let key = w.new_issue("d");
    // No run without a stage.
    let run = w.start(&key)?;
    // From before runs were locked; then the pipeline changed, first of all
    // at its beginning.
    std::fs::remove_file(w.ws.artifacts_dir(&run).join("pack.json")).expect("lock");
    let mut new: Vec<String> = (stages..now).map(|i| format!("new{i}")).collect();
    new.extend(old.iter().take(now as usize).cloned());
    if !r.known {
        if let Some(last) = new.last_mut() {
            *last = "renamed".into();
        }
    }
    write_pipeline(&root, &new);
    let opened = w.store.load_run_session(&run)?;
    let names: Vec<&str> = opened.stages.iter().map(|s| s.name.as_str()).collect();
    // Other stages, or in another order, are not the run's.
    r.shown = if names == old { names.len() as i64 } else { -1 };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claim_eq;

    #[test]
    fn an_old_run_keeps_its_stages_or_says_which_is_gone() {
        for (stages, now_in_pipeline, known) in [
            (2, 3, true),
            (3, 3, true),
            (1, 4, true),
            (2, 3, false),
            (2, 2, false),
        ] {
            let mut r = OldRun {
                stages,
                now_in_pipeline,
                known,
                shown: 0,
            };
            claim_eq!(continue_old(&mut r).is_ok(), known, "{r:?}");
            claim_eq!(r.shown, if known { stages } else { 0 }, "{r:?}");
        }
    }
}
