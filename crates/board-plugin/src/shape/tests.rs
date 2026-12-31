//! Runtime validators in `shape` agree with `crates/board-plugin/shapes.json`.
#![allow(clippy::disallowed_methods, reason = "BASE-5: test code")]

use serde_json::{Map, Value, json};

use super::*;

fn registry() -> Map<String, Value> {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("shapes.json");
    let text = std::fs::read(&file).unwrap();
    serde_json::from_slice(&text).unwrap()
}

/// Each program name the shape refuses, beside a twin it admits.
const PROGRAM_CASES: [(&str, &str); 7] = [
    ("bin/git", "git"),
    ("git log", "/usr/bin/git"),
    ("", "gitleaks"),
    (".", ".git-hook"),
    ("..", "..x"),
    ("/", "/bin/sh"),
    ("git\u{0}", "git-lfs"),
];

#[test]
fn the_program_name_type_refuses_and_admits_exactly_what_its_schema_does() {
    let schema = board_validate::Schema::compile(registry()["ProgramName"].clone()).unwrap();
    for (refused, admitted) in PROGRAM_CASES {
        assert!(refused.parse::<ProgramName>().is_err(), "{refused:?}");
        assert_eq!(
            schema.validate(&json!(refused)).unwrap_err().code(),
            board_model::Code::RecordInvalid,
            "{refused:?}"
        );
        let parsed: ProgramName = admitted.parse().unwrap();
        assert_eq!(parsed.as_str(), admitted);
        schema.validate(&json!(admitted)).unwrap();
    }
    // The manifest's `board_plugin::ProgramName` is this type.
    let manifest: crate::ProgramName = "git".parse::<ProgramName>().unwrap();
    assert_eq!(manifest.to_string(), "git");
}

#[test]
fn a_session_id_is_local_then_lowercase_hex_and_dashes() {
    let schema = board_validate::Schema::compile(registry()["SessionId"].clone()).unwrap();
    for (text, admitted) in [
        ("local_84ccdcef-4c52", true),
        ("local_9", true),
        ("local_", false),
        ("Local_9", false),
        ("local_9G", false),
        ("cse_9ba4", false),
        ("bogus", false),
    ] {
        assert_eq!(session_id(text), admitted, "{text}");
        assert_eq!(schema.validate(&json!(text)).is_ok(), admitted, "{text}");
    }
}
