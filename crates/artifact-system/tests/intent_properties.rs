//! Property tests mirroring the Z3-verified intents in
//! `products/artifact-system/intents/`. Each test name traces to a named intent
//! / contract so a reviewer can line them up 1:1.

use artifact_system::document::Document;
use artifact_system::guard::{
    check_guard, checklist_outcome, guard_outcome_for, guard_recognized, GuardError, GuardOutcome,
    GuardResult, UpstreamApprovalChecker,
};

// =====================================================================
// acceptance.intent › DocumentRoundTrips
//   require version >= 1; ensure body' == body, id' == id, version' == version
// =====================================================================

fn doc_with_body(body: &str) -> Document {
    let mut d = Document::new("doc-1", "prd", "Title With Spaces");
    d.body = body.to_string();
    d.extra_frontmatter
        .insert("spec_id".into(), "spec-xyz".into());
    d
}

#[test]
fn document_round_trips_preserves_body_id_version() {
    // Deliberately adversarial bodies — including the cases a `trim_start`
    // would have mangled (leading/trailing whitespace) and an embedded `\n---\n`.
    let bodies = [
        "",
        "## Background\nSome content.",
        "\n\nleading blank lines preserved",
        "trailing spaces preserved   ",
        "body containing a delimiter\n---\nstill fine",
        "unicode: 文档往返 ✅ café",
        "- [x] done\n- [ ] todo\n",
    ];
    for body in bodies {
        let d = doc_with_body(body);
        assert!(d.version >= 1, "precondition version >= 1");
        let serialized = d.to_file_content();
        let parsed = Document::from_file_content(&serialized)
            .unwrap_or_else(|e| panic!("parse failed for {body:?}: {e:?}"));
        assert_eq!(parsed.body, d.body, "body' == body for {body:?}");
        assert_eq!(parsed.id, d.id, "id' == id for {body:?}");
        assert_eq!(
            parsed.version, d.version,
            "version' == version for {body:?}"
        );
        // Full struct round-trips too (incl. opaque extra frontmatter).
        assert_eq!(parsed, d, "whole document round-trips for {body:?}");
    }
}

#[test]
fn document_new_revision_bumps_version_and_links_parent() {
    let d = doc_with_body("v1");
    let rev = d.new_revision("doc-2");
    assert_eq!(rev.version, d.version + 1);
    assert_eq!(rev.parent_id.as_deref(), Some(d.id.as_str()));
    assert_eq!(rev.status, "active");
    // A revision still round-trips.
    let parsed = Document::from_file_content(&rev.to_file_content()).unwrap();
    assert_eq!(parsed, rev);
}

// =====================================================================
// acceptance.intent › GuardChecklistCompleteIffNoUnchecked
//   (outcome == GuardPass) == (checkedBoxes == totalBoxes)
// =====================================================================

#[test]
fn guard_checklist_complete_iff_no_unchecked() {
    for total in 0u32..=6 {
        for checked in 0u32..=total {
            let outcome = checklist_outcome(total, checked);
            let pass = outcome == GuardOutcome::GuardPass;
            assert_eq!(
                pass,
                checked == total,
                "pass iff checked==total (total={total}, checked={checked})"
            );
        }
    }
}

#[test]
fn guard_checklist_complete_end_to_end_matches_box_counts() {
    let mut d = Document::new("d", "prd", "t");
    d.body = "## Tasks\n\n- [x] a\n- [ ] b\n".into();
    let r = check_guard("checklist_complete:Tasks", &d, None).unwrap();
    assert!(!r.passed, "one unchecked → fail");

    d.body = "## Tasks\n\n- [x] a\n- [x] b\n".into();
    let r = check_guard("checklist_complete:Tasks", &d, None).unwrap();
    assert!(r.passed, "all checked → pass");

    // Emptiness policy (orthogonal to the pure IFF): zero boxes → fail.
    d.body = "## Tasks\n\njust prose, no boxes\n".into();
    let r = check_guard("checklist_complete:Tasks", &d, None).unwrap();
    assert!(!r.passed, "zero boxes → not complete");
    assert!(r.message.contains("No checklist items"));
}

// =====================================================================
// invariants.intent › GuardResultIsTotal / EvaluateGuard
//   (!recognized) ==> outcome == GuardInvalid ; never panics
// contracts.intent C1 › UpstreamApprovalChecker port; missing checker → Invalid
// =====================================================================

struct AlwaysApprove;
impl UpstreamApprovalChecker for AlwaysApprove {
    fn check_upstream_approved(&self, _doc: &Document) -> GuardResult {
        GuardResult {
            passed: true,
            guard_name: "upstream_approved".into(),
            message: "ok".into(),
        }
    }
}

#[test]
fn unknown_guard_is_invalid_and_total() {
    let d = Document::new("d", "prd", "t");
    let guards = [
        "",
        "   ",
        "bogus",
        "has_sections",        // missing ':' → unknown
        "checklist_complete:", // empty section name is still recognized
        "definitely_not_a_guard:x",
        "; ; ;",                  // only empty fragments
        "has_sections:A;mystery", // unknown fragment in a chain
    ];
    for g in guards {
        // Totality: never panics.
        let outcome = guard_outcome_for(g, &d, None);
        // Each listed guard either is fully unrecognized or contains an
        // unrecognized fragment → propagates InvalidSkillDef (GuardInvalid),
        // EXCEPT "checklist_complete:" which is recognized (and will Fail/Pass).
        if g.trim() == "checklist_complete:" {
            assert_ne!(outcome, GuardOutcome::GuardInvalid);
        } else {
            assert_eq!(
                outcome,
                GuardOutcome::GuardInvalid,
                "unknown guard {g:?} → GuardInvalid"
            );
            assert!(matches!(
                check_guard(g, &d, None),
                Err(GuardError::InvalidSkillDef(_))
            ));
        }
    }
}

#[test]
fn recognized_guards_are_not_invalid() {
    let mut d = Document::new("d", "prd", "t");
    d.body = "## Summary\n\nReal filled content here.\n\n## Tasks\n\n- [x] a\n".into();
    for g in [
        "has_sections:Summary",
        "checklist_complete",
        "checklist_complete:Tasks",
    ] {
        assert!(guard_recognized(g));
        let outcome = guard_outcome_for(g, &d, None);
        assert_ne!(outcome, GuardOutcome::GuardInvalid, "{g} is recognized");
    }
}

#[test]
fn upstream_approved_requires_injected_checker() {
    let d = Document::new("d", "prd", "t");
    // Missing checker → deterministic InvalidSkillDef, never panic (contract C1).
    assert!(matches!(
        check_guard("upstream_approved", &d, None),
        Err(GuardError::InvalidSkillDef(_))
    ));
    // Injected checker → its GuardResult flows back.
    let r = check_guard("upstream_approved", &d, Some(&AlwaysApprove)).unwrap();
    assert!(r.passed);
}

#[test]
fn composed_guard_all_must_pass() {
    let mut d = Document::new("d", "prd", "t");
    d.body = "## Summary\n\nFilled.\n\n## Tasks\n\n- [x] a\n- [x] b\n".into();
    let ok = check_guard("has_sections:Summary;checklist_complete:Tasks", &d, None).unwrap();
    assert!(ok.passed, "both satisfied → pass: {}", ok.message);

    d.body = "## Summary\n\nFilled.\n\n## Tasks\n\n- [x] a\n- [ ] b\n".into();
    let bad = check_guard("has_sections:Summary;checklist_complete:Tasks", &d, None).unwrap();
    assert!(!bad.passed, "one fragment fails → fail");
}
