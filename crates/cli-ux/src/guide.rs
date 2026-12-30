//! `popsicle guide <commands|pipelines|skills>` (PDR-010): the reference that
//! used to be copied into AGENTS.md, served from the binary so it always
//! matches the version in use.

use std::collections::BTreeMap;
use std::path::Path;

use skill_runtime::{IssueType, PipelineDef};

use crate::intent_coder_resolve::{list_pipeline_template_names, resolve_pipeline};
use crate::packs::{self, Pack};
use crate::workspace::ws_err;
use crate::{CliError, CommandResponse};

/// The embedded command reference (`intent-coder/guides/commands.md`).
pub fn commands_md() -> &'static str {
    crate::intent_coder_bundle::EMBEDDED_INTENT_CODER
        .get_file("guides/commands.md")
        .and_then(|f| f.contents_utf8())
        .unwrap_or("# popsicle command reference\n\n(not bundled)\n")
}

fn need_root(topic: &str) -> CliError {
    CliError::actionable(
        "invalid-args",
        "guide",
        "run it inside a popsicle workspace (`popsicle init`), or use `popsicle guide commands`",
        format!("`popsicle guide {topic}` reads the pack the workspace uses"),
    )
}

const TYPES: [(IssueType, &str); 4] = [
    (IssueType::Product, "product"),
    (IssueType::Technical, "technical"),
    (IssueType::Bug, "bug"),
    (IssueType::Idea, "idea"),
];

fn pipelines_md(root: &Path, pack: &Pack) -> (String, serde_json::Value) {
    let manifest = pack.manifest().unwrap_or_default();
    let mut md = format!("# Pipelines\n\nPack {}.", pack.lock.label());
    if let Some(skill) = &manifest.start_with {
        md.push_str(&format!(
            " To choose one, read `popsicle guide skills/{skill}` first."
        ));
    }
    md.push_str("\n\n| Pipeline | Default for | Stages | Description |\n|---|---|---|---|\n");
    let mut list = Vec::new();
    for name in list_pipeline_template_names(root, pack) {
        let Some((source, yaml)) = resolve_pipeline(root, pack, &name) else {
            continue;
        };
        let Ok(def) = PipelineDef::parse(&yaml, &source.describe()) else {
            continue;
        };
        let defaults: Vec<&str> = TYPES
            .iter()
            .filter(|(t, name)| {
                let default = manifest.default_pipelines.get(*name).map(String::as_str);
                default.or(t.default_pipeline()) == Some(def.name.as_str())
            })
            .map(|(_, n)| *n)
            .collect();
        let stages: Vec<String> = def
            .stages
            .iter()
            .map(|s| {
                let mut n = s.name.clone();
                if s.requires_approval {
                    n.push('*');
                }
                n
            })
            .collect();
        md.push_str(&format!(
            "| `{}` | {} | {} | {} |\n",
            def.name,
            if defaults.is_empty() {
                "—".into()
            } else {
                defaults.join(", ")
            },
            stages.join(" → "),
            def.description
                .lines()
                .next()
                .unwrap_or_default()
                .replace('|', "\\|"),
        ));
        list.push(serde_json::json!({
            "name": def.name, "description": def.description, "default_for": defaults,
            "stages": def.stages.iter().map(|s| serde_json::json!({
                "name": s.name, "skills": s.skill_names(), "requires_approval": s.requires_approval,
                "promotes": s.promotes, "gates": s.gate.iter().filter_map(|g| g.check_name()).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }));
    }
    md.push_str("\n`*` = the stage needs approval (see the project's approval mode).\n");
    (md, serde_json::Value::Array(list))
}

fn skills_md(pack: &Pack) -> Result<(String, serde_json::Value), CliError> {
    let mut loaded = Vec::new();
    skill_runtime::load_skills_dir(&pack.skills_dir(), &mut loaded)
        .map_err(|e| CliError::actionable("io", "guide", "popsicle pack list", e.to_string()))?;
    loaded.sort_by(|a, b| a.load_result.name.cmp(&b.load_result.name));
    let mut md = String::from("# Skills\n\nUse the name with `popsicle doc create <skill>`; `popsicle guide skills/<name>` prints how to do its work.\n\n| Skill | Produces | Description |\n|---|---|---|\n");
    let mut list = Vec::new();
    for s in &loaded {
        let artifacts: Vec<&str> = s
            .artifacts
            .iter()
            .map(|a| a.artifact_type.as_str())
            .collect();
        md.push_str(&format!(
            "| `{}` | {} | {} |\n",
            s.load_result.name,
            artifacts.join(", "),
            s.description
                .lines()
                .next()
                .unwrap_or_default()
                .replace('|', "\\|"),
        ));
        list.push(serde_json::json!({
            "name": s.load_result.name, "description": s.description, "artifacts": artifacts,
            "guards": s.guards, "initial_state": s.workflow_initial,
        }));
    }
    Ok((md, serde_json::Value::Array(list)))
}

/// `topic` ∈ commands | pipelines | skills; `root` is the workspace, if any.
pub fn guide_response(topic: &str, root: Option<&Path>) -> Result<CommandResponse, CliError> {
    let pack = |topic: &str| -> Result<(std::path::PathBuf, Pack), CliError> {
        let root = root.ok_or_else(|| need_root(topic))?;
        let ws = crate::Workspace::at(root.to_path_buf()).map_err(ws_err)?;
        let pack = packs::selected(&ws, None).map_err(ws_err)?;
        Ok((ws.root, pack))
    };
    let (md, items) = match topic {
        "" | "commands" => (commands_md().to_string(), None),
        "pipelines" => {
            let (root, pack) = pack(topic)?;
            let (md, v) = pipelines_md(&root, &pack);
            (md, Some(v))
        }
        "skills" => {
            let (md, v) = skills_md(&pack(topic)?.1)?;
            (md, Some(v))
        }
        skill if skill.starts_with("skills/") => {
            let name = &skill["skills/".len()..];
            let text = packs::instructions(&pack(topic)?.1, name).map_err(ws_err)?;
            (text, None)
        }
        other => return Err(CliError::actionable(
            "invalid-args",
            other,
            "use `popsicle guide commands`, `popsicle guide pipelines`, `popsicle guide skills` or `popsicle guide skills/<name>`",
            format!("unknown guide topic `{other}`"),
        )),
    };
    let mut fields = BTreeMap::from([
        (
            "topic".to_string(),
            if topic.is_empty() {
                "commands".into()
            } else {
                topic.to_string()
            },
        ),
        ("markdown".to_string(), md),
    ]);
    if let Some(items) = items {
        fields.insert("items".into(), items.to_string());
    }
    Ok(CommandResponse {
        status: "ok",
        next_step: None,
        fields,
    })
}
