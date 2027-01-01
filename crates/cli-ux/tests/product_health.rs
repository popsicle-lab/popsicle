//! Product health scanner tests.

use cli_ux::workspace_readers::scan_product_health;

#[test]
fn scan_cli_ux_product_health_ok() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let report = scan_product_health(root, "cli-ux").expect("health scan");
    assert!(report.task_count > 0);
    if cli_ux::intent_cli::require_intent(root).is_ok() {
        assert!(report.rule_count.unwrap() > 0);
        assert!(report.unresolved_intents.is_empty(), "{report:?}");
    }
    assert!(report.has_product_md);
    assert!(!report.journey_stages.is_empty());
}

/// `good`, `warn`, `critical` as the page shows them (ADR-022). A missing
/// ARCHITECTURE.md is told on its own and changes no level.
#[test]
fn the_level_follows_what_is_wrong_and_a_missing_architecture_is_told() {
    let base = cli_ux::test_support::unique_temp_path("product-health");
    let product = base.join("products/shop");
    let tasks = product.join("tasks/daily-ops");
    std::fs::create_dir_all(&tasks).unwrap();
    std::fs::create_dir_all(product.join("intents")).unwrap();
    let write = |rel: &str, text: &str| std::fs::write(product.join(rel), text).unwrap();
    let task = |more: &str| {
        let text = format!(
            "---\ntask_id: T-SH-0001\ntitle: pay\njourney_stage: daily-ops\n{more}---\n\n# pay\n"
        );
        write("tasks/daily-ops/T-SH-0001-pay.md", &text);
    };
    write("PRODUCT.md", "# Shop\n");
    write("ARCHITECTURE.md", "# Shop\n");
    write(
        "intents/orders.intent",
        "type Order {\n  paid: Bool\n}\n\nintent Pay(o: Order) {\n  modifies o.paid\n  ensure paid: o.paid' == true\n}\n",
    );
    task("last_verified: 2027-01-01\n");
    if cli_ux::intent_cli::require_intent(&base).is_err() {
        return;
    }
    let scan = || scan_product_health(&base, "shop").expect("health scan");
    let r = scan();
    assert_eq!((&*r.health, r.has_architecture_md), ("good", true), "{r:?}");
    assert!(r.hints.is_empty(), "{r:?}");

    std::fs::remove_file(product.join("ARCHITECTURE.md")).unwrap();
    let r = scan();
    assert_eq!((&*r.health, r.has_architecture_md), ("good", false));

    task("");
    let r = scan();
    assert_eq!((&*r.health, r.unverified_tasks), ("warn", 1), "{r:?}");

    task("related_next_tasks: [T-SH-0099]\nrelated_intents: [\"shop/orders#Gone\"]\n");
    let r = scan();
    assert_eq!((&*r.health, r.broken_refs), ("critical", 1), "{r:?}");
    assert_eq!(r.unresolved_intents, ["shop/orders#Gone"]);
    std::fs::remove_dir_all(&base).unwrap();
}
