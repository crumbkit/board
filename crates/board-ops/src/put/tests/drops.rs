//! A command-line put drops the fields its schema does not name, before
//! the check.

use std::time::Duration;

use board_model::{Code, Lined};
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::{board, file, path};
use crate::Board;
use crate::put::refused::stated;
use crate::put::{Expect, PutError, PutReport, Refused};
use crate::verdict::Fault;

/// A question with its options, each closed.
const QUESTION_SCHEMA: &str = r#"{
    "type": "object",
    "x-board-folder": "/q/{project}",
    "additionalProperties": false,
    "required": ["$type", "question"],
    "properties": {
        "$type": {"const": "lr/question/v1"},
        "question": {"type": "string"},
        "options": {
            "type": "array",
            "items": {"type": "object", "additionalProperties": false, "properties": {"id": {"type": "string"}}}
        }
    }
}"#;

/// A decision with its alternatives, closed, and a `why` that must be text.
const DECISION_SCHEMA: &str = r#"{
    "type": "object",
    "additionalProperties": false,
    "required": ["$type", "decision"],
    "properties": {
        "$type": {"const": "lr/decision/v1"},
        "decision": {"type": "string"},
        "why": {"type": "string"},
        "alternatives": {"type": "array", "items": {"type": "string"}}
    }
}"#;

/// The test board, with the question and decision types.
fn questions() -> Scenario {
    let scenario = board();
    scenario
        .write(
            ".board/types/lr/question/v1.schema.json",
            Item::File(QUESTION_SCHEMA),
        )
        .write(
            ".board/types/lr/decision/v1.schema.json",
            Item::File(DECISION_SCHEMA),
        );
    scenario
}

/// The board in `scenario`, dropping the fields a schema does not name.
/// Its puts are strict, so a record still invalid after its drops is
/// refused, as these tests expect; put/tests/warn.rs tests the warnings.
fn dropping(scenario: &Scenario) -> Board {
    let mut board = refusing(scenario);
    board.drop_unnamed_fields();
    board
}

/// The board in `scenario`, dropping nothing, whose puts are strict.
fn refusing(scenario: &Scenario) -> Board {
    let mut board = crate::tests::open(scenario);
    board.put_strictly();
    board
}

fn put(board: &Board, at: &str, record: &Value) -> Result<PutReport, PutError> {
    board.put(&path(at), Expect::Any, record.to_string().as_bytes())
}

/// The record written at `physical`.
fn written(scenario: &Scenario, physical: &str) -> Value {
    serde_json::from_slice(&file(scenario, physical).unwrap()).unwrap()
}

/// The pointer of each field `report` dropped, with the field near it.
fn dropped(report: &PutReport) -> Vec<(&str, Option<&str>)> {
    (report.dropped.iter())
        .map(|dropped| (dropped.pointer.as_str(), dropped.near.as_deref()))
        .collect()
}

#[test]
fn a_decision_with_an_extra_summary_is_written_without_it() {
    let scenario = questions();
    let decision = json!({"$type": "lr/decision/v1", "decision": "d", "why": "w", "summary": "s"});
    let report = put(&dropping(&scenario), "/d/a", &decision).unwrap();
    assert_eq!(
        written(&scenario, "d/a.json"),
        json!({"$type": "lr/decision/v1", "decision": "d", "why": "w"})
    );
    assert_eq!(dropped(&report), [("/summary", None)]);
    assert_eq!(report.dropped[0].path.to_string(), "/d/a");
}

#[test]
fn without_drops_a_decision_with_an_extra_summary_is_refused_at_its_root() {
    let scenario = questions();
    let decision = json!({"$type": "lr/decision/v1", "decision": "d", "why": "w", "summary": "s"});
    let error = put(&refusing(&scenario), "/d/a", &decision).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    assert_eq!(error.fields().pointer.as_deref(), Some(""));
    assert_eq!(file(&scenario, "d/a.json"), None);
}

#[test]
fn a_misspelled_field_of_a_field_the_record_lacks_is_kept_and_refused_naming_that_field() {
    let scenario = questions();
    let decision =
        json!({"$type": "lr/decision/v1", "decision": "d", "why": "w", "alternative": ["x"]});
    let error = put(&dropping(&scenario), "/d/a", &decision).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    let message = error.to_string();
    assert!(
        message.contains(
            "board put kept /alternative, which its type does not name, since it is one edit from /alternatives, which the record lacks; rename it"
        ),
        "{message}"
    );
    assert_eq!(file(&scenario, "d/a.json"), None);
}

#[test]
fn a_misspelled_field_of_a_field_the_record_holds_is_dropped_naming_that_field() {
    let scenario = questions();
    let decision = json!({
        "$type": "lr/decision/v1",
        "decision": "d",
        "why": "w",
        "alternatives": ["y"],
        "alternative": ["x"],
    });
    let report = put(&dropping(&scenario), "/d/a", &decision).unwrap();
    assert_eq!(dropped(&report), [("/alternative", Some("/alternatives"))]);
    assert_eq!(written(&scenario, "d/a.json")["alternatives"], json!(["y"]));
}

#[test]
fn a_nested_unknown_field_is_dropped_by_its_pointer() {
    let scenario = questions();
    let question = json!({
        "$type": "lr/question/v1",
        "question": "Which?",
        "options": [{"id": "a", "label": "A"}],
    });
    let report = put(&dropping(&scenario), "/q/a", &question).unwrap();
    assert_eq!(
        written(&scenario, "q/a.json")["options"],
        json!([{"id": "a"}])
    );
    assert_eq!(dropped(&report), [("/options/0/label", None)]);
}

#[test]
fn a_record_still_refused_after_a_drop_names_the_fields_dropped() {
    let scenario = questions();
    let decision = json!({"$type": "lr/decision/v1", "decision": 5, "why": "w", "summary": "s"});
    let error = put(&dropping(&scenario), "/d/a", &decision).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    assert_eq!(error.fields().pointer.as_deref(), Some("/decision"));
    let message = error.to_string();
    assert!(
        message.contains("dropped /summary, which its type does not name"),
        "{message}"
    );
}

/// A board that is not strict writes a record still invalid after its
/// drops with a warning that states the fault after the record's path, as
/// a warning with no drops does, and then the fields dropped.
#[test]
fn a_warning_after_a_drop_states_the_fault_and_then_the_fields_dropped() {
    let scenario = questions();
    let mut board = crate::tests::open(&scenario);
    board.drop_unnamed_fields();
    let decision = json!({"$type": "lr/decision/v1", "decision": 5, "why": "w", "summary": "s"});
    let report = put(&board, "/d/a", &decision).unwrap();
    let message = &report.writes[0].warnings[0].message;
    assert!(message.starts_with("the record for /d/a "), "{message}");
    assert!(
        message.ends_with(
            "; before the check, board put dropped /summary, which its type does not name"
        ),
        "{message}"
    );
}

#[test]
fn a_new_put_in_its_types_folder_drops_as_a_put_at_a_path_does() {
    let scenario = questions();
    let question = json!({"$type": "lr/question/v1", "question": "Which?", "summary": "s"});
    let vars = [("project".to_owned(), "p".to_owned())]
        .into_iter()
        .collect();
    let report = dropping(&scenario)
        .put_declared_waiting(
            &vars,
            question.to_string().as_bytes(),
            Duration::from_secs(5),
        )
        .unwrap();
    let display = report.writes[0].display.to_string();
    assert!(display.starts_with("/q/p/"), "{display}");
    assert_eq!(dropped(&report), [("/summary", None)]);
    let error = refusing(&scenario)
        .put_declared_waiting(
            &vars,
            question.to_string().as_bytes(),
            Duration::from_secs(5),
        )
        .unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
}

#[test]
fn a_new_put_in_a_named_folder_drops_as_a_put_at_a_path_does() {
    let scenario = questions();
    let question = json!({"$type": "lr/question/v1", "question": "Which?", "summary": "s"});
    let report = dropping(&scenario)
        .put_new_waiting(
            &path("/q"),
            question.to_string().as_bytes(),
            Duration::from_secs(5),
        )
        .unwrap();
    assert_eq!(dropped(&report), [("/summary", None)]);
    let error = refusing(&scenario)
        .put_new_waiting(
            &path("/q"),
            question.to_string().as_bytes(),
            Duration::from_secs(5),
        )
        .unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
}

#[test]
fn a_batch_reports_each_drop_under_its_line() {
    let scenario = questions();
    let question = json!({"$type": "lr/question/v1", "question": "Which?", "summary": "s"});
    let decision = json!({"$type": "lr/decision/v1", "decision": "d", "why": "w", "notes": "n"});
    let input = [
        json!({"path": "/d/plain", "record": {"$type": "lr/decision/v1", "decision": "d", "why": "w"}}),
        json!({"path": "/q/a", "record": question}),
        json!({"new": "/d/", "record": decision}),
    ]
    .map(|line| line.to_string() + "\n")
    .concat();
    let report = dropping(&scenario)
        .put_batch(&mut input.as_bytes())
        .unwrap();
    let lines: Vec<_> = (report.dropped.iter())
        .map(|dropped| (dropped.line, dropped.pointer.as_str()))
        .collect();
    assert_eq!(lines, [(Some(2), "/summary"), (Some(3), "/notes")]);
    assert_eq!(report.dropped[1].path, report.writes[2].display);
}

#[test]
fn a_batch_with_a_line_still_refused_writes_nothing() {
    let scenario = questions();
    let input = [
        json!({"path": "/q/a", "record": {"$type": "lr/question/v1", "question": "Which?"}}),
        json!({"path": "/d/a", "record": {"$type": "lr/decision/v1", "decision": 5, "x": 1}}),
    ]
    .map(|line| line.to_string() + "\n")
    .concat();
    let error = dropping(&scenario)
        .put_batch(&mut input.as_bytes())
        .unwrap_err();
    let PutError::Batch { refusals, .. } = error else {
        panic!("not a batch refusal: {error}");
    };
    let refused: Vec<_> = (refusals.iter())
        .map(|Lined { line, code, .. }| (*line, *code))
        .collect();
    assert_eq!(refused, [(2, Code::RecordInvalid)]);
    assert!(
        refusals[0].message.contains("dropped /x"),
        "{}",
        refusals[0].message
    );
    assert_eq!(file(&scenario, "q/a.json"), None);
}

#[test]
fn a_put_whose_closed_schema_does_not_name_type_is_refused_and_never_written_without_it() {
    let scenario = board();
    scenario.write(
        ".board/types/lr/closed/v1.schema.json",
        Item::File(
            r#"{"type": "object", "additionalProperties": false, "properties": {"title": {"type": "string"}}}"#,
        ),
    );
    let mut warning = crate::tests::open(&scenario);
    warning.drop_unnamed_fields();
    let record = json!({"$type": "lr/closed/v1", "title": "a"});
    let error = put(&warning, "/notes/ok", &record).unwrap_err();
    assert_eq!(error.code(), Code::PutInvalid, "{error}");
    assert!(error.to_string().contains("it has no $type"), "{error}");
    assert_eq!(file(&scenario, "notes/ok.json"), None);
}

/// A warning for a record still refused after the put dropped fields
/// states the fault as it would without the drops, then what was dropped.
#[test]
fn a_warning_after_drops_states_the_fault_then_what_was_dropped() {
    let bad_type = || Box::new(Refused::Fault(Fault::Code(Code::RecordBadType)));
    let dropped = Refused::AfterDrops {
        refused: bad_type(),
        notes: vec!["dropped `/extra`".to_owned()],
    };
    assert_eq!(
        stated(&dropped, None),
        stated(&bad_type(), None) + "; dropped `/extra`"
    );
}
