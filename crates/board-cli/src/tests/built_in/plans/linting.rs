//! `plans.decisions-without-why`, a read-only lint for `lint.run`: it lists
//! each decision whose `why` is empty or only spaces, and leaves out one
//! that gives a reason. It proves the findings through the binary, and does
//! not prove `lint.run` calls it; `lint.run` calls any read-only capability.

use super::*;

/// A decision stub with `why`, as the runs mod writes one.
fn stub(why: &str) -> String {
    decision(&json!({"why": why, "written_by": "runs/pr-create"}))
}

#[test]
fn decisions_without_why_lists_an_empty_and_a_blank_why_and_not_a_filled_one() {
    let board = board();
    board
        .write("decisions/empty.json", &stub(""))
        .write("projects/a/decisions/blank.json", &stub(" \n\t"))
        .write("decisions/filled.json", &decision(&json!({})))
        .write("decisions/stub-filled.json", &stub("It is needed."));
    assert_eq!(
        board.call("plans.decisions-without-why", &[]),
        json!({"findings": [
            {"path": "/decisions/empty", "says": "the decision gives no reason in `why`"},
            {"path": "/projects/a/decisions/blank", "says": "the decision gives no reason in `why`"},
        ]})
    );
}

#[test]
fn decisions_without_why_finds_nothing_when_every_decision_gives_a_reason() {
    let board = board();
    board.write("decisions/filled.json", &decision(&json!({})));
    assert_eq!(
        board.call("plans.decisions-without-why", &[]),
        json!({"findings": []})
    );
}
