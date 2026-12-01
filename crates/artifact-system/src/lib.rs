//! # artifact-system
//!
//! popsicle's document-artifact engine: the `Document` model and the
//! document guards behind `popsicle doc check`. Every public operation mirrors
//! a Z3-verified intent in `products/artifact-system/intents/`:
//!
//! - [`document`] — `Document` + `to_file_content`/`from_file_content`
//!   (`DocumentRoundTrips`): any body round-trips byte-exactly.
//! - [`guard`] — `check_guard` + the `UpstreamApprovalChecker` port
//!   (`EvaluateGuard`, `GuardChecklistCompleteIffNoUnchecked`): every guard
//!   string yields a `GuardResult` or a deterministic `InvalidSkillDef` error,
//!   never a panic. The port references only artifact-owned types, so the
//!   dependency arrow stays skill-runtime → artifact-system.

pub mod document;
pub mod guard;

pub use document::Document;
pub use guard::{
    check_guard, checklist_outcome, count_checkboxes, guard_outcome_for, guard_recognized,
    GuardCheck, GuardError, GuardOutcome, GuardResult, UpstreamApprovalChecker,
};
