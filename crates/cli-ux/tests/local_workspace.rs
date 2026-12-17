//! Integration tests for the real local workspace backend (not mock helpers).
//! Each temp checkout has its own `workspace_id` and state directory under an
//! isolated `POPSICLE_HOME` (ADR-034).

use std::fs;
use std::path::{Path, PathBuf};

use cli_ux::{LocalWorkspace, StateBackend, Workspace};
use storage::WorkspaceStore;

fn temp_workspace() -> PathBuf {
    let root = cli_ux::test_support::unique_temp_path("local-test");
    cli_ux::test_support::new_checkout_at(&root);
    write_pipeline(
        &root,
        "test-open",
        r#"name: test-open
description: one stage without approval
stages:
  - name: implement
    description: open stage
    requires_approval: false
"#,
    );
    fs::create_dir_all(root.join("products/cli-ux")).expect("product dir");
    fs::create_dir_all(root.join("products/other-product")).expect("product dir");
    let tasks = root.join("products/cli-ux/tasks/daily-ops");
    fs::create_dir_all(&tasks).expect("task dir");
    for id in ["T-CU-0001", "T-CU-0002", "T-CU-0003"] {
        fs::write(
            tasks.join(format!("{id}-fixture.md")),
            format!("---\ntask_id: {id}\ntitle: \"fixture\"\njourney_stage: daily-ops\n---\n# fixture\n"),
        )
        .expect("task file");
    }
    write_pipeline(
        &root,
        "test-gated",
        r#"name: test-gated
description: one stage with approval
stages:
  - name: review
    description: gated stage
    requires_approval: true
"#,
    );
    root
}

fn write_pipeline(root: &Path, name: &str, content: &str) {
    let dir = root.join(".popsicle/pipelines");
    fs::create_dir_all(&dir).expect("create pipeline dir");
    fs::write(dir.join(format!("{name}.pipeline.yaml")), content).expect("write pipeline");
}

fn write_approval_mode(root: &Path, mode: &str) {
    fs::create_dir_all(root.join(".popsicle")).expect("popsicle dir");
    cli_ux::test_support::write_project_yaml(
        root,
        &format!("workflow:\n  approval_mode: {mode}\n"),
    );
}

#[test]
fn tsv_roundtrip_persists_issue_and_doc() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    store.init().expect("init");

    let issue = store
        .create_issue(
            "bug",
            "roundtrip",
            "cli-ux",
            Some("test-open"),
            "medium",
            "desc",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-open")
        .expect("start issue");
    let doc = store
        .create_doc("shadow-implementer", "artifact", &run.run_id)
        .expect("create doc");

    drop(store);
    let reloaded = LocalWorkspace::open_at(root.clone()).expect("reload workspace");
    let issues = reloaded.list_issues().expect("list issues");
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].key, issue.key);

    let docs = reloaded
        .list_docs(Some(&run.run_id))
        .expect("list docs for run");
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].id, doc.doc_id);
    assert!(root.join(&doc.file_path).is_file());

    let _ = fs::remove_dir_all(root);
}

#[test]
fn fresh_workspace_defaults_to_sqlite_backend() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    assert_eq!(store.backend(), StateBackend::Sqlite);
    store
        .create_issue(
            "bug",
            "sqlite native",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    assert!(Workspace::at(root.clone()).unwrap().db_path().is_file());
    assert!(!root.join(".popsicle/state.db").exists());

    let _ = fs::remove_dir_all(root);
}

/// CollabI9: checkouts with the same `workspace_id` (a worktree, another
/// clone) share one state directory; nothing lands in either repository.
#[test]
fn checkouts_with_one_workspace_id_share_state() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "bug",
            "shared",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let other = temp_workspace();
    fs::copy(
        root.join(".popsicle/project.yaml"),
        other.join(".popsicle/project.yaml"),
    )
    .expect("same workspace_id");
    let seen = LocalWorkspace::open_at(other.clone()).expect("open second checkout");
    assert_eq!(
        seen.get_issue(&issue.key).expect("shared issue").title,
        "shared"
    );
    for checkout in [&root, &other] {
        assert!(!checkout.join(".popsicle/state.db").exists());
        assert!(!checkout.join(".popsicle/runs").exists());
    }
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(other);
}

#[test]
fn tsv_issue_close_requires_completed_run() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "bug",
            "close me",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-open")
        .expect("start issue");

    let err = store.close_issue(&issue.key, None).unwrap_err();
    assert!(format!("{err}").contains("active-run"));

    store
        .complete_stage("implement", &run.run_id, false)
        .expect("complete stage");
    let closed = store.close_issue(&issue.key, None).expect("close issue");
    assert_eq!(closed.status, "done");

    drop(store);
    let reloaded = LocalWorkspace::open_at(root.clone()).expect("reload");
    assert_eq!(reloaded.get_issue(&issue.key).expect("get").status, "done");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn tsv_doc_check_fails_stub_and_passes_filled_doc() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "bug",
            "doc check",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-open")
        .expect("start issue");
    let doc = store
        .create_doc("shadow-implementer", "artifact", &run.run_id)
        .expect("create doc");

    // Fresh stub: frontmatter ok, body is just the heading.
    let stub = store.check_doc(&doc.doc_id).expect("check stub");
    assert!(stub.file_exists);
    assert!(stub.frontmatter_complete);
    assert!(!stub.body_filled);
    assert!(!stub.passed);

    // Placeholders keep the check failing even with prose.
    let abs = root.join(&doc.file_path);
    let content = fs::read_to_string(&abs).expect("read doc");
    fs::write(&abs, format!("{content}\nSome prose. [TBD: fill]\n")).expect("write");
    let with_placeholder = store.check_doc(&doc.doc_id).expect("check placeholder");
    assert!(with_placeholder.body_filled);
    assert_eq!(with_placeholder.placeholder_count, 1);
    assert!(!with_placeholder.passed);

    // Real content with checkboxes passes and reports counts.
    let content = fs::read_to_string(&abs).expect("read doc");
    fs::write(
        &abs,
        content.replace("[TBD: fill]", "done.\n\n- [x] fixed\n- [ ] follow-up"),
    )
    .expect("write");
    let filled = store.check_doc(&doc.doc_id).expect("check filled");
    assert!(filled.passed);
    assert_eq!(filled.checkboxes_total, 2);
    assert_eq!(filled.checkboxes_checked, 1);

    let _ = fs::remove_dir_all(root);
}

/// Regression: `inject_on_run` must not write the multi-line project context
/// (which may contain `---`) into the artifact frontmatter — it prematurely
/// closed the line-oriented YAML frontmatter and made `doc check` report
/// `frontmatter_complete:false`. The context is now returned in the CLI
/// response instead, and the artifact frontmatter stays parseable.
#[test]
fn inject_on_run_keeps_artifact_frontmatter_parseable() {
    use cli_ux::project_config::ensure_project_config;
    use cli_ux::project_context::save_project_context;

    let root = temp_workspace();
    ensure_project_config(&root).expect("project config (inject_on_run default true)");
    // PROJECT_CONTEXT.md with a `---` horizontal rule inside the engineering profile.
    save_project_context(
        &root,
        "# Project Context\n\n## 工程画像\n\nRust workspace.\n\n---\n\nMore facts.\n",
    )
    .expect("save project context");

    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "bug",
            "inject frontmatter",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-open")
        .expect("start issue");
    let doc = store
        .create_doc("shadow-implementer", "artifact", &run.run_id)
        .expect("create doc");

    // The multi-line preferences are surfaced in the CLI response, not the file.
    assert!(doc.agent_context.contains("[Project context]"));
    assert!(doc.agent_context.contains("Rust workspace"));

    let content = fs::read_to_string(root.join(&doc.file_path)).expect("read artifact");
    assert!(
        !content.contains("[Project context]"),
        "injected block must not be written into the artifact: {content}"
    );

    // Frontmatter stays intact: fresh stub parses cleanly (just needs a body).
    let stub = store.check_doc(&doc.doc_id).expect("check stub");
    assert!(
        stub.frontmatter_complete,
        "frontmatter should parse even with `---` in PROJECT_CONTEXT.md"
    );

    let _ = fs::remove_dir_all(root);
}

#[test]
fn tsv_pipeline_status_uses_stable_status_strings() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "bug",
            "status strings",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-open")
        .expect("start issue");

    let status = store.pipeline_status(&run.run_id).expect("pipeline status");
    assert_eq!(status.run_status, "in_progress");
    assert_eq!(status.stages[0]["status"], "in_progress");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn tsv_gated_stage_requires_confirm_but_open_stage_does_not() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");

    let open_issue = store
        .create_issue(
            "bug",
            "open stage",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create open issue");
    let open_run = store
        .start_issue(&open_issue.key, "", "test-open")
        .expect("start open run");
    let open_stage = store
        .pipeline_status(&open_run.run_id)
        .expect("open status")
        .current_stage;
    store
        .complete_stage(&open_stage, &open_run.run_id, false)
        .expect("complete open stage without confirm");

    let gated_issue = store
        .create_issue(
            "bug",
            "gated stage",
            "cli-ux",
            Some("test-gated"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create gated issue");
    let gated_run = store
        .start_issue(&gated_issue.key, "", "test-gated")
        .expect("start gated run");
    let gated_stage = store
        .pipeline_status(&gated_run.run_id)
        .expect("gated status")
        .current_stage;
    let err = store
        .complete_stage(&gated_stage, &gated_run.run_id, false)
        .expect_err("gated stage should require confirm");
    assert!(err.to_string().contains("lock:"));
    store
        .complete_stage(&gated_stage, &gated_run.run_id, true)
        .expect("complete gated stage with confirm");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn auto_approval_mode_completes_gated_stage_without_confirm() {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");

    let issue = store
        .create_issue(
            "bug",
            "auto gated",
            "cli-ux",
            Some("test-gated"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-gated")
        .expect("start run");
    let stage = store
        .pipeline_status(&run.run_id)
        .expect("status")
        .current_stage;
    store
        .complete_stage(&stage, &run.run_id, false)
        .expect("auto mode completes gated stage without confirm");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn delegate_dangerous_mode_splits_gated_and_cutover() {
    let root = temp_workspace();
    write_approval_mode(&root, "delegate-dangerous");
    write_pipeline(
        &root,
        "test-cutover",
        r#"name: test-cutover
description: dangerous gated stage
stages:
  - name: cutover
    description: cutover gate
    requires_approval: true
"#,
    );
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");

    let review_issue = store
        .create_issue(
            "bug",
            "delegate review",
            "cli-ux",
            Some("test-gated"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create review issue");
    let review_run = store
        .start_issue(&review_issue.key, "", "test-gated")
        .expect("start review run");
    let review_stage = store
        .pipeline_status(&review_run.run_id)
        .expect("review status")
        .current_stage;
    store
        .complete_stage(&review_stage, &review_run.run_id, false)
        .expect("delegate completes non-dangerous gated stage");

    let cutover_issue = store
        .create_issue(
            "bug",
            "delegate cutover",
            "cli-ux",
            Some("test-cutover"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create cutover issue");
    let cutover_run = store
        .start_issue(&cutover_issue.key, "", "test-cutover")
        .expect("start cutover run");
    let cutover_stage = store
        .pipeline_status(&cutover_run.run_id)
        .expect("cutover status")
        .current_stage;
    let err = store
        .complete_stage(&cutover_stage, &cutover_run.run_id, false)
        .expect_err("cutover still requires confirm in delegate mode");
    assert!(err.to_string().contains("lock:"));
    store
        .complete_stage(&cutover_stage, &cutover_run.run_id, true)
        .expect("cutover with confirm");

    let _ = fs::remove_dir_all(root);
}

#[test]
fn auto_mode_cannot_bypass_a_failing_machine_gate() {
    // feedback #19/P4/H6: the machine gate axis runs in EVERY approval_mode.
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_pipeline(
        &root,
        "test-gate-fail",
        r#"name: test-gate-fail
description: stage with a failing machine gate
stages:
  - name: implement
    description: gated by a check whose command fails
    requires_approval: false
    gate:
      - check: unit
"#,
    );
    cli_ux::test_support::write_project_yaml(
        &root,
        "workflow:\n  approval_mode: auto\nchecks:\n  unit: {run: \"exit 7\"}\n",
    );
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "technical",
            "gate fail",
            "cli-ux",
            Some("test-gate-fail"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-gate-fail")
        .expect("start run");
    let stage = store
        .pipeline_status(&run.run_id)
        .expect("status")
        .current_stage;
    let err = store
        .complete_stage(&stage, &run.run_id, false)
        .expect_err("auto mode must NOT bypass a failing gate");
    let msg = err.to_string();
    assert!(msg.contains("gate:"), "expected gate error, got: {msg}");
    assert!(
        msg.contains("check:unit") && msg.contains("exited 7"),
        "detail missing: {msg}"
    );

    // The failed attempt is on record, with the command and its exit code.
    let evidence = cli_ux::load_evidence(&Workspace::at(root.clone()).unwrap(), &run.run_id);
    assert_eq!(evidence.checks.len(), 1);
    assert_eq!(evidence.checks[0].status, "failed");
    assert_eq!(evidence.checks[0].exit_code, Some(7));

    let _ = fs::remove_dir_all(root);
}

#[test]
fn passing_machine_gate_allows_completion() {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_pipeline(
        &root,
        "test-gate-pass",
        r#"name: test-gate-pass
description: stage with a passing machine gate
stages:
  - name: implement
    description: gated by a check whose command passes
    requires_approval: false
    gate:
      - check: unit
      - check: e2e
"#,
    );
    cli_ux::test_support::write_project_yaml(&root, "workflow:\n  approval_mode: auto\nchecks:\n  unit: {run: \"true\"}\n  e2e: {skip: \"no environment\"}\n");
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "technical",
            "gate pass",
            "cli-ux",
            Some("test-gate-pass"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-gate-pass")
        .expect("start run");
    let stage = store
        .pipeline_status(&run.run_id)
        .expect("status")
        .current_stage;
    store
        .complete_stage(&stage, &run.run_id, false)
        .expect("passing gate completes the stage");
    let evidence = cli_ux::load_evidence(&Workspace::at(root.clone()).unwrap(), &run.run_id);
    let statuses: Vec<&str> = evidence.checks.iter().map(|c| c.status.as_str()).collect();
    assert_eq!(statuses, vec!["passed", "skipped"]);

    let _ = fs::remove_dir_all(root);
}

#[test]
fn fresh_workspace_uses_bundled_pipelines_and_numbers_from_one() {
    let root = cli_ux::test_support::unique_temp_path("bootstrap-test");
    fs::create_dir_all(root.join("products/demo-proj")).expect("create fresh dir");
    cli_ux::test_support::ensure_checkout(&root);

    let workspace = Workspace::at(root.clone()).unwrap();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open fresh workspace");
    store.init().expect("init fresh workspace");
    let _ = &workspace;
    // Bundled pipelines are read from the module / binary, never copied in.
    assert!(!root
        .join(".popsicle/pipelines/migration-bootstrap.pipeline.yaml")
        .exists());

    let issue = store
        .create_issue(
            "technical",
            "first issue in fresh workspace",
            "demo-proj",
            Some("migration-bootstrap"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create first issue");
    assert_eq!(issue.key, "PROJ-1");

    // Bundled pipeline is loadable end-to-end via start_issue.
    let run = store
        .start_issue(&issue.key, "", "migration-bootstrap")
        .expect("start with bundled pipeline");
    let status = store.pipeline_status(&run.run_id).expect("status");
    assert_eq!(status.pipeline_name, "migration-bootstrap");
    assert_eq!(status.current_stage, "init");

    let _ = fs::remove_dir_all(root);
}

fn write_slice_delivery_gate_product(root: &Path) {
    let task_dir = root.join("products/cli-ux/tasks/daily-ops");
    fs::create_dir_all(&task_dir).expect("task dir");
    fs::create_dir_all(root.join("products/cli-ux/intents")).expect("intents");
    fs::write(
        task_dir.join("T-CU-0098-gate-local.md"),
        r#"---
task_id: T-CU-0098
title: "local gate task"
journey_stage: daily-ops
related_intents:
  - cli-ux/gate#LocalGateIntent
---
# local gate
"#,
    )
    .expect("task");
    fs::write(
        root.join("products/cli-ux/intents/gate.intent"),
        r#"type LocalGateResult { ok: Bool }
intent LocalGateIntent(r: LocalGateResult) {
  require true
  ensure r.ok' == true
}
"#,
    )
    .expect("intent");
    write_pipeline(
        root,
        "migration-slice-delivery",
        r#"name: slice-delivery
description: gate test
stages:
  - name: implement
    skill: shadow-implementer
    description: impl
    requires_approval: false
"#,
    );
}

#[test]
fn bugfix_create_rejects_intent_spec_mismatch() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open");
    let err = store
        .create_issue(
            "product",
            "补 realized_by",
            "cli-ux",
            Some("fix-regression"),
            "medium",
            "改 products/cli-ux/intents/contracts.intent",
            &[],
            &[],
        )
        .expect_err("expected bugfix-gate");
    let msg = err.to_string();
    assert!(
        msg.contains("fix-regression-gate:product-type")
            || msg.contains("fix-regression-gate:intent-content")
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn slice_delivery_create_rejects_proposed_with_delivery_pipeline() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open");
    let err = store.create_issue(
        "technical",
        "bad combo",
        "cli-ux",
        Some("migration-slice-delivery"),
        "medium",
        "desc",
        &[],
        &[("new thing".into(), Some("daily-ops".into()))],
    );
    assert!(err.is_err());
    assert!(err.unwrap_err().to_string().contains("create-proposed"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn slice_delivery_start_requires_task_id_in_description() {
    let root = temp_workspace();
    write_slice_delivery_gate_product(&root);
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open");
    let issue = store
        .create_issue(
            "technical",
            "gate",
            "cli-ux",
            Some("migration-slice-delivery"),
            "medium",
            "no task id in body",
            &["T-CU-0098"],
            &[],
        )
        .expect("create");
    let err = store.start_issue(&issue.key, "", "");
    assert!(err.is_err());
    assert!(err
        .unwrap_err()
        .to_string()
        .contains("description-missing-task"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn slice_delivery_start_passes_with_valid_links_and_description() {
    let root = temp_workspace();
    // References resolve through `intent symbols` (intent >= 0.3).
    if cli_ux::intent_cli::require_intent(&root).is_err() {
        assert!(
            std::env::var_os("POPSICLE_REQUIRE_INTENT").is_none(),
            "POPSICLE_REQUIRE_INTENT is set but intent >= 0.3 is unavailable"
        );
        eprintln!("skipping: intent >= 0.3 not available (set INTENT_BIN)");
        return;
    }
    write_slice_delivery_gate_product(&root);
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open");
    let issue = store
        .create_issue(
            "technical",
            "gate ok",
            "cli-ux",
            Some("migration-slice-delivery"),
            "medium",
            "交付 T-CU-0098 能力",
            &["T-CU-0098"],
            &[],
        )
        .expect("create");
    store
        .start_issue(&issue.key, "", "")
        .expect("start should pass gate");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn issue_link_replace_and_drop_proposed() {
    let root = temp_workspace();
    write_slice_delivery_gate_product(&root);
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open");
    let issue = store
        .create_issue(
            "technical",
            "link me",
            "cli-ux",
            Some("test-open"),
            "medium",
            "proposed only",
            &[],
            &[("New task".into(), Some("daily-ops".into()))],
        )
        .expect("create");
    let links = store
        .link_issue_tasks(&issue.key, &["T-CU-0098"], true, true)
        .expect("link");
    assert_eq!(links.iter().filter(|l| l.role == "linked").count(), 1);
    assert!(links.iter().all(|l| l.role != "proposed"));
    assert_eq!(links[0].task_id.as_deref(), Some("T-CU-0098"));
    assert_eq!(links[0].source, "issue-link");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn tsv_start_issue_rejects_duplicate_active_run_and_spec_mismatch() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "bug",
            "guards",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");

    let epic = store
        .create_issue(
            "technical",
            "epic link",
            "cli-ux",
            Some("fix-regression"),
            "medium",
            "",
            &["T-CU-0001"],
            &[],
        )
        .expect("create epic issue");
    let links = store.list_issue_tasks(&epic.key).expect("task links");
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].role, "linked");
    assert_eq!(links[0].task_id.as_deref(), Some("T-CU-0001"));

    let mismatch = store.start_issue(&issue.key, "other-product", "test-open");
    assert!(mismatch.is_err());
    assert!(mismatch.unwrap_err().to_string().contains("product-lock"));

    let first = store
        .start_issue(&issue.key, "", "test-open")
        .expect("first start");

    let duplicate = store.start_issue(&issue.key, "", "test-open");
    assert!(duplicate.is_err());
    assert!(duplicate.unwrap_err().to_string().contains("active-run"));

    let reloaded = LocalWorkspace::open_at(root.clone()).expect("reload");
    let shown = reloaded.get_issue(&issue.key).expect("get issue");
    assert_eq!(shown.status, "in_progress");
    assert_eq!(shown.product_id, "cli-ux");

    let runs = reloaded.run_ids_for_issue(&issue.key);
    assert_eq!(runs, vec![first.run_id]);

    let _ = fs::remove_dir_all(root);
}

#[test]
fn issue_tasks_multi_linked_and_proposed_persist() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");

    let issue = store
        .create_issue(
            "technical",
            "task links",
            "cli-ux",
            None,
            "medium",
            "multi task",
            &["T-CU-0001", "T-CU-0002"],
            &[("新旅程".into(), Some("daily-ops".into()))],
        )
        .expect("create issue");

    let links = store.list_issue_tasks(&issue.key).expect("links");
    assert_eq!(links.len(), 3);
    assert_eq!(links[0].role, "linked");
    assert_eq!(links[0].task_id.as_deref(), Some("T-CU-0001"));
    assert_eq!(links[1].task_id.as_deref(), Some("T-CU-0002"));
    assert_eq!(links[2].role, "proposed");
    assert_eq!(links[2].proposed_title.as_deref(), Some("新旅程"));

    drop(store);
    let reloaded = LocalWorkspace::open_at(root.clone()).expect("reload");
    let again = reloaded.list_issue_tasks(&issue.key).expect("reload links");
    assert_eq!(again.len(), 3);

    let _ = fs::remove_dir_all(root);
}

#[test]
fn stage_with_a_skill_needs_a_passing_document() {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_pipeline(
        &root,
        "test-doc",
        r#"name: test-doc
description: a stage that produces a document
stages:
  - name: implement
    skill: shadow-implementer
    description: needs its document
"#,
    );
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "technical",
            "doc",
            "cli-ux",
            Some("test-doc"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-doc")
        .expect("start run");

    let err = store
        .complete_stage("implement", &run.run_id, false)
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("doc-required:implement:shadow-implementer"),
        "{err}"
    );

    let doc = store
        .create_doc("shadow-implementer", "impl", &run.run_id)
        .expect("create doc");
    let err = store
        .complete_stage("implement", &run.run_id, false)
        .unwrap_err();
    assert!(err.to_string().contains("doc-check:implement"), "{err}");

    let path = root.join(&doc.file_path);
    let content = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{content}\n实现了产品更新接口。\n")).unwrap();
    store
        .complete_stage("implement", &run.run_id, false)
        .expect("a filled document lets the stage complete");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn closing_without_a_completed_run_needs_a_reason() {
    let root = temp_workspace();
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "bug",
            "dup",
            "cli-ux",
            Some("test-open"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let err = store.close_issue(&issue.key, None).unwrap_err();
    assert!(err.to_string().contains("no-completed-run"), "{err}");
    let closed = store
        .close_issue(&issue.key, Some("与 PROJ-9 重复"))
        .expect("close with a reason");
    assert_eq!(closed.status, "done");
    assert!(closed.description.contains("与 PROJ-9 重复"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn delivery_run_may_not_change_requirements() {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_pipeline(
        &root,
        "test-delivery",
        r#"name: test-delivery
description: delivery boundary
boundary: delivery
stages:
  - name: implement
    description: code only
"#,
    );
    let intents = root.join("products/cli-ux/intents");
    fs::create_dir_all(&intents).unwrap();
    fs::write(intents.join("product.intent"), "type T { a: Int }\n").unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .expect("git")
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["-c", "user.email=t@t", "-c", "user.name=t", "add", "-A"]);
    git(&[
        "-c",
        "user.email=t@t",
        "-c",
        "user.name=t",
        "commit",
        "-qm",
        "base",
    ]);

    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "technical",
            "b",
            "cli-ux",
            Some("test-delivery"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-delivery")
        .expect("start");
    fs::write(
        intents.join("product.intent"),
        "type T { a: Int  b: Bool }\n",
    )
    .unwrap();
    let err = store
        .complete_stage("implement", &run.run_id, false)
        .unwrap_err();
    assert!(
        err.to_string().contains("boundary:implement")
            && err.to_string().contains("product.intent"),
        "{err}"
    );
    git(&[
        "checkout",
        "-q",
        "--",
        "products/cli-ux/intents/product.intent",
    ]);
    store
        .complete_stage("implement", &run.run_id, false)
        .expect("without requirement changes the stage completes");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn another_runs_commit_does_not_count_against_this_runs_boundary() {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_pipeline(
        &root,
        "test-delivery",
        "name: test-delivery\ndescription: delivery boundary\nboundary: delivery\nstages:\n  - name: implement\n    description: code only\n",
    );
    let intents = root.join("products/cli-ux/intents");
    fs::create_dir_all(&intents).unwrap();
    fs::write(intents.join("product.intent"), "type T { a: Int }\n").unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.email=t@t", "-c", "user.name=t"])
            .args(args)
            .current_dir(&root)
            .output()
            .expect("git")
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "base"]);

    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "technical",
            "b",
            "cli-ux",
            Some("test-delivery"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-delivery")
        .expect("start");
    // A spec run lands a requirement change while this delivery run is open.
    fs::write(
        intents.join("product.intent"),
        "type T { a: Int  b: Bool }\n",
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&[
        "commit",
        "-qm",
        "spec: add b\n\nrun: 0000ffff-other-spec-run",
    ]);
    store
        .complete_stage("implement", &run.run_id, false)
        .expect("another run's commit is not this run's change");
    let _ = fs::remove_dir_all(root);
}

/// A delivery run whose base predates a requirement change by another run:
/// returns the workspace, the open run and a `git` helper (PROJ-8).
fn delivery_run_with_foreign_intent_commit(
    message: &str,
) -> (PathBuf, LocalWorkspace, String, impl Fn(&[&str]) -> String) {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_pipeline(
        &root,
        "test-delivery",
        "name: test-delivery\ndescription: delivery boundary\nboundary: delivery\nstages:\n  - name: implement\n    description: code only\n",
    );
    let intents = root.join("products/cli-ux/intents");
    fs::create_dir_all(&intents).unwrap();
    fs::write(intents.join("product.intent"), "type T { a: Int }\n").unwrap();
    let dir = root.clone();
    let git = move |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args([
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .current_dir(&dir)
            .output()
            .expect("git");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "base"]);
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let issue = store
        .create_issue(
            "technical",
            "b",
            "cli-ux",
            Some("test-delivery"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-delivery")
        .expect("start");
    fs::write(
        intents.join("product.intent"),
        "type T { a: Int  b: Bool }\n",
    )
    .unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", message]);
    (root, store, run.run_id, git)
}

#[test]
fn a_capitalized_run_trailer_names_another_run() {
    let (root, mut store, run, _git) =
        delivery_run_with_foreign_intent_commit("spec: add b\n\nRun: 0000ffff-other-spec-run");
    store
        .complete_stage("implement", &run, false)
        .expect("`Run:` names another run as `run:` does");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_commit_another_run_promoted_does_not_count_against_this_run() {
    // The merged spec commits carry no run line, but the spec run pinned the product at them.
    let (root, mut store, run, git) = delivery_run_with_foreign_intent_commit("spec: add b");
    let err = store.complete_stage("implement", &run, false).unwrap_err();
    assert!(err.to_string().contains("boundary:implement"), "{err}");
    let pinned = git(&["rev-parse", "HEAD"]);
    store.pin_product("cli-ux", Some(&pinned)).expect("pin");
    store
        .complete_stage("implement", &run, false)
        .expect("a commit reachable from another run's pin is not this run's change");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn a_commit_on_the_remote_default_branch_does_not_count_but_this_runs_own_does() {
    let (root, mut store, run, git) = delivery_run_with_foreign_intent_commit("spec: add b");
    let origin = root.with_extension("origin.git");
    git(&["init", "-q", "--bare", origin.to_str().unwrap()]);
    git(&["remote", "add", "origin", origin.to_str().unwrap()]);
    git(&["push", "-q", "origin", "main"]);
    git(&["fetch", "-q", "origin"]);
    git(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    store
        .complete_stage("implement", &run, false)
        .expect("a commit already on origin's default branch is not this run's change");

    // A later requirement change committed by this run (no run line) still counts.
    let (root2, mut store2, run2, git2) = delivery_run_with_foreign_intent_commit("spec: add b");
    let origin2 = root2.with_extension("origin.git");
    git2(&["init", "-q", "--bare", origin2.to_str().unwrap()]);
    git2(&["remote", "add", "origin", origin2.to_str().unwrap()]);
    git2(&["push", "-q", "origin", "HEAD~1:refs/heads/main"]);
    git2(&["fetch", "-q", "origin"]);
    git2(&[
        "symbolic-ref",
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/main",
    ]);
    let err = store2
        .complete_stage("implement", &run2, false)
        .unwrap_err();
    assert!(
        err.to_string().contains("boundary:implement")
            && err.to_string().contains("product.intent"),
        "{err}"
    );
    for dir in [root, origin, root2, origin2] {
        let _ = fs::remove_dir_all(dir);
    }
}

/// A linked worktree (`.git` is a file) sharing the id is not a "copied project".
#[test]
fn worktree_sharing_the_id_is_not_reported_as_a_copy() {
    let root = temp_workspace();
    LocalWorkspace::open_at(root.clone())
        .expect("open main checkout")
        .init()
        .expect("create state");
    let wt = temp_workspace();
    fs::copy(
        root.join(".popsicle/project.yaml"),
        wt.join(".popsicle/project.yaml"),
    )
    .expect("same workspace_id");
    fs::write(wt.join(".git"), "gitdir: /elsewhere/.git/worktrees/x\n").expect(".git file");
    let store = LocalWorkspace::open_at(wt.clone()).expect("open worktree");
    let roots = cli_ux::workspace::load_roots(&store.workspace);
    let kinds: Vec<&str> = roots.iter().map(|r| r.kind.as_str()).collect();
    assert_eq!(kinds, vec!["checkout", "worktree"]);
    let _ = fs::remove_dir_all(root);
    let _ = fs::remove_dir_all(wt);
}

/// A live intent-coder root holding one skill whose `pdr` artifact must land
/// under `products/{product}/decisions/pdr/`, and a one-stage pipeline using it.
fn write_landing_skill(root: &Path) {
    let skill = root.join("intent-coder/skills/test-lander");
    fs::create_dir_all(skill.join("templates")).unwrap();
    fs::write(skill.join("templates/pdr.md"), "# PDR\n").unwrap();
    fs::write(
        root.join("intent-coder/module.yaml"),
        "name: intent-coder\nversion: \"0.0.0\"\n",
    )
    .unwrap();
    fs::write(
        skill.join("skill.yaml"),
        r#"name: test-lander
artifacts:
  - type: record
  - type: pdr
    template: templates/pdr.md
    lands_at: ["products/{product}/decisions/pdr/PDR-*.md"]
workflow:
  initial: drafting
  states:
    drafting:
      transitions: []
"#,
    )
    .unwrap();
    write_pipeline(
        root,
        "test-landing",
        r#"name: test-landing
description: a stage whose skill must land a PDR
stages:
  - name: prd
    skill: test-lander
    description: writes a PDR
"#,
    );
}

/// Starts a `test-landing` run with a filled stage document; returns the run id.
fn start_landing_run(store: &mut LocalWorkspace, root: &Path) -> String {
    let issue = store
        .create_issue(
            "technical",
            "landing",
            "cli-ux",
            Some("test-landing"),
            "medium",
            "",
            &[],
            &[],
        )
        .expect("create issue");
    let run = store
        .start_issue(&issue.key, "", "test-landing")
        .expect("start run");
    let doc = store
        .create_doc("test-lander", "pdr", &run.run_id)
        .expect("create doc");
    let path = root.join(&doc.file_path);
    let content = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{content}\n写了 PDR。\n")).unwrap();
    run.run_id
}

/// PDR-014: an artifact a skill declares `lands_at` for must be written to a
/// matching path by this run; a matching file from before the run does not
/// count.
#[test]
fn a_declared_artifact_must_be_landed_by_this_run() {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_landing_skill(&root);
    let pdr = root.join("products/cli-ux/decisions/pdr");
    fs::create_dir_all(&pdr).unwrap();
    fs::write(pdr.join("PDR-001-old.md"), "# PDR-001\n").unwrap();
    let git = |args: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.email=t@t", "-c", "user.name=t"])
            .args(args)
            .current_dir(&root)
            .output()
            .expect("git")
            .status
            .success();
        assert!(ok, "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "base"]);

    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let run_id = start_landing_run(&mut store, &root);
    let missing = format!(
        "invalid state: landing:prd:test-lander/pdr:products/cli-ux/decisions/pdr/PDR-*.md: \
         no file matching it was added or changed by this run; write the pdr there, then rerun \
         `popsicle pipeline stage complete prd --run {run_id}`"
    );

    // PDR-001 predates the run, so it does not count as this run's PDR.
    let err = store.complete_stage("prd", &run_id, false).unwrap_err();
    assert_eq!(err.to_string(), missing);

    fs::write(pdr.join("PDR-002-new.md"), "# PDR-002\n").unwrap();
    store
        .complete_stage("prd", &run_id, false)
        .expect("a PDR written by this run lets the stage complete");
    let _ = fs::remove_dir_all(root);
}

/// Without a git base the run's own writes cannot be told apart, so a
/// matching file is enough.
#[test]
fn without_a_git_base_a_matching_file_is_enough() {
    let root = temp_workspace();
    write_approval_mode(&root, "auto");
    write_landing_skill(&root);
    let mut store = LocalWorkspace::open_at(root.clone()).expect("open workspace");
    let run_id = start_landing_run(&mut store, &root);

    // `pipeline next` names the required landing before any work is done.
    let package = store.stage_work_package(&run_id).expect("work package");
    let skills: serde_json::Value = serde_json::from_str(&package["skills"]).unwrap();
    assert_eq!(
        skills[0]["templates"],
        serde_json::json!([{
            "artifact": "pdr",
            "path": "intent-coder/skills/test-lander/templates/pdr.md",
            "lands_at": ["products/cli-ux/decisions/pdr/PDR-*.md"],
        }])
    );

    let err = store.complete_stage("prd", &run_id, false).unwrap_err();
    assert_eq!(
        err.to_string(),
        format!(
            "invalid state: landing:prd:test-lander/pdr:products/cli-ux/decisions/pdr/PDR-*.md: \
             no file matches it; write the pdr there, then rerun \
             `popsicle pipeline stage complete prd --run {run_id}`"
        )
    );

    let pdr = root.join("products/cli-ux/decisions/pdr");
    fs::create_dir_all(&pdr).unwrap();
    fs::write(pdr.join("PDR-001-first.md"), "# PDR-001\n").unwrap();
    store
        .complete_stage("prd", &run_id, false)
        .expect("a matching PDR lets the stage complete");
    let _ = fs::remove_dir_all(root);
}
