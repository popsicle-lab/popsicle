//! The state-db contract a team server checks (`storage::schema_version`, ADR-042 Decision 4).
//! It has been the same since 0.12.0: a new op or table would leave the `popsicle-team` servers
//! in use refusing the client (PROJ-9, ADR-045). Change this value only together with a
//! team-server release.

#[test]
fn schema_version_is_unchanged_since_0_12() {
    assert_eq!(storage::schema_version(), "c5d82f219c614614");
}
