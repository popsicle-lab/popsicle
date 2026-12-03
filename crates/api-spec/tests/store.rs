//! Store API contract (ADR-042): against the in-process test host, and against
//! an external host when `POPSICLE_STORE_URL` / `POPSICLE_STORE_TOKEN` are set
//! (e.g. a running popsicle-team server).

use api_spec::store_contract::{run, StoreTarget};
use api_spec::test_host::TestHost;

fn assert_passes(t: &StoreTarget) {
    let results = run(t);
    let failed: Vec<_> = results.iter().filter(|c| c.outcome.is_err()).collect();
    assert!(failed.is_empty(), "{failed:#?}");
    assert!(results.len() >= 9);
}

#[test]
fn test_host_meets_the_store_contract() {
    let host = TestHost::start("contract-token");
    assert_passes(&StoreTarget {
        base: host.url.clone(),
        token: host.token.clone(),
    });
}

#[test]
fn external_store_meets_the_contract() {
    if let Some(t) = StoreTarget::from_env() {
        assert_passes(&t);
    }
}

#[test]
fn store_yaml_lists_every_endpoint() {
    let doc: serde_yaml::Value = serde_yaml::from_str(api_spec::STORE_YAML).unwrap();
    let paths = doc["paths"].as_mapping().unwrap();
    for p in [
        "/v1/store/{ws}",
        "/v1/store/{ws}/info",
        "/v1/store/{ws}/read",
        "/v1/store/{ws}/tx",
        "/v1/store/{ws}/tx/{tx}",
        "/v1/store/{ws}/tx/{tx}/commit",
        "/v1/store/{ws}/tx/{tx}/rollback",
        "/v1/store/{ws}/files",
        "/v1/store/{ws}/files/{path}",
    ] {
        assert!(paths.contains_key(p), "{p}");
    }
}
