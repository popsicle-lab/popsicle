//! Per-workspace project.yaml and AGENTS.md sync tests.

use std::fs;

use cli_ux::project_config::{
    agent_prompt_context, authoring_language_guidance, ensure_project_config, load_project_config,
    project_config_path, prompt_context_block, save_project_config, sync_agents_md, AgentLanguage,
    ProjectConfig,
};

fn temp_workspace() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "popsicle-project-config-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(dir.join(".popsicle")).unwrap();
    dir
}

#[test]
fn ensure_writes_default_yaml_and_agents_md() {
    let root = temp_workspace();
    let cfg = ensure_project_config(&root).unwrap();
    assert_eq!(cfg.paths.products_dir, "products");
    assert!(project_config_path(&root).is_file());
    let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
    assert!(agents.contains("popsicle:project-config:start"));
    assert!(agents.contains("products/"));
    assert!(agents.contains("popsicle guide commands"));
    assert!(agents.contains("popsicle:agents:start"));
    let localized = match cfg.agent.language {
        AgentLanguage::ZhCn => agents.contains("产品文档目录"),
        AgentLanguage::En => agents.contains("Products directory"),
    };
    assert!(localized);
}

/// AgentsMdManagedRegionSynced: the managed block and the preference block
/// are replaced wholesale; everything else is kept.
#[test]
fn sync_replaces_managed_and_preference_blocks_and_keeps_the_rest() {
    let root = temp_workspace();
    fs::write(
        root.join("AGENTS.md"),
        "<!-- popsicle:agents:start -->\nstale rules\n<!-- popsicle:agents:end -->\n\n<!-- popsicle:project-config:start -->\nold\n<!-- popsicle:project-config:end -->\n\n## Our notes\n\nkeep me\n",
    )
    .unwrap();
    let mut cfg = ProjectConfig::default();
    cfg.agent.language = AgentLanguage::En;
    save_project_config(&root, &cfg).unwrap();
    sync_agents_md(&root, &cfg).unwrap();
    let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
    assert!(!agents.contains("stale rules"));
    assert!(!agents.contains("\nold\n"));
    assert!(agents.contains("popsicle guide commands"), "{agents}");
    assert!(agents.contains("English"));
    assert!(agents.contains("## Our notes\n\nkeep me"));
}

/// A file without the managed block gets it on top; the old content stays below.
#[test]
fn sync_adds_managed_block_to_a_plain_agents_md() {
    let root = temp_workspace();
    fs::write(root.join("AGENTS.md"), "# Team notes\n\nmine\n").unwrap();
    let cfg = ProjectConfig::default();
    sync_agents_md(&root, &cfg).unwrap();
    let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
    assert!(
        agents.starts_with("<!-- popsicle:agents:start -->"),
        "{agents}"
    );
    assert!(agents.contains("# Team notes\n\nmine"));
    assert_eq!(
        agents
            .matches("<!-- popsicle:project-config:start -->")
            .count(),
        1
    );
    // Idempotent.
    sync_agents_md(&root, &cfg).unwrap();
    assert_eq!(fs::read_to_string(root.join("AGENTS.md")).unwrap(), agents);
}

#[test]
fn zh_cn_prompt_context_requires_chinese_issue_titles() {
    let mut cfg = ProjectConfig::default();
    cfg.agent.language = AgentLanguage::ZhCn;
    let block = prompt_context_block(&cfg);
    assert!(block.contains("简体中文"));
    assert!(block.contains(authoring_language_guidance(AgentLanguage::ZhCn)));
}

#[test]
fn agent_prompt_context_empty_when_inject_disabled() {
    let root = temp_workspace();
    let mut cfg = ProjectConfig::default();
    cfg.workflow.inject_on_run = false;
    save_project_config(&root, &cfg).unwrap();
    assert!(agent_prompt_context(&root).is_empty());
}

#[test]
fn load_returns_defaults_when_missing() {
    let root = temp_workspace();
    let cfg = load_project_config(&root).unwrap();
    assert_eq!(cfg.version, 1);
    assert_eq!(cfg.paths.products_dir, "products");
}

#[test]
fn ensure_assigns_a_stable_workspace_id_and_renew_replaces_it() {
    let root = temp_workspace();
    let first = ensure_project_config(&root).unwrap().workspace_id;
    assert_eq!(first.len(), 26, "ULID: {first}");
    assert_eq!(ensure_project_config(&root).unwrap().workspace_id, first);
    assert_eq!(
        storage::workspace_dir::read_workspace_id(&root).unwrap(),
        first
    );
    let renewed = cli_ux::project_config::renew_workspace_id(&root)
        .unwrap()
        .workspace_id;
    assert_ne!(renewed, first);
    assert_eq!(load_project_config(&root).unwrap().workspace_id, renewed);
}
