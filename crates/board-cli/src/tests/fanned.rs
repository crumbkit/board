//! A schema whose required `$ref`s fan out without recursion: a refused
//! put against it and a plugin command whose input has its shape finish
//! quickly, with no smallest input, and a valid input is still accepted.

use std::time::{Duration, Instant};

use super::plugins::{RESULT, answering, installed};
use super::*;

/// The `$defs` `d0`..`d13`, each requiring four properties that `$ref` the
/// next one, under `x`, which may also be a string: a walk that builds
/// every required value builds 4^14 of them.
fn fanned() -> Value {
    let mut defs = serde_json::Map::new();
    for at in 0..14 {
        let next = json!({"$ref": format!("#/$defs/d{}", at + 1)});
        defs.insert(
            format!("d{at}"),
            json!({
                "type": "object",
                "required": ["a", "b", "c", "d"],
                "properties": {"a": next, "b": next, "c": next, "d": next}
            }),
        );
    }
    defs.insert("d14".to_owned(), json!({"type": "object"}));
    json!({
        "type": "object",
        "required": ["x"],
        "properties": {"x": {"anyOf": [{"$ref": "#/$defs/d0"}, {"type": "string"}]}},
        "$defs": defs
    })
}

/// The `$defs` `d0`..`d4`, each requiring four properties that `$ref` the
/// next one, with `d5` a `const` string of 256 KiB, under `x`, which may
/// also be a string: a walk within its node budget copies the `const`
/// 1,024 times.
fn fanned_const() -> Value {
    let mut schema = fanned();
    let defs = schema["$defs"].as_object_mut().unwrap();
    defs.retain(|name, _| ["d0", "d1", "d2", "d3", "d4"].contains(&name.as_str()));
    defs.insert("d5".to_owned(), json!({"const": "k".repeat(256 * 1024)}));
    schema
}

/// Runs `run` and asserts that it took less than a second.
fn quick<T>(what: &str, run: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let done = run();
    let took = started.elapsed();
    assert!(took < Duration::from_secs(1), "{what} took {took:?}");
    done
}

#[test]
fn a_refused_put_against_a_fanned_schema_finishes_with_its_faults_and_no_smallest_input() {
    refused_put_finishes(fanned());
}

#[test]
fn a_refused_put_against_a_schema_copying_a_large_const_finishes_with_no_smallest_input() {
    refused_put_finishes(fanned_const());
}

/// A refused put against `schema` finishes within a second with its
/// faults and no smallest input, and its valid twin is written.
fn refused_put_finishes(mut schema: Value) {
    let scenario = board();
    schema["properties"]["$type"] = json!({"const": "lr/fanned/v1"});
    // The board writes without committing, so the test needs no git identity.
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
        )
        .write(
            ".board/types/lr/fanned/v1.schema.json",
            Item::File(&schema.to_string()),
        );
    let record = r#"{"$type": "lr/fanned/v1", "x": 7}"#;
    let refused = quick("the refused put", || {
        board_with(
            scenario.workdir(),
            None,
            &["put", "/f/a"],
            record.as_bytes(),
        )
    });
    let stderr = text(&refused.stderr);
    assert_ne!(refused.code, 0, "{stderr}");
    assert!(stderr.contains("board::record::invalid"), "{stderr}");
    assert!(stderr.contains("at /x: "), "{stderr}");
    assert!(!stderr.contains("smallest input"), "{stderr}");
    // Its valid twin is written.
    let valid = r#"{"$type": "lr/fanned/v1", "x": "a"}"#;
    let written = quick("the valid put", || {
        board_with(scenario.workdir(), None, &["put", "/f/b"], valid.as_bytes())
    });
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
}

#[test]
fn a_plugin_command_whose_input_is_fanned_prints_its_help_and_takes_a_valid_input() {
    plugin_command_finishes(&fanned());
}

#[test]
fn a_plugin_command_whose_input_copies_a_large_const_prints_its_help_and_takes_a_valid_input() {
    plugin_command_finishes(&fanned_const());
}

/// A plugin command whose input schema is `schema` prints `-h`, takes a
/// valid input and refuses a bad one, each within a second.
fn plugin_command_finishes(schema: &Value) {
    let (board, data) = installed();
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "tasks",
        "version": "0.1.0",
        "description": "Open tasks.",
        "run": ["./run"],
        "capabilities": [{
            "name": "due",
            "description": "Open tasks due before a date.",
            "inputSchema": schema,
            "outputSchema": {"type": "object"}
        }]
    });
    data.write(
        "plugins/tasks/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write("plugins/tasks/run", Item::Executable(&answering(RESULT, 0)));
    let plugins = data.workdir().join("plugins");
    let call = |arguments: &[&str], stdin: &str| {
        board_full(
            board.workdir(),
            None,
            Some(&plugins),
            arguments,
            stdin.as_bytes(),
        )
    };
    let help = quick("-h", || call(&["call", "tasks.due", "-h"], ""));
    assert_eq!(help.code, 0, "{}", text(&help.stderr));
    assert!(
        text(&help.stdout).contains("Give the input as JSON on stdin."),
        "{}",
        text(&help.stdout)
    );
    let ran = quick("the valid call", || {
        call(&["call", "tasks.due"], r#"{"x": "a"}"#)
    });
    assert_eq!(ran.code, 0, "{}", text(&ran.stderr));
    let refused = quick("the refused call", || {
        call(&["call", "tasks.due"], r#"{"x": 7}"#)
    });
    assert_ne!(refused.code, 0);
    let stderr = text(&refused.stderr);
    assert!(stderr.contains("board::plugin::bad_input"), "{stderr}");
    assert!(!stderr.contains("smallest input"), "{stderr}");
}
