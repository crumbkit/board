//! A property name still escaped after four decodes: its refusal names
//! the path and line, shows the name as `*` in the pointer, and its hint,
//! for a single put and for a batch, says to reduce the escaping and
//! names no credential.

use board_model::{Code, canonical_json, parse_json};
use serde_json::json;

use super::super::{board, scanned};
use super::{deep, put};
use crate::gitleaks::WITHHELD;
use crate::put::PutError;
use crate::put::credential::line_pointers;

/// A note whose second property's name is still escaped after four
/// decodes; canonical JSON puts that name on line 3.
fn named() -> String {
    let mut record = serde_json::Map::new();
    record.insert("$type".to_owned(), json!("lr/note/v1"));
    record.insert(deep(" plain words"), json!("value"));
    serde_json::Value::Object(record).to_string()
}

#[test]
fn a_put_refused_for_a_property_name_still_escaped_names_its_path_line_and_a_starred_pointer() {
    let scenario = board();
    let board = scanned(&scenario);
    let error = put(&board, "/notes/a", &named()).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    let refusal = error.refusal();
    assert!(!refusal.message.contains(WITHHELD), "{}", refusal.message);
    assert!(refusal.message.contains("/notes/a"), "{}", refusal.message);
    assert!(refusal.message.contains("on line 3"), "{}", refusal.message);
    assert!(
        !refusal.message.contains("plain words"),
        "{}",
        refusal.message
    );
    assert_eq!(
        refusal
            .fields
            .get("pointer")
            .and_then(|pointer| pointer.as_str()),
        Some("/*")
    );
    let hint = refusal.hint.unwrap_or_default();
    assert!(
        hint.contains("escaping") && !hint.contains("credential"),
        "{hint}"
    );
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn a_batch_refused_only_for_a_property_name_still_escaped_gets_the_escaping_hint() {
    let scenario = board();
    let board = scanned(&scenario);
    let line = json!({"path": "/notes/a", "record": parse_json(named().as_bytes()).unwrap()})
        .to_string()
        + "\n";
    let error = (board.put_batch(&mut line.as_bytes())).unwrap_err();
    let PutError::Batch { refusals, .. } = &error else {
        panic!("{error:?}");
    };
    let hint = error.refusal().hint.unwrap_or_default();
    assert!(hint.contains("escaping"), "{hint}");
    assert!(!hint.contains("credential"), "{hint}");
    assert_eq!(refusals.len(), 1);
    let message = &refusals[0].message;
    assert!(
        message.contains("/notes/a") && message.contains("on line 3"),
        "{message}"
    );
    assert!(!message.contains("plain words"), "{message}");
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn each_line_of_canonical_json_maps_to_the_pointer_of_its_value() {
    let value = json!({"a": {"b": [1, {}], "c/d": "x"}, "e": [], "f~": null});
    let canonical = canonical_json(&value).into_bytes();
    let text = String::from_utf8(canonical).unwrap();
    let pointers = line_pointers(&value, &|_, _| false);
    assert_eq!(pointers.len(), text.lines().count(), "{text}");
    let at = |needle: &str| {
        let line = text.lines().position(|line| line.contains(needle)).unwrap();
        pointers[line].clone()
    };
    assert_eq!(at("\"x\""), "/a/c~1d");
    assert_eq!(at("1,"), "/a/b/0");
    assert_eq!(at("\"e\""), "/e");
    assert_eq!(at("null"), "/f~0");
}
