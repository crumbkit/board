//! A refusal raised before the credential scan, and a dropped field's
//! warning, never echo a value, a key or a path segment gitleaks finds a
//! credential in: each span it reports shows as `*`, while a plain value,
//! however long, is still quoted.

use std::fmt::Write as _;

use board_model::Code;
use board_scenario::Item;
use serde_json::json;

use super::{CONFIG, board, flagged, gitleaks, path, put, scanned, secret, shown};
use crate::Board;
use crate::put::Expect;
use crate::tests::open;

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

/// A board scanning its puts, which are strict, so a record its schema
/// refuses is refused and its refusal shown.
fn strictly(scenario: &board_scenario::Scenario) -> Board {
    let mut board = scanned(scenario);
    board.put_strictly();
    board
}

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
    let board = strictly(&scenario);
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
    let error = (strictly(&scenario).put_batch(&mut batch.as_bytes())).unwrap_err();
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    let lines = error.fields().refusals;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1].message.contains("\"c\""), "{lines:?}");
}

/// The probe board, dropping each field its type does not name, and
/// scanning its puts.
fn dropping(scenario: &board_scenario::Scenario) -> Board {
    let mut board = open(scenario);
    board.scan_with(super::credentials(
        scenario,
        gitleaks(),
        std::time::Duration::from_secs(30),
    ));
    board.drop_unnamed_fields();
    board.put_strictly();
    board
}

#[test]
fn a_dropped_field_named_by_a_token_is_reported_as_a_star_and_a_plain_one_by_its_name() {
    let (scenario, token) = (probing(), secret());
    let board = dropping(&scenario);
    // A long mixed key gitleaks finds nothing in keeps its name.
    let long = "fieldName2026RenamedV2Key";
    let record = probe(&json!({token.clone(): 1, "extra": 2, long: 3}));
    let report = board.put(&path("/notes/p"), Expect::Any, record.as_bytes());
    let report = report.unwrap();
    let mut dropped: Vec<String> = (report.dropped.iter())
        .map(|dropped| dropped.pointer.clone())
        .collect();
    dropped.sort();
    assert_eq!(dropped, ["/*", "/extra", "/fieldName2026RenamedV2Key"]);
}

#[test]
fn a_record_still_refused_after_a_drop_names_the_dropped_token_as_a_star() {
    let (scenario, token) = (probing(), secret());
    let board = dropping(&scenario);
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
    let board = strictly(&scenario);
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
    let board = strictly(&scenario);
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

/// `token` as U+ code points, and as `\\U` escapes, which gitleaks decodes.
fn escapes(token: &str) -> [String; 2] {
    let points = (token.chars())
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect::<Vec<_>>()
        .join(" ");
    let upper = token.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "\\U{:04X}", u32::from(c));
        out
    });
    [points, upper]
}

#[test]
fn a_schema_refusal_of_an_escaped_token_shows_nothing_gitleaks_flags_and_a_long_plain_value_is_quoted()
 {
    let scenario = probing();
    let board = strictly(&scenario);
    for escaped in escapes(&secret()) {
        assert!(flagged(&escaped), "{escaped}");
        for fields in [
            json!({"kind": escaped}),
            json!({"code": escaped}),
            json!({"map": {escaped.clone(): "z"}}),
        ] {
            let error = put(&board, "/notes/p", &probe(&fields)).unwrap_err();
            assert_eq!(error.code(), Code::RecordInvalid, "{fields}: {error}");
            assert!(!flagged(&shown(&error)), "{}", shown(&error));
            assert!(!shown(&error).contains(&escaped), "{}", shown(&error));
        }
    }
    let long = "build2026v11x29candidate7";
    let plain = put(&board, "/notes/p", &probe(&json!({"kind": long}))).unwrap_err();
    assert!(shown(&plain).contains(long), "{}", shown(&plain));
    assert!(!scenario.workdir().join("notes").exists());
}

#[test]
fn a_bulk_reason_holding_a_token_warns_with_a_star_and_a_plain_one_is_quoted() {
    let (scenario, token) = (probing(), secret());
    let mut board = scanned(&scenario);
    board.mark_bulk_reason(&format!("{token}\nline")).unwrap();
    let report = board
        .put(&path("/notes/p"), Expect::Any, probe(&json!({})).as_bytes())
        .unwrap();
    let warning = &report.writes[0].warnings[0];
    assert_eq!(warning.code, Code::PutBulkReason);
    assert!(!warning.message.contains(&token), "{}", warning.message);
    assert!(warning.message.contains('*'), "{}", warning.message);
    let mut strict = scanned(&scenario);
    strict.put_strictly();
    let refused = strict
        .mark_bulk_reason(&format!("{token}\nline"))
        .unwrap_err();
    assert!(!shown(&refused).contains(&token), "{}", shown(&refused));
    let mut plain = scanned(&scenario);
    plain.mark_bulk_reason("plain\nline").unwrap();
    let report = plain
        .put(&path("/notes/q"), Expect::Any, probe(&json!({})).as_bytes())
        .unwrap();
    assert!(
        report.writes[0].warnings[0].message.contains("plain"),
        "{:?}",
        report.writes[0].warnings
    );
}
