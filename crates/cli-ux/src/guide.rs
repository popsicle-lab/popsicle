//! `popsicle guide <commands|pipelines|skills>` (PDR-010): the reference that
//! used to be copied into AGENTS.md, served from the binary so it always
//! matches the version in use.

use std::collections::BTreeMap;
use std::path::Path;

use skill_runtime::{IssueType, PipelineDef};

use crate::intent_coder_resolve::{
    intent_coder_skills_dir, list_pipeline_template_names, resolve_pipeline,
};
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
        format!("`popsicle guide {topic}` reads the workspace's effective intent-coder"),
    )
}

const TYPES: [(IssueType, &str); 4] = [
    (IssueType::Product, "product"),
    (IssueType::Technical, "technical"),
    (IssueType::Bug, "bug"),
    (IssueType::Idea, "idea"),
];

fn pipelines_md(root: &Path) -> (String, serde_json::Value) {
    let mut md = String::from("# Pipelines\n\n> Choose with `intent-coder/skills/issue-author/guide.md`.\n\n| Pipeline | Default for | Stages | Description |\n|---|---|---|---|\n");
    let mut list = Vec::new();
    for name in list_pipeline_template_names(root) {
        let Some((source, yaml)) = resolve_pipeline(root, &name) else {
            continue;
        };
        let Ok(def) = PipelineDef::parse(&yaml, &source.describe()) else {
            continue;
        };
        let defaults: Vec<&str> = TYPES
            .iter()
            .filter(|(t, _)| t.default_pipeline() == Some(def.name.as_str()))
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

fn skills_md(root: &Path) -> Result<(String, serde_json::Value), CliError> {
    let mut loaded = Vec::new();
    skill_runtime::load_skills_dir(&intent_coder_skills_dir(root), &mut loaded).map_err(|e| {
        CliError::actionable("io", "guide", "check intent-coder/skills", e.to_string())
    })?;
    loaded.sort_by(|a, b| a.load_result.name.cmp(&b.load_result.name));
    let mut md = String::from("# Skills\n\nUse the name with `popsicle doc create <skill>`; each skill's `guide.md` says how to fill its document.\n\n| Skill | Produces | Description |\n|---|---|---|\n");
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
    let (md, items) = match topic {
        "" | "commands" => (commands_md().to_string(), None),
        "pipelines" => {
            let (md, v) = pipelines_md(root.ok_or_else(|| need_root(topic))?);
            (md, Some(v))
        }
        "skills" => {
            let (md, v) = skills_md(root.ok_or_else(|| need_root(topic))?)?;
            (md, Some(v))
        }
        other => return Err(CliError::actionable(
            "invalid-args",
            other,
            "use `popsicle guide commands`, `popsicle guide pipelines` or `popsicle guide skills`",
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
