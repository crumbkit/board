//! Put scans each double-quoted JSON string decoded once, so a key right
//! after an escaped control character, a token whose backslashes a JSON
//! string doubles and a webhook whose slashes are escaped are refused, and
//! the masker cuts each of them from what a refusal shows. Each value is
//! made for this run, so no secret is written in a test file.

use std::time::Duration;

use board_model::Code;
use board_scenario::credentials::{
    ALPHANUMERIC, LETTERS, LOWER, above, aws, doubled, drawn, generic_key, github,
};
use serde_json::{Value, json};

use super::{board, gitleaks, path, put, scanned};
use crate::gitleaks::Gitleaks;
use crate::put::{Expect, PutError};

/// The characters a key follows, each of which a JSON string escapes.
const ESCAPED: [&str; 7] = ["\n", "\t", "\r", "\u{c}", "\u{8}", "\u{1}", "\n\t"];

fn note(value: &Value) -> String {
    json!({"$type": "lr/note/v1", "token": value}).to_string()
}

#[track_caller]
fn refused(error: &PutError, what: &str) {
    assert_eq!(error.code(), Code::PutCredential, "{what}: {error}");
}

#[test]
fn a_key_right_after_an_escaped_control_character_is_refused_and_its_plain_twin_is_written() {
    let scenario = board();
    let board = scanned(&scenario);
    for (at, escape) in ESCAPED.into_iter().enumerate() {
        let key = aws();
        let record = format!("/notes/a{at}");
        let error = put(&board, &record, &note(&json!(format!("x{escape}{key}")))).unwrap_err();
        refused(&error, &format!("{escape:?}"));
        assert!(!error.to_string().contains(&key), "{error}");
        assert!(
            !scenario
                .workdir()
                .join(format!("notes/a{at}.json"))
                .exists(),
            "{escape:?}: nothing is written"
        );
        let twin = note(&json!(format!("x{escape}plain words")));
        put(&board, &record, &twin).unwrap_or_else(|error| panic!("{escape:?}: {error}"));
    }
}

#[test]
fn a_doubled_escaped_token_or_a_quoted_generic_key_in_a_json_string_field_is_refused() {
    let scenario = board();
    let board = scanned(&scenario);
    let generic = format!("api_token = \"{}\"", generic_key(26, LOWER));
    for (what, value) in [
        ("a doubled \\u-escaped GitHub token", doubled(&github())),
        ("a quoted generic key", generic),
    ] {
        let error = put(&board, "/notes/a", &note(&json!(value))).unwrap_err();
        refused(&error, what);
        assert!(!scenario.workdir().join("notes/a.json").exists(), "{what}");
    }
    put(&board, "/notes/a", &note(&json!("api_token = \"short\""))).unwrap();
}

/// A Slack incoming webhook URL made for this run, with its host split so
/// no file holds one.
fn webhook() -> String {
    const ID: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    format!(
        "https://{}/services/T{}/B{}/{}",
        ["hooks.sl", "ack.com"].concat(),
        drawn(ID, 10),
        drawn(ID, 10),
        drawn(ALPHANUMERIC, 24)
    )
}

#[test]
fn a_webhook_whose_slashes_a_string_escapes_is_refused_whole_and_not_split_by_padding() {
    let scenario = board();
    let board = scanned(&scenario);
    let url = webhook();
    let text = format!("# Note\n\nv: \"{}\"\n", url.replace('/', "\\/"));
    let error = (board.put_file(&path("/notes/b.md"), Expect::Any, text.as_bytes())).unwrap_err();
    refused(&error, "a webhook");
    let plain = "# Note\n\nv: \"https:\\/\\/example.com\\/services\\/x\"\n";
    (board.put_file(&path("/notes/b.md"), Expect::Any, plain.as_bytes())).unwrap();
}

#[test]
fn the_masker_cuts_each_decoded_string_whole_and_leaves_the_rest() {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    let (key, url) = (aws(), webhook());
    let escaped_url = url.replace('/', "\\/");
    let tail = &url[url.len() - 24..];
    let mut texts = [
        format!(r#"at "/n": "x\n\t{key}" is a string; give an integer"#),
        format!(r#"v: "{escaped_url}" stays"#),
        "nothing here".to_owned(),
    ];
    assert!(scan.redact(&mut texts).unwrap());
    assert_eq!(texts[0], r#"at "/n": "*" is a string; give an integer"#);
    assert!(!texts[1].contains(tail), "{}", texts[1]);
    assert!(texts[1].starts_with("v: \"") && texts[1].ends_with("\" stays"));
    assert_eq!(texts[2], "nothing here");
}

/// A cut starts where gitleaks's match starts and ends one byte past where
/// it ends. The Azure client secret rule's match starts with the space
/// before the secret, where the pointer-escaped word before it ends; a
/// GitHub token's match ends at the token, one byte before the space after
/// it, so its cut ends where the word after it starts. Neither word
/// overlaps its cut, so both stay.
#[test]
fn the_masker_leaves_a_pointer_escaped_word_that_only_borders_a_cut() {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    let secret = above(3.0, || {
        format!("{}7Q~{}", drawn(LETTERS, 3), drawn(LETTERS, 32))
    });
    let token = github();
    let mut texts = [format!("a~1b {secret}"), format!("{token} c~1d")];
    assert!(scan.redact(&mut texts).unwrap());
    assert_eq!(texts, ["a~1b*", "*c~1d"]);
}

#[test]
fn a_key_in_a_long_or_deeply_nested_string_is_refused() {
    let scenario = board();
    let board = scanned(&scenario);
    let long = format!("{}{}", "x\n".repeat(400_000), aws());
    let error = put(&board, "/notes/a", &note(&json!(long))).unwrap_err();
    refused(&error, "a long string");
    let mut deep = json!(format!("x\n{}", aws()));
    for _ in 0..120 {
        deep = json!([deep]);
    }
    let error = put(&board, "/notes/a", &note(&deep)).unwrap_err();
    refused(&error, "a deep string");
    assert!(!scenario.workdir().join("notes/a.json").exists());
}

#[test]
fn the_masker_withholds_a_line_whose_decoded_escapes_hold_a_key_and_keeps_every_other_line() {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    let key = aws();
    let withheld = "(this line is withheld because it holds a credential)";
    let inch = r#"at "/a": "12\" screen" is a string; give an integer: size as 12""#;
    let mut texts = [
        format!("{inch}\n{inch}; at \"/n\": \"x\\n{key}\" is a string\nnext line"),
        format!(r#""q\"x" 12" "y\n{key}""#),
        inch.to_owned(),
        format!(r#"at "/n": "x\n{key}" is a string"#),
    ];
    assert!(scan.redact(&mut texts).unwrap());
    assert_eq!(texts[0], format!("{inch}\n{withheld}\nnext line"));
    assert_eq!(texts[1], withheld);
    assert_eq!(texts[2], inch);
    assert_eq!(texts[3], r#"at "/n": "*" is a string"#);
}
