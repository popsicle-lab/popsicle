//! Golden baselines for `artifact-system`: document round-trip and guard outcomes.

use artifact_system::document::Document;
use artifact_system::guard::{check_guard, GuardError, GuardResult, UpstreamApprovalChecker};

/// G-001: document file content round-trips id, version, metadata, and body.
#[test]
fn golden_001_document_roundtrip() {
    let mut doc = Document::new("doc-1", "prd", "Artifact System PRD");
    doc.status = "final".into();
    doc.extra_frontmatter
        .insert("spec_id".into(), "slice-2-artifact-system".into());
    doc.body = "\n## Summary\n\nLeading blank line and trailing spaces   \n".into();

    let parsed = Document::from_file_content(&doc.to_file_content()).unwrap();
    assert_eq!(parsed, doc);

    let rev = parsed.new_revision("doc-2");
    assert_eq!(rev.version, 2);
    assert_eq!(rev.parent_id.as_deref(), Some("doc-1"));
    assert_eq!(rev.status, "active");
}

/// G-002: guard checks report checklist/section outcomes.
#[test]
fn golden_002_guard_sections_and_checklist() {
    let mut doc = Document::new("doc-guard", "prd", "Guard Demo");
    doc.body = "## Summary\n\nFilled.\n\n## Checklist\n\n- [x] one\n- [ ] two\n".into();

    let sections = check_guard("has_sections:Summary,Checklist", &doc, None).unwrap();
    assert!(sections.passed);

    let checklist = check_guard("checklist_complete:Checklist", &doc, None).unwrap();
    assert!(!checklist.passed);
    assert!(checklist.message.contains("1/2"));

    doc.body = doc.body.replace("- [ ] two", "- [x] two");
    let checklist = check_guard("checklist_complete:Checklist", &doc, None).unwrap();
    assert!(checklist.passed);
}

struct GoldenUpstreamChecker;

impl UpstreamApprovalChecker for GoldenUpstreamChecker {
    fn check_upstream_approved(&self, _doc: &Document) -> GuardResult {
        GuardResult {
            passed: true,
            guard_name: "upstream_approved".into(),
            message: "approved by golden checker".into(),
        }
    }
}

/// G-006: upstream_approved is an injected port, not an artifact-system dependency.
#[test]
fn golden_006_upstream_port_requires_checker() {
    let doc = Document::new("doc-upstream", "rfc", "ADR Port");

    assert!(matches!(
        check_guard("upstream_approved", &doc, None),
        Err(GuardError::InvalidSkillDef(_))
    ));

    let result = check_guard("upstream_approved", &doc, Some(&GoldenUpstreamChecker)).unwrap();
    assert!(result.passed);
    assert_eq!(result.message, "approved by golden checker");
}
