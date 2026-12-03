//! A record under `bypasses/` is written once: a put that overwrites one
//! and a removal of one are refused as `board::put::written_once`, and a
//! put of a new one, or of a record elsewhere, is written.

use board_model::Code;

use super::{board, file, put};
use crate::put::{Expect, Referrers, Removing, Unmatched};
use crate::tests::{open, task};

#[test]
fn a_put_that_overwrites_a_record_under_bypasses_is_refused_and_a_put_of_a_new_one_is_written() {
    let scenario = board();
    put(&scenario, "/bypasses/a", Expect::Absent, &task("")).unwrap();
    let before = file(&scenario, "bypasses/a.json");
    let edited = put(
        &scenario,
        "/bypasses/a",
        Expect::Any,
        &task(r#", "see": "/x""#),
    );
    assert_eq!(edited.unwrap_err(), Code::PutWrittenOnce);
    assert_eq!(
        file(&scenario, "bypasses/a.json"),
        before,
        "nothing is written"
    );
    put(&scenario, "/bypasses/b", Expect::Absent, &task("")).unwrap();
    assert!(file(&scenario, "bypasses/b.json").is_some());
}

#[test]
fn an_overwrite_outside_bypasses_is_written() {
    let scenario = board();
    put(&scenario, "/notes/a", Expect::Absent, &task("")).unwrap();
    put(
        &scenario,
        "/notes/a",
        Expect::Any,
        &task(r#", "see": "/x""#),
    )
    .unwrap();
}

#[test]
fn a_removal_of_a_record_under_bypasses_is_refused_and_a_removal_elsewhere_is_made() {
    let scenario = board();
    put(&scenario, "/bypasses/a", Expect::Absent, &task("")).unwrap();
    put(&scenario, "/notes/a", Expect::Absent, &task("")).unwrap();
    let remove = |at: &str| {
        open(&scenario).remove_waiting(
            &at.parse().unwrap(),
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::Check(None),
            None,
            board_tree::LOCK_WAIT,
        )
    };
    let refused = remove("/bypasses/a").unwrap_err();
    assert_eq!(refused.code(), Code::PutWrittenOnce, "{refused}");
    assert!(file(&scenario, "bypasses/a.json").is_some());
    remove("/notes/a").unwrap();
    assert_eq!(file(&scenario, "notes/a.json"), None);
}
