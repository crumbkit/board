//! What a labelled answer or decision binds is read from its typed fields,
//! and a plan revision's `.md` text binds the revision record beside it.
//! Each refusal has an admitted twin.

use serde_json::{Value, json};

use super::labelled;
use crate::change::Referenced;

/// The records `records` as the change references them.
fn referenced(records: &[(&str, &str, Value)]) -> Referenced {
    Referenced {
        records: (records.iter())
            .map(|(path, kind, body)| {
                let body = body.as_object().unwrap().clone();
                ((*path).to_owned(), ((*kind).to_owned(), body))
            })
            .collect(),
        ..Referenced::default()
    }
}

/// What the owner's decision at /d/1 deciding `decides` binds, as owner
/// checks read it.
fn decision_binds(decides: &str) -> Vec<String> {
    let body = json!({"decides": decides, "refs": ["/changes/t"], "by": {"person": "pat"}});
    let records = referenced(&[("/d/1", "plans/decision/v1", body)]);
    let found = labelled(&records, &Referenced::default());
    let (path, named) = found.into_iter().next().unwrap();
    assert_eq!(path, "/d/1");
    named
}

#[test]
fn a_decision_deciding_a_revision_s_text_binds_that_revision_record() {
    let named = decision_binds("/changes/t/plans/1.md");
    assert!(
        named.iter().any(|each| each == "/changes/t/plans/1"),
        "{named:?}"
    );
}

#[test]
fn a_decision_deciding_another_revision_s_text_does_not_bind_this_revision() {
    let named = decision_binds("/changes/t/plans/2.md");
    assert!(
        named.iter().any(|each| each == "/changes/t/plans/2"),
        "{named:?}"
    );
    assert!(
        !named.iter().any(|each| each == "/changes/t/plans/1"),
        "{named:?}"
    );
}

#[test]
fn a_decision_deciding_a_markdown_file_outside_a_plan_binds_no_record_beside_it() {
    let named = decision_binds("/projects/board/notes.md");
    assert_eq!(named, vec!["/projects/board/notes.md", "/changes/t"]);
}

#[test]
fn an_answer_binds_what_its_chosen_option_names_when_the_question_body_has_no_type() {
    let options = json!([
        {"id": "approve", "text": "Approve.", "approves": "/changes/t/plans/1"},
        {"id": "revise", "text": "Revise."},
    ]);
    let question = json!({"question": "Approve?", "options": options, "blocks": "/changes/t"});
    let answer = json!({"question": "/q/1", "choice": "approve", "by": {"person": "pat"}});
    let records = referenced(&[
        ("/q/1", "plans/question/v2", question),
        ("/a/1", "plans/answer/v2", answer),
    ]);
    let found = labelled(&records, &Referenced::default());
    let expected = vec![("/a/1".to_owned(), vec!["/changes/t/plans/1".to_owned()])];
    assert_eq!(found, expected);
}
