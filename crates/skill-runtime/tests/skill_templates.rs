//! Every template a bundled skill declares must exist: `doc create` starts
//! the stage document from it, and a missing file silently yields an empty
//! document.

use std::path::Path;

#[test]
fn every_declared_template_exists() {
    let skills = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../intent-coder/skills");
    let mut loaded = Vec::new();
    skill_runtime::load_skills_dir(&skills, &mut loaded).expect("load skills");
    assert!(loaded.len() > 10, "expected the bundled skills");
    let missing: Vec<String> = loaded
        .iter()
        .flat_map(|s| {
            s.artifacts
                .iter()
                .filter_map(|a| a.template.as_ref())
                .filter(|t| !s.source_dir.join(t).is_file())
                .map(|t| format!("{}: {t}", s.load_result.name))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(missing.is_empty(), "missing templates: {missing:?}");
    let methods: Vec<String> = loaded
        .iter()
        .filter_map(|s| s.method_upstream.clone())
        .filter(|m| !skills.join("..").join(m).is_file())
        .collect();
    assert!(methods.is_empty(), "missing upstream methods: {methods:?}");
}
