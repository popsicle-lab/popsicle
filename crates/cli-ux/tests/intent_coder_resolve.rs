//! Tests for unified intent-coder path resolution.

use cli_ux::{install_intent_coder_module, Workspace};

#[test]
fn resolve_pipeline_prefers_live_intent_coder_in_dogfood_layout() {
    let root = std::env::temp_dir().join(format!(
        "popsicle-wf-live-pipe-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(root.join("intent-coder/pipelines")).unwrap();
    std::fs::create_dir_all(root.join(".popsicle/pipelines")).unwrap();
    std::fs::create_dir_all(root.join(".popsicle")).unwrap();
    std::fs::write(
        root.join("intent-coder/module.yaml"),
        "name: intent-coder\nversion: \"9.9.9\"\n",
    )
    .unwrap();
    cli_ux::test_support::ensure_checkout(&root);
    let ws = Workspace::at(root.clone()).unwrap();
    install_intent_coder_module(&ws, false).unwrap();

    let bundled = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../intent-coder/pipelines/fix-regression.pipeline.yaml");
    let live_fix = std::fs::read_to_string(bundled)
        .unwrap()
        .replace("单点回归", "LIVE FIX MARKER");
    std::fs::write(
        root.join("intent-coder/pipelines/fix-regression.pipeline.yaml"),
        live_fix,
    )
    .unwrap();

    let (_, yaml) = cli_ux::intent_coder_resolve::resolve_pipeline(&ws.root, "fix-regression")
        .expect("fix-regression pipeline");
    assert!(
        yaml.contains("LIVE FIX MARKER"),
        "live intent-coder/pipelines must win over .popsicle/pipelines"
    );
}
