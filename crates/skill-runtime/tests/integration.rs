//! Integration tests for loader, session, ADR-004 ports.

use std::path::PathBuf;

use skill_runtime::domain::StageStatus;
use skill_runtime::loader::{load_skill, PipelineDef, SKILL_LOAD_SCHEMA_VERSION};
use skill_runtime::pipeline_session::PipelineSession;
use skill_runtime::session_span::{RecordingSessionSpanSink, SessionSpanEvent};
use skill_runtime::SkillLoadResult;
use skill_runtime::StateMachine;

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

#[test]
fn load_skill_yaml_produces_adr002_result() {
    let path = fixtures_dir().join("demo-skill/skill.yaml");
    let loaded = load_skill(&path).expect("load fixture skill");
    assert_eq!(loaded.load_result.name, "demo-skill");
    assert_eq!(loaded.load_result.pkg_version, "1.2.3");
    assert_eq!(loaded.load_result.schema_version, SKILL_LOAD_SCHEMA_VERSION);
    assert_eq!(loaded.load_result.state_machine, StateMachine::canonical());
    assert_eq!(loaded.workflow_initial, "scoping");
}

#[test]
fn load_pipeline_yaml_and_run_session_happy_path() {
    let pipeline_path = fixtures_dir().join("demo.pipeline.yaml");
    let pipeline = PipelineDef::load(&pipeline_path).expect("load pipeline");
    pipeline.validate().expect("valid deps");

    let mut session = PipelineSession::new_pending("run-1", pipeline);
    session.start().expect("bootstrap");
    assert_eq!(
        session.run.status,
        skill_runtime::PipelineRunStatus::RunInProgress
    );
    assert_eq!(session.stages[0].status, StageStatus::StageInProgress);

    session.approve_current(42).expect("approve");
    session.complete_current().expect("complete stage 0");
    assert_eq!(session.run.current_stage_index, 1);
    assert_eq!(session.stages[1].status, StageStatus::StageInProgress);

    let snap = session.snapshot();
    assert_eq!(snap.pipeline_name, "demo-pipeline");
    assert_eq!(snap.current_stage_name(), Some("facts"));
}

#[test]
fn session_span_sink_emits_on_start_and_complete() {
    let pipeline_path = fixtures_dir().join("demo.pipeline.yaml");
    let pipeline = PipelineDef::load(&pipeline_path).unwrap();
    let recorder = std::sync::Arc::new(RecordingSessionSpanSink::default());
    let sink: skill_runtime::SessionSpanSinkHandle = recorder.clone();
    let mut session = PipelineSession::new_pending("run-span", pipeline).with_span_sink(sink);
    session.start().unwrap();
    session.approve_current(1).unwrap();
    session.complete_current().unwrap();

    let events = recorder.events.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert!(matches!(
        &events[0].1,
        SessionSpanEvent::PipelineStarted {
            stage_skill,
            ..
        } if stage_skill == "project-init"
    ));
    assert!(matches!(
        &events[1].1,
        SessionSpanEvent::StageCompleted {
            stage_skill,
            ..
        } if stage_skill == "project-init"
    ));
}

#[test]
fn recover_blocked_pipeline_session() {
    let pipeline_path = fixtures_dir().join("demo.pipeline.yaml");
    let pipeline = PipelineDef::load(&pipeline_path).unwrap();
    let mut session = PipelineSession::new_pending("run-2", pipeline);
    session.start().unwrap();
    session.fail_current().unwrap();
    session.recover_current().unwrap();
    assert_ne!(session.stages[0].status, StageStatus::StageError);
}

#[test]
fn skill_load_result_four_fields_unchanged() {
    let r = SkillLoadResult {
        name: "x".into(),
        pkg_version: "1".into(),
        schema_version: "1".into(),
        state_machine: StateMachine::canonical(),
    };
    let SkillLoadResult {
        name,
        pkg_version,
        schema_version,
        state_machine,
    } = r;
    assert_eq!(name, "x");
    assert_eq!(pkg_version, "1");
    assert_eq!(schema_version, "1");
    assert_eq!(state_machine.transitions.len(), 3);
}
