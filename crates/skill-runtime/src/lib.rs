//! # skill-runtime
//!
//! The pipeline engine: skills and pipelines from yaml, stage state machine,
//! run sessions. Mirrors the intents in `products/skill-runtime/intents/`.
//!
//! - [`domain`] / [`state_machine`] / [`runs`] — pure domain + acceptance intents
//! - [`loader`] / [`skill_load`] — load `skill.yaml` + `.pipeline.yaml` from disk
//! - [`pipeline_session`] — orchestrate pipeline runs
//! - [`inspect`] — read-only status
//! - [`session_span`] — telemetry hooks for run start / stage completion
//! - [`issue`] — minimal issue entity

pub mod domain;
pub mod inspect;
pub mod issue;
pub mod loader;
pub mod pipeline_session;
pub mod runs;
pub mod session_span;
pub mod skill_load;
pub mod state_machine;

pub use domain::{PipelineRun, PipelineRunStatus, Skill, SkillStatus, Stage, StageStatus};
pub use inspect::{PipelineStatusSnapshot, StageSnapshot};
pub use issue::{Issue, IssueType};
pub use loader::{
    load_pipelines_dir, load_skill, load_skills_dir, AssertGate, Boundary, GateSpec, LoadError,
    LoadedSkill, ManifestRecomputesGate, PipelineDef, PipelineStageDef, SkillArtifact,
    SKILL_LOAD_SCHEMA_VERSION,
};
pub use pipeline_session::{PipelineSession, SessionError};
pub use runs::{
    apply_skill_upgrade, bootstrap_to_first_pause, recover_blocked_pipeline, BootstrapError,
    RecoverError,
};
pub use session_span::{
    NoopSessionSpanSink, RecordingSessionSpanSink, SessionSpanContext, SessionSpanEvent,
    SessionSpanSink, SessionSpanSinkHandle,
};
pub use skill_load::{is_backward_compatible_upgrade, SkillLoadResult, StateMachine};
pub use state_machine::{
    advance_stage_with_approval, approved_before_completed, SkillState, StageAdvanceError,
};
