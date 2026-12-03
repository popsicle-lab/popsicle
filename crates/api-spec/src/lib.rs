//! popsicle HTTP API v1 (ADR-040, RFC-0002): the OpenAPI document and a
//! black-box conformance suite that runs against any implementation — the
//! local daemon (`popsicle serve`) or the team server.
//!
//! Fixture the target must provide: a project with product `demo` and a
//! pipeline `conformance` with one stage `work` (no gate, no skill, no
//! approval). [`FIXTURE_PIPELINE`] is its yaml.

use std::collections::BTreeSet;

pub const OPENAPI_YAML: &str = include_str!("../openapi.yaml");

/// `.popsicle/pipelines/conformance.pipeline.yaml` of the fixture project.
pub const FIXTURE_PIPELINE: &str = "name: conformance\ndescription: one open stage for API conformance\nstages:\n  - name: work\n    description: the only stage\n";

/// `(METHOD, path)` pairs declared in `openapi.yaml`.
pub fn declared_routes() -> BTreeSet<(String, String)> {
    let doc: serde_yaml::Value = serde_yaml::from_str(OPENAPI_YAML).expect("openapi.yaml parses");
    let mut out = BTreeSet::new();
    if let Some(paths) = doc.get("paths").and_then(|p| p.as_mapping()) {
        for (path, ops) in paths {
            for (method, _) in ops.as_mapping().into_iter().flatten() {
                out.insert((
                    method.as_str().unwrap_or_default().to_uppercase(),
                    path.as_str().unwrap_or_default().to_string(),
                ));
            }
        }
    }
    out
}

pub mod conformance;
pub mod store_contract;
#[cfg(feature = "test-host")]
pub mod test_host;

/// The store API (team mode, ADR-042).
pub const STORE_YAML: &str = include_str!("../store.yaml");
