//! A failure reads as crumbkit prints it, writes back the same JSON, and
//! refuses what the failure schema forbids. The round-trip tests moved here
//! from Board's board-types with the types.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Decimal, Excerpt, Failure, FieldValue, Label, Recovery, Severity};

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

fn failure_with(key: &str, value: Value) -> Result<Failure, String> {
    let mut failure = not_found();
    failure[key] = value;
    serde_json::from_value(failure).map_err(|error| error.to_string())
}

fn recovery(value: Value) -> Result<Recovery, String> {
    serde_json::from_value(value).map_err(|error| error.to_string())
}

#[test]
fn a_failure_reads_every_field_and_writes_back_the_same_json() {
    let mut every = not_found();
    every["cause"] = json!("a: b");
    every["causes"] = json!(["a", "b"]);
    every["sentence"] = json!("Nothing is there.");
    every["fields"]["nested"] = json!({"list": [1, -2, true, null, "x"], "big": u64::MAX});
    every["labels"] = json!([{"offset": 3, "length": 2, "line": 1, "column": 4, "name": "a.json", "text": "here", "excerpt": {"line": 1, "text": "{\"a\"}"}}]);
    every["related"] = json!([{"message": "m", "severity": "warning", "code": "c", "related": [{"message": "n", "severity": "advice"}]}]);
    every["alternatives"] = json!([
        {"kind": "run", "call": "board ls <ID>...", "all": "path"},
        {"kind": "terminal", "call": "board login"},
        {"kind": "program", "program": "git", "args": ["pull"], "run": "git pull"},
        {"kind": "retry"},
        {"kind": "after", "repair": "log in", "then": {"kind": "retry"}},
        {"kind": "none", "reason": "r"}
    ]);
    every["url"] = json!("https://example.com/");
    for value in [not_found(), every] {
        let failure: Failure = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&failure).unwrap(), value);
    }
}

#[test]
fn a_terminal_recovery_reads_as_terminal_and_writes_back_the_same_json() {
    let value = json!({"kind": "terminal", "call": "board login"});
    let read = recovery(value.clone()).unwrap();
    assert_eq!(
        read,
        Recovery::Terminal {
            call: "board login".to_owned()
        }
    );
    assert_eq!(serde_json::to_value(&read).unwrap(), value);
}

#[test]
fn a_recovery_kind_or_severity_this_crate_does_not_know_reads_as_other_and_writes_back() {
    let value = json!({"kind": "wait", "seconds": 5, "until": "ready"});
    let read = recovery(value.clone()).unwrap();
    assert_eq!(
        read,
        Recovery::Other {
            kind: "wait".to_owned(),
            fields: BTreeMap::from([
                ("seconds".to_owned(), FieldValue::Integer(5)),
                ("until".to_owned(), FieldValue::Text("ready".to_owned())),
            ]),
        }
    );
    assert_eq!(serde_json::to_value(&read).unwrap(), value);
    let severity: Severity = serde_json::from_value(json!("note")).unwrap();
    assert_eq!(severity, Severity::Other("note".to_owned()));
    assert_eq!(serde_json::to_value(&severity).unwrap(), json!("note"));
}

#[test]
fn an_unknown_recovery_that_holds_a_decimal_still_reads_and_writes_back() {
    // A17: a float in a recovery of a new kind made the whole failure
    // unreadable while `FieldValue` had no decimal variant.
    let value = json!({"kind": "wait", "seconds": 1.5, "nested": {"ratio": [0.25]}});
    let read = recovery(value.clone()).unwrap();
    let Recovery::Other { fields, .. } = &read else {
        panic!("an unknown kind is Other: {read:?}")
    };
    assert_eq!(fields["seconds"], FieldValue::Decimal(Decimal::new(1.5)));
    assert_eq!(serde_json::to_value(&read).unwrap(), value);
    assert!(failure_with("recovery", value).is_ok());
}

#[test]
fn an_unknown_recovery_with_absent_or_null_fields_keeps_them_as_written() {
    // A16.
    for value in [
        json!({"kind": "wait"}),
        json!({"kind": "wait", "until": null}),
    ] {
        let read = recovery(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), value);
    }
}

#[test]
fn a_known_recovery_kind_with_a_missing_or_wrong_field_is_refused() {
    // A18: the derive used to read these as `Other { kind: "run" }`.
    for value in [
        json!({"kind": "run"}),
        json!({"kind": "run", "call": 5}),
        json!({"kind": "run", "call": "x", "all": null}),
        json!({"kind": "run", "call": "x", "all": 3}),
        json!({"kind": "terminal"}),
        json!({"kind": "program", "program": "git", "run": "git"}),
        json!({"kind": "program", "program": "git", "args": [1], "run": "git"}),
        json!({"kind": "hint"}),
        json!({"kind": "none", "reason": null}),
        json!({"call": "x"}),
        json!({"kind": 1}),
    ] {
        assert!(recovery(value.clone()).is_err(), "{value}");
    }
    assert!(recovery(json!({"kind": "run", "call": "x", "all": "path"})).is_ok());
}

#[test]
fn an_after_recovery_refuses_a_missing_null_or_disallowed_then() {
    // A20.
    for then in [
        None,
        Some(json!(null)),
        Some(json!({"call": "x"})),
        Some(json!("retry")),
        Some(json!({"kind": "hint", "text": "t"})),
        Some(json!({"kind": "none", "reason": "r"})),
        Some(json!({"kind": "program", "program": "p", "args": [], "run": "p"})),
        Some(json!({"kind": "after", "repair": "r", "then": {"kind": "retry"}})),
    ] {
        let mut value = json!({"kind": "after", "repair": "fix it"});
        if let Some(then) = then.clone() {
            value["then"] = then;
        }
        assert!(recovery(value).is_err(), "{then:?}");
    }
    for then in [
        json!({"kind": "retry"}),
        json!({"kind": "run", "call": "x"}),
        json!({"kind": "terminal", "call": "x"}),
        json!({"kind": "wait", "seconds": 2}),
    ] {
        let value = json!({"kind": "after", "repair": "fix it", "then": then});
        let read = recovery(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), value);
    }
}

#[test]
fn a_key_added_to_a_known_recovery_kind_is_dropped_on_read() {
    // A19: only `Other` writes back every key it read.
    let read = recovery(json!({"kind": "retry", "after_seconds": 5})).unwrap();
    assert_eq!(read, Recovery::Retry);
    assert_eq!(
        serde_json::to_value(&read).unwrap(),
        json!({"kind": "retry"})
    );
}

#[test]
fn a_null_in_an_optional_failure_field_is_refused() {
    // A29: the schema gives none of these a null type.
    for key in ["key", "index", "cause", "sentence", "url"] {
        assert!(failure_with(key, json!(null)).is_err(), "{key}");
    }
    let mut related = not_found();
    related["related"] = json!([{"message": "m", "severity": "error", "help": null}]);
    assert!(serde_json::from_value::<Failure>(related).is_err());
}

#[test]
fn a_failure_without_code_message_or_recovery_is_refused() {
    // A15 and A22 for the Rust reader.
    for key in ["code", "message", "recovery"] {
        let mut failure = not_found();
        failure.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Failure>(failure).is_err(), "{key}");
    }
    assert!(serde_json::from_value::<Failure>(not_found()).is_ok());
}

#[test]
fn a_label_line_or_column_of_0_or_null_is_refused() {
    // A21.
    let label = |extra: Value| {
        let mut label = json!({"offset": 0, "length": 1});
        label
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value::<Label>(label).map_err(|error| error.to_string())
    };
    for extra in [
        json!({"line": 0}),
        json!({"line": null}),
        json!({"column": 0}),
        json!({"column": null}),
        json!({"name": null}),
        json!({"excerpt": {"line": 0, "text": "x"}}),
        json!({"excerpt": null}),
    ] {
        assert!(label(extra.clone()).is_err(), "{extra}");
    }
    assert_eq!(
        label(json!({"line": 1, "column": 1, "excerpt": {"line": 1, "text": "x"}})).unwrap(),
        Label {
            offset: 0,
            length: 1,
            line: Some(1),
            column: Some(1),
            name: None,
            text: None,
            excerpt: Some(Excerpt {
                line: 1,
                text: "x".to_owned()
            }),
        }
    );
    assert!(failure_with("labels", json!([{"offset": 0, "length": 1, "line": 0}])).is_err());
}

#[test]
fn a_failure_reads_through_a_flattened_option_as_board_types_printed_does() {
    // R4: board-types' `Printed` reads the failure through
    // `#[serde(flatten)] Option<Failure>`, which turns an inner error into
    // `None`. The hand-written readers must work through serde's buffer.
    #[derive(Deserialize)]
    struct Either {
        #[expect(
            dead_code,
            reason = "the field only takes the schema key out of the buffer"
        )]
        schema: String,
        #[serde(flatten)]
        failure: Option<Failure>,
    }
    let mut document = not_found();
    document["schema"] = json!("board/failure/v1");
    document["labels"] = json!([{"offset": 0, "length": 1, "line": 2}]);
    document["alternatives"] = json!([{"kind": "after", "repair": "r", "then": {"kind": "retry"}}]);
    let read: Either = serde_json::from_value(document.clone()).unwrap();
    assert_eq!(read.failure.unwrap().labels[0].line, Some(2));
    document["recovery"] = json!({"kind": "run"});
    let read: Either = serde_json::from_value(document).unwrap();
    assert!(read.failure.is_none());
}
