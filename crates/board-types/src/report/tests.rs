//! A report and a failure read as Board prints them, and a printed
//! document is told apart by its schema.

use serde_json::{Value, json};

use super::*;
use crate::{File, PutReport, Recovery};

/// The failure `board get /zz --json` prints in a get report's `failures`.
fn not_found() -> Value {
    json!({
        "key": "/zz",
        "index": 4,
        "code": "board::path::not_found",
        "message": "nothing is at /zz",
        "fields": {"ancestor": "/", "path": "/zz"},
        "recovery": {"kind": "hint", "text": "run `board ls /` to see what is there; paths leave out `.json`"}
    })
}

/// A put report with no write, as `board put --batch` prints for empty input.
fn empty_put() -> Value {
    json!({"schema": "board/put-report/v2", "data": {"commit": null, "writes": []}})
}

#[test]
fn a_report_with_a_field_this_crate_does_not_know_reads() {
    let mut report = empty_put();
    report["data"]["later"] = json!(1);
    report["total"] = json!(0);
    let read: Report<PutReport> = serde_json::from_value(report).unwrap();
    let known: Report<PutReport> = serde_json::from_value(empty_put()).unwrap();
    assert_eq!(read, known);
}

#[test]
fn printed_reads_the_report_of_its_own_schema_and_the_failure_document() {
    let printed: Printed<PutReport> = serde_json::from_value(empty_put()).unwrap();
    let Printed::Report(report) = &printed else {
        panic!("a put report is a report: {printed:?}")
    };
    assert_eq!(
        (report.schema.as_str(), report.dry_run),
        (PutReport::SCHEMA, false)
    );
    assert_eq!(serde_json::to_value(&printed).unwrap(), empty_put());
    let mut document = json!({"schema": "board/failure/v1"});
    document
        .as_object_mut()
        .unwrap()
        .extend(not_found().as_object().unwrap().clone());
    let printed: Printed<PutReport> = serde_json::from_value(document.clone()).unwrap();
    let Printed::Failure(failure) = &printed else {
        panic!("a failure document is a failure: {printed:?}")
    };
    assert_eq!(failure.code, "board::path::not_found");
    assert_eq!(serde_json::to_value(&printed).unwrap(), document);
}

#[test]
fn printed_refuses_another_schema_naming_it_and_admits_its_own() {
    let mut other = empty_put();
    other["schema"] = json!("board/check-report/v2");
    let refused = serde_json::from_value::<Printed<PutReport>>(other).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the document's schema is board/check-report/v2, not board/put-report/v2 or board/failure/v1"
    );
    assert!(serde_json::from_value::<Printed<PutReport>>(empty_put()).is_ok());
}

#[test]
fn printed_reads_schema_after_the_data_as_crumbkits_order_puts_it_first() {
    let late = r#"{"data": {"commit": null, "writes": []}, "schema": "board/put-report/v2"}"#;
    let early = r#"{"schema": "board/put-report/v2", "data": {"commit": null, "writes": []}}"#;
    let read = |text| serde_json::from_str::<Printed<PutReport>>(text).unwrap();
    assert_eq!(read(late), read(early));
}

#[test]
fn printed_refuses_a_failure_document_without_recovery_and_admits_its_twin() {
    let mut document = not_found();
    document["schema"] = json!("board/failure/v1");
    assert!(serde_json::from_value::<Printed<PutReport>>(document.clone()).is_ok());
    document.as_object_mut().unwrap().remove("recovery");
    let refused = serde_json::from_value::<Printed<PutReport>>(document).unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the failure document lacks code, message or recovery"
    );
}

#[test]
fn a_get_report_reads_its_failures_and_skips_each_record_unread() {
    let report = json!({
        "schema": "board/get-report/v2",
        "data": [{
            "location": {"display": "/p", "path": "p.json", "pointers": [], "repository": "/r", "source": "worktree"},
            "blob": "350ab0b8b289baeaf217fc2914e660f59ee25faf",
            "text": "{}",
            "record": {"$type": "lr/project/v1", "deep": [[[]]]}
        }],
        "failures": [not_found()],
        "dry_run": true
    });
    let Printed::Report(read) = serde_json::from_value::<Printed<Vec<File>>>(report).unwrap()
    else {
        panic!("a get report is a report")
    };
    assert!(read.dry_run);
    assert_eq!(read.failures.unwrap()[0].index, Some(4));
    assert!(read.data[0].record.is_some());
}

#[test]
fn an_empty_failures_list_writes_back_as_printed_and_an_absent_one_stays_absent() {
    let mut listed = empty_put();
    listed["failures"] = json!([]);
    for printed in [listed, empty_put()] {
        let read: Report<PutReport> = serde_json::from_value(printed.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), printed);
    }
}

/// `not_found` as a failure document, with a label, an `after` recovery and
/// an alternative of a kind this crate does not know that holds a decimal.
fn labelled_failure() -> Value {
    let mut document = not_found();
    document["schema"] = json!("board/failure/v1");
    document["labels"] = json!([{"offset": 3, "length": 2, "line": 1, "column": 4, "excerpt": {"line": 1, "text": "{\"a\"}"}}]);
    document["recovery"] =
        json!({"kind": "after", "repair": "r", "then": {"kind": "run", "call": "board ls"}});
    document["alternatives"] = json!([{"kind": "wait", "seconds": 1.5}]);
    document
}

#[test]
fn printed_reads_labels_and_recoveries_through_its_flattened_failure_and_writes_back() {
    let document = labelled_failure();
    let printed: Printed<PutReport> = serde_json::from_value(document.clone()).unwrap();
    let Printed::Failure(failure) = &printed else {
        panic!("a failure document is a failure: {printed:?}")
    };
    assert_eq!(failure.labels[0].line, Some(1));
    assert_eq!(
        failure.recovery,
        Recovery::After {
            repair: "r".to_owned(),
            then: Box::new(Recovery::Run {
                call: "board ls".to_owned(),
                all: None
            }),
        }
    );
    assert_eq!(serde_json::to_value(&printed).unwrap(), document);
}

#[test]
fn printed_refuses_a_failure_document_the_failure_schema_forbids_and_admits_its_twin() {
    let refused = |document: Value| {
        serde_json::from_value::<Printed<PutReport>>(document)
            .unwrap_err()
            .to_string()
    };
    let mut line_0 = labelled_failure();
    line_0["labels"][0]["line"] = json!(0);
    let mut then_hint = labelled_failure();
    then_hint["recovery"]["then"] = json!({"kind": "hint", "text": "t"});
    let mut null_cause = labelled_failure();
    null_cause["cause"] = Value::Null;
    for document in [line_0, then_hint, null_cause] {
        assert_eq!(
            refused(document),
            "the failure document lacks code, message or recovery"
        );
    }
    assert!(serde_json::from_value::<Printed<PutReport>>(labelled_failure()).is_ok());
}

#[test]
fn a_report_refuses_a_failure_whose_known_recovery_lacks_a_field_and_admits_its_twin() {
    let mut report = empty_put();
    report["failures"] = json!([not_found()]);
    assert!(serde_json::from_value::<Printed<PutReport>>(report.clone()).is_ok());
    report["failures"][0]["recovery"] = json!({"kind": "hint"});
    let refused = serde_json::from_value::<Printed<PutReport>>(report).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("a `hint` recovery has no `text`"),
        "{refused}"
    );
}

#[test]
fn the_failure_document_id_is_board_failure_v1() {
    assert_eq!(<Failure as FailureSchema>::SCHEMA, "board/failure/v1");
}
