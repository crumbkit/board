//! A refusal raised before the credential scan, and a dropped field's
//! warning, never echo a value, a key or a path segment the prefilter
//! passes: each shows as `*`, while a plain value is still quoted.

use board_model::Code;
use board_scenario::Item;
use serde_json::json;

use super::{CONFIG, board, path, put, scanned, secret, shown};
use crate::put::{Expect, Mending};
use crate::tests::open;
use crate::{Board, Settings, Variables};

/// A closed type with an enum, a pattern, an integer and a map of
/// integers, so each kind of schema refusal quotes what it refuses.
const PROBE_SCHEMA: &str = r#"{
    "type": "object",
    "additionalProperties": false,
    "properties": {
        "$type": {"const": "lr/probe/v1"},
        "kind": {"enum": ["a", "b"]},
        "code": {"type": "string", "pattern": "^[a-z]{1,3}$"},
        "count": {"type": "integer"},
        "map": {"type": "object", "additionalProperties": {"type": "integer"}}
    }
}"#;

fn probing() -> board_scenario::Scenario {
    let scenario = board();
    scenario.write(
        ".board/types/lr/probe/v1.schema.json",
        Item::File(PROBE_SCHEMA),
    );
    scenario
}

fn probe(fields: &serde_json::Value) -> String {
    let mut record = json!({"$type": "lr/probe/v1"});
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    record.to_string()
}

#[test]
fn a_schema_refusal_of_a_token_shows_it_as_a_star_and_one_of_a_plain_value_quotes_it() {
    let (scenario, token) = (probing(), secret());
    let board = scanned(&scenario);
    for fields in [
        json!({"kind": token}),
        json!({"code": token}),
        json!({"count": token}),
        json!({"map": {token.clone(): "z"}}),
        json!({token.clone(): 1}),
    ] {
        let error = put(&board, "/notes/p", &probe(&fields)).unwrap_err();
        assert_eq!(error.code(), Code::RecordInvalid, "{fields}: {error}");
        assert!(!shown(&error).contains(&token), "{}", shown(&error));
        assert!(shown(&error).contains('*'), "{}", shown(&error));
    }
    let map = put(
        &board,
        "/notes/p",
        &probe(&json!({"map": {token.clone(): "z"}})),
    );
    assert_eq!(map.unwrap_err().fields().pointer.as_deref(), Some("/map/*"));
    let plain = put(&board, "/notes/p", &probe(&json!({"kind": "c"}))).unwrap_err();
    assert_eq!(plain.code(), Code::RecordInvalid, "{plain}");
    assert!(plain.to_string().contains("\"c\""), "{plain}");
    let plain_key = put(&board, "/notes/p", &probe(&json!({"map": {"k": "z"}}))).unwrap_err();
    assert_eq!(plain_key.fields().pointer.as_deref(), Some("/map/k"));
    assert!(!scenario.workdir().join("notes").exists());
}

#[test]
fn a_batch_line_refused_by_its_schema_shows_a_token_as_a_star() {
    let (scenario, token) = (probing(), secret());
    let batch = format!(
        "{}\n{}\n",
        json!({"path": "/notes/a", "record": {"$type": "lr/probe/v1", "kind": token}}),
        json!({"path": "/notes/b", "record": {"$type": "lr/probe/v1", "kind": "c"}}),
    );
    let error = (scanned(&scenario).put_batch(&mut batch.as_bytes())).unwrap_err();
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    let lines = error.fields().refusals;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1].message.contains("\"c\""), "{lines:?}");
}

/// The probe board, mending its puts, so a field its type does not name
/// is dropped.
fn mending(scenario: &board_scenario::Scenario) -> Board {
    let mut board = open(scenario);
    let settings = Settings {
        now: std::time::UNIX_EPOCH,
        day_start: None,
        utc_offset: 0,
        caller: None,
        environment: Variables::default(),
        cache_home: None,
    };
    board.mend_with(
        Mending {
            session: None,
            settings,
        },
        Vec::new(),
    );
    board
}

#[test]
fn a_dropped_field_named_by_a_token_is_reported_as_a_star_and_a_plain_one_by_its_name() {
    let (scenario, token) = (probing(), secret());
    let board = mending(&scenario);
    let record = probe(&json!({token.clone(): 1, "extra": 2}));
    let report = board.put(&path("/notes/p"), Expect::Any, record.as_bytes());
    let report = report.unwrap();
    let mut dropped: Vec<String> = (report.mended.iter())
        .flat_map(|mended| mended.mends.dropped.iter())
        .map(|dropped| dropped.pointer.clone())
        .collect();
    dropped.sort();
    assert_eq!(dropped, ["/*", "/extra"]);
}

#[test]
fn a_record_still_refused_after_a_drop_names_the_dropped_token_as_a_star() {
    let (scenario, token) = (probing(), secret());
    let board = mending(&scenario);
    let record = probe(&json!({token.clone(): 1, "kind": "c"}));
    let error = (board.put(&path("/notes/p"), Expect::Any, record.as_bytes())).unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(error.to_string().contains("dropped /*"), "{error}");
}

#[test]
fn a_put_into_a_mount_that_takes_no_writes_never_prints_a_path_that_holds_a_token() {
    use super::super::through::{library, mounting};
    let (library, commit) = library();
    let scenario = mounting(&library, commit);
    scenario.write(".board/board.json", Item::File(CONFIG));
    library.write(".board/board.json", Item::Deleted);
    let token = secret();
    let board = scanned(&scenario);
    let at = format!("/vendor/{token}.md");
    let error = (board.put_file(&path(&at), Expect::Any, b"# Note\n")).unwrap_err();
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    let plain = (board.put_file(&path("/vendor/plain.md"), Expect::Any, b"# Note\n")).unwrap_err();
    assert_eq!(plain.code(), Code::PutThroughMount, "{plain}");
    assert!(
        shown(&plain).contains("/vendor/plain.md"),
        "{}",
        shown(&plain)
    );
}

#[test]
fn a_batch_whose_every_refused_line_holds_a_token_has_the_credential_hint_and_a_mixed_one_the_batch_hint()
 {
    let (scenario, token) = (probing(), secret());
    let line = |at: &str, note: &str, expect: Option<&str>| {
        let mut line = json!({"path": at, "record": {"$type": "lr/note/v1", "note": note}});
        if let Some(expect) = expect {
            line["expect"] = json!(expect);
        }
        line.to_string()
    };
    let board = scanned(&scenario);
    let tokens = format!(
        "{}\n{}\n",
        line("/notes/a", &token, None),
        line("/notes/b", &token, None)
    );
    let hint = |input: &str| {
        let error = board.put_batch(&mut input.as_bytes()).unwrap_err();
        error.refusal().hint.unwrap_or_default()
    };
    let credential = hint(&tokens);
    assert!(credential.contains("remove the credential"), "{credential}");
    assert!(
        !credential.contains("--allow-credential <rule>"),
        "{credential}"
    );
    scenario.write("notes/c.json", Item::File(r#"{"$type": "lr/note/v1"}"#));
    let mixed = format!(
        "{}\n{}\n",
        line("/notes/a", &token, None),
        line("/notes/c", "plain", Some("none"))
    );
    assert_eq!(
        hint(&mixed),
        "fix each line listed, then send the whole batch again; nothing was written"
    );
}
