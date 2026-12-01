//! Pre-flight gates for pipeline routing (`issue-author` guide § migration-slice-delivery / fix-regression 硬门禁).

use std::path::Path;

use storage::{IssueTaskLink, WorkspaceError};

use crate::pipeline_taxonomy::{is_fix_regression, is_migration_slice_delivery};

/// Reject migration slice delivery + `--proposed-task` at issue create time.
pub fn validate_slice_delivery_create(
    pipeline: Option<&str>,
    proposed_tasks: &[(String, Option<String>)],
) -> Result<(), WorkspaceError> {
    let Some(name) = pipeline else {
        return Ok(());
    };
    if !is_migration_slice_delivery(name) {
        return Ok(());
    }
    let has_proposed = proposed_tasks
        .iter()
        .any(|(title, _)| !title.trim().is_empty());
    if has_proposed {
        return Err(WorkspaceError::InvalidState(
            "migration-slice-delivery-gate:create-proposed:--pipeline migration-slice-delivery 不可与 --proposed-task 同用；新能力用 feature-spec 或 migration-slice-spec（见 issue-author/guide.md）".into(),
        ));
    }
    Ok(())
}

/// Reject obvious fix-regression pipeline misuse at issue create time (PROJ-53).
pub fn validate_bugfix_create(
    issue_type: &str,
    pipeline: Option<&str>,
    title: &str,
    description: &str,
) -> Result<(), WorkspaceError> {
    let Some(name) = pipeline else {
        return Ok(());
    };
    if !is_fix_regression(name) {
        return Ok(());
    }

    let haystack = format!("{title}\n{description}").to_lowercase();

    // Allow issues that implement or document this gate itself.
    if haystack.contains("bugfix-gate")
        || haystack.contains("pipeline_gate")
        || haystack.contains("pipeline gate")
    {
        return Ok(());
    }

    if issue_type == "product" {
        return Err(WorkspaceError::InvalidState(
            "fix-regression-gate:product-type:--type product 不可与 --pipeline fix-regression 同用；新产品用 product-greenfield-spec，已交付能力补 spec 见 doc-retro-spec".into(),
        ));
    }

    if touches_intent_coder_skill_chain(&haystack) {
        return Err(WorkspaceError::InvalidState(
            "fix-regression-gate:skill-chain:description 触达 intent-coder 技能链；请用 arch-decision 或 feature-spec，见 issue-author/guide.md".into(),
        ));
    }

    if touches_major_ui_capability(&haystack) {
        return Err(WorkspaceError::InvalidState(
            "fix-regression-gate:ui-capability:新 UI/可视化能力不宜 fix-regression；spec 已覆盖用 feature-delivery + --tasks，未覆盖用 feature-spec 或 doc-retro-spec".into(),
        ));
    }

    Ok(())
}

fn touches_intent_coder_skill_chain(haystack: &str) -> bool {
    if haystack.contains("intent-coder/skills") || haystack.contains("intent-coder/skills/") {
        return true;
    }
    if haystack.contains("intent-coder") {
        let skill_marker = [
            "intent-spec-writer",
            "rfc-writer",
            "adr-writer",
            "prd-writer",
            "issue-author",
            "skill.yaml",
            "guide.md",
        ];
        if skill_marker.iter().any(|m| haystack.contains(m)) {
            return true;
        }
    }
    false
}

fn touches_major_ui_capability(haystack: &str) -> bool {
    if haystack.contains("intent-lang-visualizer") {
        return true;
    }
    (haystack.contains("visualizer") || haystack.contains("多图") || haystack.contains("关系图"))
        && (haystack.contains("接入") || haystack.contains("完善") || haystack.contains("新"))
        && !haystack.contains("修复")
        && !haystack.contains("fix")
}

/// Hard gate before starting a delivery run (`migration-slice-delivery`,
/// `feature-delivery`): the spec it implements must exist.
pub fn validate_slice_delivery_start(
    workspace_root: &Path,
    product_id: &str,
    description: &str,
    task_links: &[IssueTaskLink],
) -> Result<(), WorkspaceError> {
    let proposed: Vec<_> = task_links.iter().filter(|l| l.role == "proposed").collect();
    if !proposed.is_empty() {
        return Err(WorkspaceError::InvalidState(format!(
            "delivery-gate:proposed-task:{}:Issue 含 proposed task，须改用 feature-spec / migration-slice-spec 或先晋升 task；见 issue-author/guide.md",
            proposed.len()
        )));
    }

    let linked_ids: Vec<String> = task_links
        .iter()
        .filter(|l| l.role == "linked")
        .filter_map(|l| l.task_id.clone())
        .collect();

    if linked_ids.is_empty() {
        return Err(WorkspaceError::InvalidState(
            "delivery-gate:no-tasks:须先执行 issue-author，create 时传 --tasks <id>；description 须引用每个 task_id".into(),
        ));
    }

    for task_id in &linked_ids {
        if !description.contains(task_id) {
            return Err(WorkspaceError::InvalidState(format!(
                "delivery-gate:description-missing-task:{task_id}:--description 须写明本 run 实现的 task_id；新能力用 --proposed-task + feature-spec"
            )));
        }

        let task = crate::workspace_readers::read_task(workspace_root, task_id, Some(product_id))?;

        let related: Vec<String> = task
            .frontmatter
            .get("related_intents")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        if related.is_empty() {
            return Err(WorkspaceError::InvalidState(format!(
                "delivery-gate:no-related-intents:{task_id}:task frontmatter 缺少 related_intents（写法 `<产品>/<域>#<intent>[/<子句>]`）"
            )));
        }
        for reference in &related {
            crate::intent_cli::resolve_reference(workspace_root, reference).map_err(|e| {
                WorkspaceError::InvalidState(format!(
                    "delivery-gate:intent-missing:{task_id}:{reference} 不可解析（{e}）；先用规约类流水线写好 intent"
                ))
            })?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn gate_fixture_root() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("popsicle-gate-test-{nanos}-{seq}"));
        let task_dir = root.join("products/cli-ux/tasks/daily-ops");
        fs::create_dir_all(&task_dir).expect("task dir");
        fs::create_dir_all(root.join("products/cli-ux/intents")).expect("intents dir");
        fs::write(
            task_dir.join("T-CU-0099-gate-test.md"),
            r#"---
task_id: T-CU-0099
title: "gate test task"
journey_stage: daily-ops
related_intents:
  - cli-ux/gate#GateTestIntent/ok
---
# gate test
"#,
        )
        .expect("task file");
        fs::write(
            root.join("products/cli-ux/intents/gate.intent"),
            r#"type GateTestResult { ok: Bool }
intent GateTestIntent(r: GateTestResult) {
  require true
  ensure ok: r.ok' == true
}
"#,
        )
        .expect("intent file");
        root
    }

    #[test]
    fn create_rejects_slice_delivery_with_proposed() {
        let err = validate_slice_delivery_create(
            Some("migration-slice-delivery"),
            &[("new capability".into(), Some("daily-ops".into()))],
        )
        .expect_err("expected reject");
        assert!(err.to_string().contains("create-proposed"));
    }

    #[test]
    fn bugfix_rejects_product_type() {
        let err = validate_bugfix_create(
            "product",
            Some("fix-regression"),
            "补 realized_by",
            "改 products/foo/intents",
        )
        .expect_err("expected reject");
        assert!(err.to_string().contains("fix-regression-gate:product-type"));
    }

    #[test]
    fn bugfix_rejects_skill_chain() {
        let err = validate_bugfix_create(
            "technical",
            Some("fix-regression"),
            "技能",
            "更新 intent-coder/skills/intent-spec-writer/guide.md",
        )
        .expect_err("expected reject");
        assert!(err.to_string().contains("fix-regression-gate:skill-chain"));
    }

    #[test]
    fn bugfix_rejects_visualizer_capability() {
        let err = validate_bugfix_create(
            "bug",
            Some("fix-regression"),
            "接入 visualizer",
            "接入 intent-lang-visualizer 完善 UI",
        )
        .expect_err("expected reject");
        assert!(err
            .to_string()
            .contains("fix-regression-gate:ui-capability"));
    }

    #[test]
    fn bugfix_allows_ui_regression_fix() {
        validate_bugfix_create(
            "bug",
            Some("fix-regression"),
            "修复关系图缩放",
            "修复 Products 关系图 Mermaid 缩放与对比度",
        )
        .expect("true bugfix should pass");
    }

    #[test]
    fn bugfix_allows_gate_meta_issue() {
        validate_bugfix_create(
            "technical",
            Some("fix-regression"),
            "bugfix-gate",
            "实现 pipeline_gate bugfix-gate；触达 products/intents 关键词仅用于门禁本身",
        )
        .expect("meta gate issue should pass");
    }

    #[test]
    fn start_rejects_missing_task_in_description() {
        let root = gate_fixture_root();
        let links = vec![IssueTaskLink {
            issue_key: "PROJ-X".into(),
            role: "linked".into(),
            task_id: Some("T-CU-0099".into()),
            proposed_title: None,
            journey_stage: None,
            source: "test".into(),
            sort_order: 0,
        }];
        let err = validate_slice_delivery_start(&root, "cli-ux", "no task id here", &links)
            .expect_err("expected reject");
        assert!(err.to_string().contains("description-missing-task"));
        let _ = fs::remove_dir_all(&root);
    }

    /// The gate resolves references with `intent symbols`, so the test needs
    /// intent 0.3 or newer. `POPSICLE_REQUIRE_INTENT=1` (CI) makes a missing
    /// binary a failure instead of a skip.
    fn intent_available(root: &std::path::Path) -> bool {
        let ok = crate::intent_cli::require_intent(root).is_ok();
        assert!(
            ok || std::env::var_os("POPSICLE_REQUIRE_INTENT").is_none(),
            "POPSICLE_REQUIRE_INTENT is set but intent >= 0.3 is unavailable"
        );
        if !ok {
            eprintln!("skipping: intent >= 0.3 not available (set INTENT_BIN)");
        }
        ok
    }

    #[test]
    fn start_passes_when_description_cites_linked_task() {
        let root = gate_fixture_root();
        if !intent_available(&root) {
            return;
        }
        let links = vec![IssueTaskLink {
            issue_key: "PROJ-X".into(),
            role: "linked".into(),
            task_id: Some("T-CU-0099".into()),
            proposed_title: None,
            journey_stage: None,
            source: "test".into(),
            sort_order: 0,
        }];
        validate_slice_delivery_start(&root, "cli-ux", "实现 T-CU-0099 门禁", &links)
            .expect("gate should pass");
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;
    use std::fs;

    #[test]
    fn start_rejects_a_reference_that_does_not_resolve() {
        let root = std::env::temp_dir().join(format!("popsicle-gate-ref-{}", std::process::id()));
        let task_dir = root.join("products/cli-ux/tasks/daily-ops");
        fs::create_dir_all(&task_dir).unwrap();
        fs::create_dir_all(root.join("products/cli-ux/intents")).unwrap();
        fs::write(
            task_dir.join("T-CU-0100-x.md"),
            "---\ntask_id: T-CU-0100\ntitle: x\njourney_stage: daily-ops\nrelated_intents:\n  - acceptance.intent#Old\n---\n# x\n",
        )
        .unwrap();
        let links = vec![IssueTaskLink {
            issue_key: "PROJ-X".into(),
            role: "linked".into(),
            task_id: Some("T-CU-0100".into()),
            proposed_title: None,
            journey_stage: None,
            source: "test".into(),
            sort_order: 0,
        }];
        let err = validate_slice_delivery_start(&root, "cli-ux", "T-CU-0100", &links).unwrap_err();
        assert!(err.to_string().contains("intent-missing"), "{err}");
        let _ = fs::remove_dir_all(&root);
    }
}
