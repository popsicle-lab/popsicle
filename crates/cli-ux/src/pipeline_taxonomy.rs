//! Canonical pipeline ids and deprecated aliases (ADR-029).
//!
//! Pattern: `{domain}-{object?}-{phase}` — migration-* uses `slice`; daily work uses `feature-*`.

/// Migration slice delivery pipeline (Strangler cutover chain).
pub fn is_migration_slice_delivery(pipeline: &str) -> bool {
    pipeline == "migration-slice-delivery"
}

/// Spec-ready daily delivery pipeline.
pub fn is_feature_delivery(pipeline: &str) -> bool {
    pipeline == "feature-delivery"
}

/// Regression fix pipeline.
pub fn is_fix_regression(pipeline: &str) -> bool {
    pipeline == "fix-regression"
}

/// Repository Day-1 bootstrap pipeline (project-init → … → living-docs). The
/// `init` stage *creates* products, so a bootstrap issue is allowed to start
/// without an existing (or any) product — see feedback #3.
pub fn is_migration_bootstrap(pipeline: &str) -> bool {
    pipeline == "migration-bootstrap"
}

/// UI / catalog grouping label.
pub fn pipeline_domain(name: &str) -> &'static str {
    if name.starts_with("migration-") {
        return "migration";
    }
    if name.starts_with("feature-") {
        return "feature";
    }
    if name.starts_with("product-") {
        return "product";
    }
    if name.starts_with("doc-") {
        return "doc";
    }
    if name.starts_with("fix-") {
        return "fix";
    }
    if name.starts_with("arch-") {
        return "arch";
    }
    if name.starts_with("platform-") {
        return "platform";
    }
    "other"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_labels_follow_prefix() {
        assert_eq!(pipeline_domain("migration-slice-spec"), "migration");
        assert_eq!(pipeline_domain("feature-delivery"), "feature");
        assert_eq!(pipeline_domain("feature-arch-spec"), "feature");
        assert_eq!(pipeline_domain("doc-sync-weekly"), "doc");
    }
}
