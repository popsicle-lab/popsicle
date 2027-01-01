//! The state-db contract a team server checks (`storage::schema_version`, ADR-042 Decision 4).
//! It was the same from 0.12.0 to 0.13.0. Topics and issue order came into the state db after
//! that (PDR-030): `popsicle-team` and every client have to be of that release or a later one.
//! Change this value only together with a team-server release.

#[test]
fn schema_version_is_unchanged_since_topics_are_in_the_state_db() {
    assert_eq!(storage::schema_version(), "dd905d04aaec1755");
}
