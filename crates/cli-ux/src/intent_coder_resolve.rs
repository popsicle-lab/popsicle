//! Unified intent-coder path resolution for skills and pipelines (ADR-017).
//!
//! Dogfood workspaces with live `intent-coder/module.yaml` at the repo root read
//! skills and pipelines from that tree first; otherwise from the module cache in
//! the workspace state directory (`cache/modules/intent-coder/`, ADR-034), then
//! the copy embedded in the binary.
//!
//! `.popsicle/pipelines/` is not an install location. A file there is used only
//! when the project lists it in `workflow.pipeline_overrides` (a deliberate local
//! override of a bundled pipeline) or when no bundled pipeline has that name (a
//! project-only pipeline). Anything else is a stale copy: it is ignored, so a
//! module upgrade — new gates included — takes effect immediately, and `doctor`
//! reports it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::intent_coder_bundle::{embedded_pipeline_content, embedded_pipeline_names};
use crate::pipeline_taxonomy::{canonical_pipeline_name, deprecated_aliases_for};

const LEGACY_PIPELINES_REL: &str = ".popsicle/pipelines";
const MODULE_CACHE_REL: &str = "cache/modules/intent-coder";
const LIVE_REL: &str = "intent-coder";

/// Live intent-coder checkout at workspace root (dogfood monorepo).
pub fn has_live_intent_coder_root(root: &Path) -> bool {
    root.join(LIVE_REL).join("module.yaml").is_file()
}

pub fn legacy_pipelines_dir(root: &Path) -> PathBuf {
    root.join(LEGACY_PIPELINES_REL)
}

/// Module cache inside a workspace state directory.
pub fn module_dir_in(state_dir: &Path) -> PathBuf {
    state_dir.join(MODULE_CACHE_REL)
}

/// Module cache of the checkout at `root`; `None` without a `workspace_id`.
pub fn intent_coder_module_dir(root: &Path) -> Option<PathBuf> {
    storage::workspace_dir::state_dir(root)
        .ok()
        .map(|d| module_dir_in(&d))
}

/// Skills directory: live root when present, else the module cache.
pub fn intent_coder_skills_dir(root: &Path) -> PathBuf {
    let live = root.join(LIVE_REL).join("skills");
    if has_live_intent_coder_root(root) && live.is_dir() {
        return live;
    }
    intent_coder_module_dir(root).map_or(live, |m| m.join("skills"))
}

/// Where a pipeline definition came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineSource {
    /// `intent-coder/pipelines/` at the workspace root (dogfood).
    LiveRoot(PathBuf),
    /// `.popsicle/pipelines/`, listed in `workflow.pipeline_overrides`.
    Override(PathBuf),
    /// `cache/modules/intent-coder/pipelines/` in the state directory.
    Module(PathBuf),
    /// The intent-coder snapshot compiled into this binary.
    Embedded,
    /// `.popsicle/pipelines/`, a name no bundled pipeline has.
    Project(PathBuf),
}

impl PipelineSource {
    pub fn describe(&self) -> String {
        match self {
            PipelineSource::LiveRoot(p) => format!("live:{}", p.display()),
            PipelineSource::Override(p) => format!("override:{}", p.display()),
            PipelineSource::Module(p) => format!("module:{}", p.display()),
            PipelineSource::Embedded => "embedded".into(),
            PipelineSource::Project(p) => format!("project:{}", p.display()),
        }
    }
}

fn overrides(root: &Path) -> Vec<String> {
    crate::project_config::load_project_config(root)
        .map(|c| c.workflow.pipeline_overrides)
        .unwrap_or_default()
        .iter()
        .map(|n| canonical_pipeline_name(n).to_string())
        .collect()
}

fn candidates(name: &str) -> Vec<&str> {
    let canonical = canonical_pipeline_name(name);
    let mut out = vec![canonical, name];
    for alias in deprecated_aliases_for(canonical) {
        if !out.contains(&alias) {
            out.push(alias);
        }
    }
    out
}

fn file_in(dir: &Path, name: &str) -> Option<PathBuf> {
    candidates(name)
        .into_iter()
        .map(|c| dir.join(format!("{c}.pipeline.yaml")))
        .find(|p| p.is_file())
}

/// Resolve a pipeline to its source and YAML content.
pub fn resolve_pipeline(root: &Path, name: &str) -> Option<(PipelineSource, String)> {
    let canonical = canonical_pipeline_name(name).to_string();
    let read = |p: &Path| fs::read_to_string(p).ok();
    if has_live_intent_coder_root(root) {
        if let Some(p) = file_in(&root.join(LIVE_REL).join("pipelines"), name) {
            return read(&p).map(|c| (PipelineSource::LiveRoot(p), c));
        }
    }
    let local = legacy_pipelines_dir(root);
    if overrides(root).contains(&canonical) {
        if let Some(p) = file_in(&local, name) {
            return read(&p).map(|c| (PipelineSource::Override(p), c));
        }
    }
    if let Some(p) = intent_coder_module_dir(root).and_then(|m| file_in(&m.join("pipelines"), name))
    {
        return read(&p).map(|c| (PipelineSource::Module(p), c));
    }
    if let Some(c) = embedded_pipeline_content(&canonical) {
        return Some((
            PipelineSource::Embedded,
            String::from_utf8_lossy(c).into_owned(),
        ));
    }
    file_in(&local, name).and_then(|p| read(&p).map(|c| (PipelineSource::Project(p), c)))
}

/// Copies in `.popsicle/pipelines/` that shadow a bundled pipeline without
/// being listed in `workflow.pipeline_overrides` — ignored by the engine.
pub fn ignored_local_pipelines(root: &Path) -> Vec<String> {
    let mut names = Vec::new();
    collect_pipeline_names_in_dir(&legacy_pipelines_dir(root), &mut names);
    let bundled = bundled_pipeline_names();
    let overrides = overrides(root);
    let mut out: Vec<String> = names
        .into_iter()
        .filter(|n| {
            let c = canonical_pipeline_name(n).to_string();
            bundled.contains(&c) && !overrides.contains(&c)
        })
        .collect();
    out.sort();
    out
}

/// Directories that may hold pipeline files, for listing names.
pub fn pipeline_search_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if has_live_intent_coder_root(root) {
        dirs.push(root.join(LIVE_REL).join("pipelines"));
    }
    dirs.extend(intent_coder_module_dir(root).map(|m| m.join("pipelines")));
    dirs.push(legacy_pipelines_dir(root));
    dirs.into_iter().filter(|d| d.is_dir()).collect()
}

fn pipeline_stem_from_entry(name: &str) -> Option<&str> {
    name.strip_suffix(".pipeline.yaml")
}

fn collect_pipeline_names_in_dir(dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(stem) = file_name.to_str().and_then(pipeline_stem_from_entry) else {
            continue;
        };
        out.push(stem.to_string());
    }
}

/// Names of pipelines embedded in the binary (compile-time intent-coder snapshot).
pub fn bundled_pipeline_names() -> Vec<String> {
    embedded_pipeline_names()
}

/// All pipeline template names visible in this workspace.
pub fn list_pipeline_template_names(root: &Path) -> Vec<String> {
    let mut names = bundled_pipeline_names();
    for dir in pipeline_search_dirs(root) {
        collect_pipeline_names_in_dir(&dir, &mut names);
    }
    names = names
        .into_iter()
        .map(|n| canonical_pipeline_name(&n).to_string())
        .collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "popsicle-ic-resolve-{label}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn stale_local_copy_is_ignored_unless_listed_as_override() {
        let root = temp_root("override");
        fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
        let bundled = bundled_pipeline_names()
            .into_iter()
            .next()
            .expect("a bundled pipeline");
        fs::write(
            root.join(format!(".popsicle/pipelines/{bundled}.pipeline.yaml")),
            "name: stale\ndescription: x\nstages: []\n",
        )
        .unwrap();
        fs::write(
            root.join(".popsicle/pipelines/custom-only.pipeline.yaml"),
            "name: custom-only\ndescription: x\nstages: []\n",
        )
        .unwrap();

        let (src, _) = resolve_pipeline(&root, &bundled).unwrap();
        assert_eq!(src, PipelineSource::Embedded);
        assert_eq!(ignored_local_pipelines(&root), vec![bundled.clone()]);
        let (src, _) = resolve_pipeline(&root, "custom-only").unwrap();
        assert!(matches!(src, PipelineSource::Project(_)));

        fs::write(
            root.join(".popsicle/project.yaml"),
            format!("workflow:\n  pipeline_overrides: [{bundled}]\n"),
        )
        .unwrap();
        let (src, content) = resolve_pipeline(&root, &bundled).unwrap();
        assert!(matches!(src, PipelineSource::Override(_)));
        assert!(content.contains("stale"));
        assert!(ignored_local_pipelines(&root).is_empty());
    }

    #[test]
    fn live_root_precedes_everything() {
        let root = temp_root("live-first");
        fs::create_dir_all(root.join("intent-coder/pipelines")).unwrap();
        fs::write(
            root.join("intent-coder/module.yaml"),
            "name: intent-coder\nversion: \"0.0.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("intent-coder/pipelines/demo.pipeline.yaml"),
            "name: demo\nstages: []\n",
        )
        .unwrap();
        let (src, _) = resolve_pipeline(&root, "demo").unwrap();
        assert!(matches!(src, PipelineSource::LiveRoot(_)));
    }

    #[test]
    fn skills_dir_uses_live_root_in_dogfood() {
        let root = temp_root("skills-live");
        fs::create_dir_all(root.join("intent-coder/skills/foo")).unwrap();
        crate::test_support::ensure_checkout(&root);
        let module = intent_coder_module_dir(&root).unwrap();
        fs::create_dir_all(module.join("skills/bar")).unwrap();
        fs::write(
            root.join("intent-coder/module.yaml"),
            "name: intent-coder\nversion: \"0.0.0\"\n",
        )
        .unwrap();

        assert_eq!(
            intent_coder_skills_dir(&root),
            root.join("intent-coder/skills")
        );
    }
}
