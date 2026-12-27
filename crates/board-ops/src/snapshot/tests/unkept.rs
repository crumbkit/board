//! A working tree's decision that met a file it could not read keeps no
//! slot, so the next query decides again. A superuser reads any file, so
//! there the fixtures cannot stage the failure and the tests pass at once.

use board_scenario::{Item, Scenario};

use super::decisions::query_as;
use crate::tests::{NOTE, NOTE_SCHEMA_PATH, PROJECT_SCHEMA, board, locked, unreadable};

/// How many entries a first and then a second query of `scenario` through
/// one index decided.
fn decided_twice(scenario: &Scenario) -> (usize, usize) {
    let cache = tempfile::tempdir().unwrap();
    let first = query_as(scenario, cache.path(), "test").decided;
    let second = query_as(scenario, cache.path(), "test").decided;
    (first, second)
}

#[test]
fn a_query_after_one_that_could_not_read_a_records_schema_decides_again() {
    let scenario = board();
    scenario.write("n.json", Item::File(NOTE));
    if !unreadable(&scenario, NOTE_SCHEMA_PATH, PROJECT_SCHEMA) {
        return;
    }
    let (first, second) = decided_twice(&scenario);
    assert!(first > 0);
    assert_eq!(second, first);
}

#[test]
fn a_query_after_one_that_could_not_list_a_directory_a_link_leads_into_decides_again() {
    let scenario = board();
    scenario.write("notes/a.md", Item::File("[b](/locked/b.md)\n"));
    if !locked(&scenario, "locked", Item::Locked) {
        return;
    }
    let (first, second) = decided_twice(&scenario);
    assert!(first > 0);
    assert_eq!(second, first);
}
