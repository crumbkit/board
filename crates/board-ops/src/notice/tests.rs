//! The gate on the note that a run builds the index from nothing.

use super::building;

#[test]
fn an_empty_index_over_6_999_tracked_files_gives_no_note() {
    assert_eq!(building(true, || 6_999), None);
}

#[test]
fn an_empty_index_over_7_000_tracked_files_gives_the_note_with_that_count() {
    assert_eq!(building(true, || 7_000), Some(7_000));
    assert_eq!(building(true, || 55_194), Some(55_194));
}

#[test]
fn an_index_that_holds_facts_gives_no_note_and_does_not_read_the_count() {
    assert_eq!(
        building(false, || panic!(
            "the count was read for an index that holds facts"
        )),
        None
    );
}
