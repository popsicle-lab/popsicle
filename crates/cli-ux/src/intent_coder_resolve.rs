//! Where a pipeline comes from, for a given pack (PDR-021).
//!
//! `.popsicle/pipelines/` is not an install location. A file there is used only
//! when the project lists it in `workflow.pipeline_overrides` (a deliberate local
//! override of one of the pack's pipelines) or when the pack has no pipeline of
//! that name (a project-only pipeline). Anything else is a stale copy: it is
//! ignored, so a new pack takes effect with its gates, and `doctor` reports it.

use std::fs;
use std::path::{Path, PathBuf};

use crate::intent_coder_bundle::embedded_pipeline_names;
use crate::packs::Pack;

const LOCAL_PIPELINES_REL: &str = ".popsicle/pipelines";

fn local_pipelines_dir(root: &Path) -> PathBuf {
    root.join(LOCAL_PIPELINES_REL)
}

/// Where a pipeline definition came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineSource {
    /// `.popsicle/pipelines/`, listed in `workflow.pipeline_overrides`.
    Override(PathBuf),
    /// The pack's `pipelines/`.
    Pack(PathBuf),
    /// `.popsicle/pipelines/`, a name the pack does not have.
    Project(PathBuf),
}

impl PipelineSource {
    pub fn describe(&self) -> String {
        match self {
            PipelineSource::Override(p) => format!("override:{}", p.display()),
            PipelineSource::Pack(p) => format!("pack:{}", p.display()),
            PipelineSource::Project(p) => format!("project:{}", p.display()),
        }
    }
}

fn overrides(root: &Path) -> Vec<String> {
    crate::project_config::load_project_config(root)
        .map(|c| c.workflow.pipeline_overrides)
        .unwrap_or_default()
}

fn file_in(dir: &Path, name: &str) -> Option<PathBuf> {
    Some(dir.join(format!("{name}.pipeline.yaml")))
        .filter(|p| crate::packs::is_plain_name(name) && p.is_file())
}

/// Resolve a pipeline to its source and YAML content. The repository's own
/// pack is what a dogfooding checkout works on, so overrides do not apply to it.
pub fn resolve_pipeline(root: &Path, pack: &Pack, name: &str) -> Option<(PipelineSource, String)> {
    let local = file_in(&local_pipelines_dir(root), name);
    let packed = file_in(&pack.pipelines_dir(), name);
    let source = match (packed, local) {
        (Some(_), Some(l)) if !pack.is_live() && overrides(root).iter().any(|o| o == name) => {
            PipelineSource::Override(l)
        }
        (Some(p), _) => PipelineSource::Pack(p),
        (None, Some(l)) => PipelineSource::Project(l),
        (None, None) => return None,
    };
    let (PipelineSource::Override(path)
    | PipelineSource::Pack(path)
    | PipelineSource::Project(path)) = &source;
    fs::read_to_string(path).ok().map(|text| (source, text))
}

/// Copies in `.popsicle/pipelines/` of the pack's pipelines that are not
/// listed in `workflow.pipeline_overrides` — ignored by the engine.
pub fn ignored_local_pipelines(root: &Path, pack: &Pack) -> Vec<String> {
    let packed = pipeline_names_in(&pack.pipelines_dir());
    let overrides = overrides(root);
    pipeline_names_in(&local_pipelines_dir(root))
        .into_iter()
        .filter(|n| packed.contains(n) && !overrides.contains(n))
        .collect()
}

fn pipeline_names_in(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".pipeline.yaml")
                .map(str::to_string)
        })
        .collect();
    out.sort();
    out
}

/// Names of pipelines embedded in the binary.
pub fn bundled_pipeline_names() -> Vec<String> {
    embedded_pipeline_names()
}

/// All pipeline names available with this pack.
pub fn list_pipeline_template_names(root: &Path, pack: &Pack) -> Vec<String> {
    let mut names = pipeline_names_in(&pack.pipelines_dir());
    names.extend(pipeline_names_in(&local_pipelines_dir(root)));
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_local_copy_is_ignored_unless_listed_as_override() {
        let root = crate::test_support::new_checkout("ic-override");
        fs::create_dir_all(root.join(LOCAL_PIPELINES_REL)).unwrap();
        let pack = crate::packs::built_in(false).unwrap();
        let bundled = bundled_pipeline_names().remove(0);
        for name in [bundled.as_str(), "custom-only"] {
            fs::write(
                root.join(format!("{LOCAL_PIPELINES_REL}/{name}.pipeline.yaml")),
                "name: stale\ndescription: x\nstages: []\n",
            )
            .unwrap();
        }

        let (src, _) = resolve_pipeline(&root, &pack, &bundled).unwrap();
        assert!(matches!(src, PipelineSource::Pack(_)));
        assert_eq!(ignored_local_pipelines(&root, &pack), vec![bundled.clone()]);
        let (src, _) = resolve_pipeline(&root, &pack, "custom-only").unwrap();
        assert!(matches!(src, PipelineSource::Project(_)));
        assert!(resolve_pipeline(&root, &pack, "../custom-only").is_none());

        crate::test_support::write_project_yaml(
            &root,
            &format!("workflow:\n  pipeline_overrides: [{bundled}]\n"),
        );
        let (src, content) = resolve_pipeline(&root, &pack, &bundled).unwrap();
        assert!(matches!(src, PipelineSource::Override(_)));
        assert!(content.contains("stale"));
        assert!(ignored_local_pipelines(&root, &pack).is_empty());
    }

    #[test]
    fn the_repositorys_own_pack_precedes_everything() {
        let root = crate::test_support::new_checkout("ic-live");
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
        let ws = crate::Workspace::at(root.clone()).unwrap();
        let pack = crate::packs::selected(&ws, None).unwrap();
        assert!(pack.is_live());
        let (src, _) = resolve_pipeline(&root, &pack, "demo").unwrap();
        assert_eq!(
            src,
            PipelineSource::Pack(root.join("intent-coder/pipelines/demo.pipeline.yaml"))
        );
    }
}
