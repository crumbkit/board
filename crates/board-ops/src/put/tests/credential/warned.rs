//! A warning shows each span gitleaks finds a credential in as `*`, as a
//! refusal of the same write does: the warning of a put and of a batch
//! line, and an unused `--var` name. Each row of the shared table of
//! credential shapes is a value HEAD already holds in a field its schema
//! says is an integer, so the scan lets the write through and only the
//! warning could show it.

use board_model::{Refusal, canonical_json, parse_json};
use board_scenario::credentials::shapes;
use board_scenario::{Item, Scenario};
use board_tree::LOCK_WAIT;
use serde_json::{Value, json};

use super::{CONFIG, board, path, scanned};
use crate::put::{Expect, Warning};

mod each_shape;

/// A type whose `n` is an integer, filed under `/notes/`.
const COUNTED: &str =
    r#"{"type": "object", "properties": {"n": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

/// A board whose HEAD holds `/notes/a` with `value` in its integer field,
/// and that record's bytes.
fn holding(value: &str) -> (Scenario, String) {
    let scenario = board();
    let record = json!({"$type": "lr/count/v1", "n": value}).to_string();
    let held =
        String::from_utf8(canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes())
            .unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", COUNTED),
        ("notes/a.json", &held),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    (scenario, held)
}

/// Every text a warning shows: its message and each string in its fields.
fn texts(warning: &Warning) -> Vec<String> {
    let fields = Refusal::new(warning.code, "", &warning.fields).fields;
    let mut texts = vec![warning.message.clone()];
    strings(&Value::Object(fields), &mut texts);
    texts
}

fn strings(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::String(text) => into.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| strings(item, into)),
        Value::Object(map) => map.values().for_each(|item| strings(item, into)),
        _ => {}
    }
}

/// Whether `warning` shows `value` only as `*`.
fn masked(value: &str, warning: &Warning) -> bool {
    let texts = texts(warning);
    texts.iter().all(|text| !text.contains(value)) && texts[0].contains('*')
}

/// A type whose every field is an integer.
const INTEGERS: &str = r#"{"type": "object", "properties": {"$type": {"type": "string"}}, "additionalProperties": {"type": "integer"}}"#;

#[test]
fn a_key_a_json_pointer_escapes_is_shown_as_a_star_in_a_warning_and_a_strict_refusal() {
    let (_, webhook) = (shapes().into_iter())
        .find(|(shape, _)| *shape == "a Slack incoming webhook")
        .unwrap();
    let tail = webhook.rsplit('/').next().unwrap().to_owned();
    let scenario = board();
    let mut record = serde_json::Map::new();
    record.insert("$type".to_owned(), json!("lr/count/v1"));
    record.insert(webhook.clone(), json!("x"));
    let held = String::from_utf8(canonical_json(&Value::Object(record)).into_bytes()).unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", INTEGERS),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let mut strict = scanned(&scenario);
    strict.put_strictly();
    let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
    // The faults a strict refusal lists repeat the caller's own input, which
    // the command line's scan of a failed run's output reads.
    let fields = board_model::Fields {
        faults: Vec::new(),
        ..refused.fields()
    };
    let shown = format!("{refused} {fields:?}");
    assert!(!shown.contains(&tail), "{shown}");
    let report = (scanned(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap();
    let warning = &report.writes[0].warnings[0];
    for text in texts(warning) {
        assert!(!text.contains(&tail), "{text}");
    }
}

/// A type whose `see` is a reference.
const SEEING: &str =
    r#"{"type": "object", "properties": {"see": {"type": "string", "format": "board-ref"}}}"#;

#[test]
fn a_degraded_write_and_a_softly_named_removal_show_a_credential_head_holds_as_a_star() {
    let token = super::secret();
    let scenario = board();
    let note = format!("notes/{token}.md");
    let held = json!({"$type": "lr/see/v1", "see": format!("/gone/{token}")});
    let held = String::from_utf8(canonical_json(&held).into_bytes()).unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/see/v1.schema.json", SEEING),
        ("notes/a.json", held.as_str()),
        ("notes/b.json", r#"{"$type":"lr/see/v1"}"#),
        (note.as_str(), "See [b](/notes/b)."),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let board = scanned(&scenario);
    // A record whose reference HEAD already holds, and which leads nowhere.
    let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap();
    let (_, detail) = report.writes[0].degraded.clone().unwrap();
    let shown = format!("{detail:?}");
    assert!(!shown.contains(&token) && shown.contains('*'), "{shown}");
    // A file HEAD holds at a path that holds the token links to the record
    // removed.
    let removing = crate::put::Removing::File(Expect::Any);
    let referrers = crate::put::Referrers::Check(None);
    let report = (board.remove_waiting(
        &path("/notes/b"),
        removing,
        crate::put::Unmatched::Refuse,
        referrers,
        None,
        LOCK_WAIT,
    ))
    .unwrap();
    let shown = format!("{:?}", report.referenced_softly);
    assert!(!shown.contains(&token) && shown.contains('*'), "{shown}");
}

#[test]
fn a_key_right_after_an_escaped_control_character_shows_as_a_star_in_each_warning_and_strict_refusal()
 {
    for escape in ["\n", "\t", "\r", "\u{c}", "\u{8}", "\u{1}", "\n\t"] {
        let key = board_scenario::credentials::aws();
        let value = format!("x{escape}{key}");
        let (scenario, held) = holding(&value);
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let fields = board_model::Fields {
            faults: Vec::new(),
            ..refused.fields()
        };
        let shown = format!("{refused} {fields:?}");
        assert!(
            !shown.contains(&key) && shown.contains('*'),
            "{escape:?}: {shown}"
        );
        let board = scanned(&scenario);
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{escape:?}: {error}"));
        assert!(
            masked(&key, &report.writes[0].warnings[0]),
            "{escape:?}: {report:?}"
        );
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{escape:?}: {error}"));
        assert!(
            masked(&key, &report.writes[0].warnings[0]),
            "{escape:?}: {report:?}"
        );
    }
}

/// A type whose `a` has a description holding one double quote, then an
/// integer `b`, filed under `/notes/`.
const QUOTED: &str = r#"{"type": "object", "properties": {"a": {"type": "integer", "description": "a 12\" pipe"}, "b": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

#[test]
fn a_key_after_a_description_with_one_quote_is_withheld_from_the_strict_refusal_and_the_warning() {
    let key = board_scenario::credentials::aws();
    let scenario = board();
    let record = json!({"$type": "lr/count/v1", "a": "s", "b": format!("x\n{key}")}).to_string();
    let held =
        String::from_utf8(canonical_json(&parse_json(record.as_bytes()).unwrap()).into_bytes())
            .unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", QUOTED),
        ("notes/a.json", held.as_str()),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    let mut strict = scanned(&scenario);
    strict.put_strictly();
    let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
    let fields = board_model::Fields {
        faults: Vec::new(),
        ..refused.fields()
    };
    let shown = format!("{refused} {fields:?}");
    assert!(shown.contains(crate::gitleaks::WITHHELD), "{shown}");
    assert!(!shown.contains(&key), "{shown}");
    let report = (scanned(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap();
    let warning = &report.writes[0].warnings[0];
    assert!(!warning.refusal.contains(&key), "{}", warning.refusal);
    for text in texts(warning) {
        assert!(!text.contains(&key), "{text}");
    }
}

/// A type whose integers `a` and `b` are each described with an inch mark,
/// then an integer `n`, filed under `/notes/`.
const INCHES: &str = r#"{"type": "object", "properties": {"a": {"type": "integer", "description": "size as 12\""}, "b": {"type": "integer", "description": "size as 12\""}, "n": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

#[test]
fn a_key_after_values_and_descriptions_with_inch_marks_shows_in_no_strict_refusal_or_warning() {
    for inches in [&["a"][..], &["a", "b"][..]] {
        let key = board_scenario::credentials::aws();
        let mut record = json!({"$type": "lr/count/v1", "n": format!("x\n{key}")});
        for field in inches {
            record[*field] = json!("12\" screen");
        }
        let held = String::from_utf8(canonical_json(&record).into_bytes()).unwrap();
        let scenario = board();
        let files = [
            (".board/board.json", CONFIG),
            (".board/types/lr/count/v1.schema.json", INCHES),
            ("notes/a.json", held.as_str()),
        ];
        for (at, text) in files {
            scenario.write(at, Item::File(text));
        }
        scenario.commit(&files);
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let fields = board_model::Fields {
            faults: Vec::new(),
            ..refused.fields()
        };
        let shown = format!("{refused} {fields:?}");
        assert!(!shown.contains(&key), "{inches:?}: {shown}");
        let board = scanned(&scenario);
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{inches:?}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert!(
            !warning.refusal.contains(&key),
            "{inches:?}: {}",
            warning.refusal
        );
        for text in texts(warning) {
            assert!(!text.contains(&key), "{inches:?}: {text}");
        }
        let line = json!({"path": "/notes/a", "record": record}).to_string() + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{inches:?}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert!(
            !warning.refusal.contains(&key),
            "{inches:?}: {}",
            warning.refusal
        );
        for text in texts(warning) {
            assert!(!text.contains(&key), "{inches:?}: {text}");
        }
    }
}
