//! `popsicle guide` (PDR-010, GuideServesReferenceFromBinary): the reference
//! comes from the binary and the effective intent-coder, not from AGENTS.md.

use cli_ux::{install_intent_coder_module, Workspace};

fn temp_ws() -> Workspace {
    let root = std::env::temp_dir().join(format!(
        "popsicle-guide-it-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
    cli_ux::test_support::ensure_checkout(&root);
    let ws = Workspace::at(root).unwrap();
    install_intent_coder_module(&ws, false).unwrap();
    ws
}

fn items(resp: &cli_ux::CommandResponse) -> Vec<serde_json::Value> {
    serde_json::from_str::<Vec<serde_json::Value>>(&resp.fields["items"]).unwrap()
}

#[test]
fn commands_come_from_the_embedded_reference() {
    let resp = cli_ux::guide::guide_response("commands", None).unwrap();
    let md = &resp.fields["markdown"];
    for needle in [
        "## Global Flags",
        "issue create",
        "pipeline claim",
        "serve",
        "Deferred & Removed Commands",
    ] {
        assert!(md.contains(needle), "{needle}");
    }
    // Without a workspace only `commands` is available.
    assert!(cli_ux::guide::guide_response("skills", None).is_err());
    assert!(cli_ux::guide::guide_response("nope", None).is_err());
}

#[test]
fn pipelines_and_skills_are_generated_from_yaml() {
    let ws = temp_ws();
    let pipelines = cli_ux::guide::guide_response("pipelines", Some(&ws.root)).unwrap();
    let names: Vec<String> = items(&pipelines)
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        cli_ux::intent_coder_resolve::list_pipeline_template_names(&ws.root)
    );
    let fix = items(&pipelines)
        .into_iter()
        .find(|p| p["name"] == "fix-regression")
        .unwrap();
    assert_eq!(fix["default_for"][0], "bug");

    let skills = cli_ux::guide::guide_response("skills", Some(&ws.root)).unwrap();
    let dir = cli_ux::intent_coder_resolve::intent_coder_skills_dir(&ws.root);
    let on_disk = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.path().join("skill.yaml").is_file())
        .count();
    assert_eq!(items(&skills).len(), on_disk);
    assert!(skills.fields["markdown"].contains("`shadow-implementer`"));
    let _ = std::fs::remove_dir_all(&ws.root);
}
