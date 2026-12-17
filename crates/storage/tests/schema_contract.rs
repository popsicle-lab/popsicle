//! The state-db contract a team server checks (`storage::schema_version`, ADR-042 Decision 4).
//! A patch release must not change it: a new op or table would leave `popsicle-team` servers of
//! the same release line refusing the client (PROJ-9). Change this value only together with a
//! team-server release.

#[test]
fn schema_version_is_unchanged_within_the_0_12_line() {
    assert_eq!(storage::schema_version(), "c5d82f219c614614");
}
