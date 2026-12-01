//! Run the conformance suite against an external implementation:
//! `POPSICLE_API_URL=… POPSICLE_API_TOKEN=… cargo test -p api-spec`.
//! Without the variables this test does nothing (the local daemon is covered
//! by `crates/cli-ux/tests/api_conformance.rs`).

#[test]
fn external_target_conforms() {
    let Some(target) = api_spec::conformance::Target::from_env() else {
        return;
    };
    let failed: Vec<_> = api_spec::conformance::run(&target)
        .into_iter()
        .filter(|c| c.outcome.is_err())
        .collect();
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn openapi_declares_routes() {
    let routes = api_spec::declared_routes();
    assert!(routes.contains(&("GET".into(), "/v1/capabilities".into())));
    assert!(routes.len() > 40, "{}", routes.len());
}
