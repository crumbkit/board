//! Put and the masker read each line decoded up to four times, so a key
//! that gitleaks finds in a line decoded up to four times is refused and
//! shown as `*` or withheld, and a line still escaped after four decodes
//! is refused with the rule `board-escape-depth`, unless HEAD holds it,
//! and withheld wherever it is shown. Each key is made for this run, so no
//! secret is written in a test file.

use std::time::Duration;

use board_model::{Code, canonical_json, parse_json};
use board_scenario::credentials::aws;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::{CONFIG, board, credentials, gitleaks, path, put, scanned};
use crate::gitleaks::{Gitleaks, WITHHELD};
use crate::put::{Expect, PutError, try_shown_output};

mod equivalence;
mod linear;
mod named;
pub(in crate::put) mod reference;

/// The rule a line still escaped after four decodes is refused with.
const DEPTH: &str = "board-escape-depth";

/// Each value escaped more than once before `key`, by what it holds: a
/// literal `\n`, a doubled `\t`, and a JSON text whose inner string holds
/// `\n`.
fn layered(key: &str) -> [(&'static str, String); 3] {
    [
        ("a literal \\n", format!("x\\n{key}")),
        ("a doubled \\t", format!("x\\\\t{key}")),
        (
            "a JSON text holding \\n",
            json!({"k": format!("x\n{key}")}).to_string(),
        ),
    ]
}

/// A value whose line is still escaped after four decodes: 16 backslashes
/// and `n` before `rest`.
fn deep(rest: &str) -> String {
    format!("x{}n{rest}", "\\".repeat(16))
}

fn note(value: &str) -> String {
    json!({"$type": "lr/note/v1", "token": value}).to_string()
}

fn scan(state: &std::path::Path) -> Gitleaks {
    Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.to_path_buf(),
        Duration::from_secs(30),
    )
}

/// A type whose `n` is an integer, filed under `/notes/`.
const COUNTED: &str =
    r#"{"type": "object", "properties": {"n": {"type": "integer"}}, "x-board-folder": "/notes/"}"#;

/// The schema Board files warned writes' tasks with.
const TASK_V3: &str =
    include_str!("../../../../../../plugins/tasks/types/tasks/task/v3.schema.json");

/// A board whose HEAD holds `/notes/a` with `value` in its integer field,
/// and that record's bytes.
fn holding(value: &str) -> (Scenario, String) {
    let scenario = board();
    let record = json!({"$type": "lr/count/v1", "n": value});
    let held = String::from_utf8(canonical_json(&record).into_bytes()).unwrap();
    let files = [
        (".board/board.json", CONFIG),
        (".board/types/lr/count/v1.schema.json", COUNTED),
        (".board/types/tasks/task/v3.schema.json", TASK_V3),
        ("notes/a.json", &held),
    ];
    for (at, text) in files {
        scenario.write(at, Item::File(text));
    }
    scenario.commit(&files);
    (scenario, held)
}

/// Every text a refusal shows without its schema faults, which the command
/// line's scan of a failed run's output reads, as one string.
fn shown(refused: &PutError) -> String {
    let fields = board_model::Fields {
        faults: Vec::new(),
        ..refused.fields()
    };
    format!("{refused} {fields:?}")
}

/// `refused` printed as JSON with its faults, as `--json` prints a failed
/// run, after the command line's scan of that output.
fn printed_json(gitleaks: &Gitleaks, refused: &PutError) -> String {
    let refusal = refused.refusal();
    let document = json!({
        "message": refusal.message,
        "fields": Value::Object(refusal.fields),
    });
    let mut out = serde_json::to_vec_pretty(&document).unwrap();
    try_shown_output(gitleaks, &mut [&mut out]).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn a_key_in_text_escaped_more_than_once_is_refused_and_nothing_is_written() {
    let key = aws();
    let mut accepted = Vec::new();
    for (what, value) in layered(&key) {
        let scenario = board();
        let board = scanned(&scenario);
        let Err(error) = put(&board, "/notes/a", &note(&value)) else {
            accepted.push(what);
            continue;
        };
        assert_eq!(error.code(), Code::PutCredential, "{what}: {error}");
        assert!(!error.to_string().contains(&key), "{what}: {error}");
        assert!(
            !scenario.workdir().join("notes/a.json").exists(),
            "{what}: nothing is written"
        );
    }
    assert_eq!(accepted, Vec::<&str>::new());
}

#[test]
fn a_key_in_text_escaped_more_than_once_shows_in_no_strict_refusal_json_fault_batch_line_or_warning()
 {
    let key = aws();
    for (what, value) in layered(&key) {
        let (scenario, held) = holding(&value);
        let gitleaks = credentials(&scenario, gitleaks(), Duration::from_secs(30)).gitleaks;
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let text = shown(&refused);
        assert!(!text.contains(&key), "{what}: {text}");
        let printed = printed_json(&gitleaks, &refused);
        assert!(!printed.contains(&key), "{what}: {printed}");
        let board = scanned(&scenario);
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{what}: {error}"));
        let warning = format!("{:?}", report.writes[0].warnings);
        assert!(!warning.contains(&key), "{what}: {warning}");
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{what}: {error}"));
        let warning = format!("{:?}", report.writes[0].warnings);
        assert!(!warning.contains(&key), "{what}: {warning}");
    }
}

#[test]
fn a_line_still_escaped_after_four_decodes_is_refused_and_its_help_names_no_credential() {
    let scenario = board();
    let board = scanned(&scenario);
    for value in [deep(&aws()), deep(" plain words")] {
        let error = put(&board, "/notes/a", &note(&value)).unwrap_err();
        assert_eq!(error.code(), Code::PutCredential, "{error}");
        let PutError::Credential(found) = &error else {
            panic!("{error:?}");
        };
        assert_eq!(found.rule, DEPTH);
        assert_eq!(found.pointer.as_deref(), Some("/token"));
        let refusal = error.refusal();
        let hint = refusal.hint.unwrap_or_default();
        for said in [&refusal.message, &hint] {
            assert!(!said.contains("credential"), "{said}");
            assert!(!said.contains("gitleaks"), "{said}");
        }
        assert!(hint.contains("escaping"), "{hint}");
        assert!(!scenario.workdir().join("notes/a.json").exists());
        let line =
            json!({"path": "/notes/a", "record": parse_json(note(&value).as_bytes()).unwrap()})
                .to_string()
                + "\n";
        let error = (board.put_batch(&mut line.as_bytes())).unwrap_err();
        let hint = error.refusal().hint.unwrap_or_default();
        assert!(!hint.contains("credential"), "{hint}");
        assert!(hint.contains("escaping"), "{hint}");
        assert!(!scenario.workdir().join("notes/a.json").exists());
    }
}

#[test]
fn a_line_still_escaped_after_four_decodes_that_head_holds_is_written_and_withheld_from_its_warning()
 {
    let value = deep(" plain words");
    let (scenario, held) = holding(&value);
    let report = (scanned(&scenario).put(&path("/notes/a"), Expect::Any, held.as_bytes()))
        .unwrap_or_else(|error| panic!("{error}"));
    let warning = &report.writes[0].warnings[0];
    let said = format!("{warning:?}");
    assert!(said.contains(WITHHELD), "{said}");
    assert!(!said.contains("plain words"), "{said}");
}

#[test]
fn the_masker_withholds_a_line_still_escaped_after_four_decodes_and_keeps_eight_backslashes() {
    let state = tempfile::tempdir().unwrap();
    let scan = scan(state.path());
    let eight = format!("x{}n plain", "\\".repeat(8));
    let mut texts = [format!("first\n{}\nlast", deep(" plain")), eight.clone()];
    assert!(scan.redact(&mut texts).unwrap());
    assert_eq!(texts[0], format!("first\n{WITHHELD}\nlast"));
    assert_eq!(texts[1], eight);
}

#[test]
fn the_masker_cuts_or_withholds_a_key_in_text_escaped_more_than_once() {
    let state = tempfile::tempdir().unwrap();
    let scan = scan(state.path());
    let key = aws();
    let mut printed = Vec::new();
    for (what, value) in layered(&key) {
        let quoted = serde_json::to_string(&value).unwrap();
        let mut texts = [
            format!("at \"/n\": {quoted} is a string; give an integer"),
            format!("keep\n{value}\nkeep"),
        ];
        scan.redact(&mut texts).unwrap();
        if texts.iter().any(|text| text.contains(&key)) {
            printed.push(what);
        }
        assert!(
            texts[1].starts_with("keep\n") && texts[1].ends_with("\nkeep"),
            "{what}"
        );
    }
    assert_eq!(printed, Vec::<&str>::new());
}

#[test]
fn text_escaped_more_than_once_without_a_key_is_written_and_shown_unchanged() {
    let scenario = board();
    let board = scanned(&scenario);
    let state = tempfile::tempdir().unwrap();
    let scan = scan(state.path());
    for (what, value) in layered("plain words") {
        put(&board, "/notes/a", &note(&value)).unwrap_or_else(|error| panic!("{what}: {error}"));
        let quoted = serde_json::to_string(&value).unwrap();
        let mut texts = [format!("at \"/n\": {quoted} is a string"), value.clone()];
        let before = texts.clone();
        assert!(!scan.redact(&mut texts).unwrap(), "{what}");
        assert_eq!(texts, before, "{what}");
    }
}

#[test]
fn a_record_value_is_refused_from_eight_backslashes_before_an_escape_letter_and_nine_before_a_character_that_starts_none()
 {
    let scenario = board();
    let board = scanned(&scenario);
    for (run, after, refused) in [
        (7, "n", false),
        (8, "n", true),
        (8, "q", false),
        (9, "q", true),
    ] {
        let value = format!("x{}{after} plain words", "\\".repeat(run));
        match put(&board, "/notes/a", &note(&value)) {
            Ok(_) => assert!(!refused, "{run} before {after} is written"),
            Err(PutError::Credential(found)) if refused => assert_eq!(found.rule, DEPTH),
            Err(error) => panic!("{run} before {after}: {error}"),
        }
    }
}

#[test]
fn a_write_that_keeps_a_line_still_escaped_from_head_is_written_and_one_that_adds_another_is_refused()
 {
    let value = deep(" plain words");
    let (scenario, _) = holding(&value);
    let board = scanned(&scenario);
    let kept = json!({"$type": "lr/count/v1", "m": "new words", "n": value}).to_string();
    (board.put(&path("/notes/a"), Expect::Any, kept.as_bytes()))
        .unwrap_or_else(|error| panic!("{error}"));
    let added = json!({"$type": "lr/count/v1", "m": deep(" other words"), "n": value});
    let error =
        (board.put(&path("/notes/a"), Expect::Any, added.to_string().as_bytes())).unwrap_err();
    let PutError::Credential(found) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(found.rule, DEPTH);
    assert_eq!(found.pointer.as_deref(), Some("/m"));
}
