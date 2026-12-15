use std::time::{Duration, Instant};

use board_plugin::{Capability, Manifest};
use serde_json::{Map, Value, json};

use super::super::{Holds, flags, graft};
use super::example_value;

/// The capability `tasks.due`, whose input schema is `input`.
fn offered(input: &Value) -> Capability {
    let manifest = Manifest::from_value(json!({
        "$type": "board/plugin-manifest/v1",
        "name": "tasks",
        "version": "0.1.0",
        "description": "Open tasks.",
        "run": ["./run"],
        "capabilities": [{
            "name": "due",
            "description": "Open tasks due before a date.",
            "inputSchema": input,
            "outputSchema": {"type": "object"}
        }]
    }))
    .unwrap();
    manifest.capabilities.into_iter().next().unwrap()
}

/// An object schema with a string property for each of `names`, which
/// requires each of `required`.
fn strings(names: &[String], required: &[String]) -> Value {
    let properties: Map<String, Value> = (names.iter())
        .map(|name| (name.clone(), json!({"type": "string"})))
        .collect();
    json!({"type": "object", "required": required, "properties": properties})
}

/// The names `n0`, `n1` and on, `count` of them.
fn numbered(prefix: &str, count: usize) -> Vec<String> {
    (0..count).map(|n| format!("{prefix}{n}")).collect()
}

#[test]
fn an_example_longer_than_200_bytes_gives_the_flag_name_instead() {
    let long = "v".repeat(4 * 1024 * 1024);
    let examples = json!({"type": "string", "examples": [long]});
    assert_eq!(example_value("title", &examples, Holds::Text), "<title>");
    let listed = json!({"type": "array", "items": {"type": "string"}, "examples": [[{"a": long}]]});
    assert_eq!(example_value("refs", &listed, Holds::List), "<refs>");
    let choices = json!({"type": "string", "enum": [long]});
    assert_eq!(example_value("status", &choices, Holds::Text), "<status>");
    // Short ones are given as before.
    let short = json!({"type": "string", "examples": ["Fix the build"]});
    assert_eq!(example_value("title", &short, Holds::Text), "Fix the build");
    let object = json!({"type": "array", "items": {"type": "string"}, "examples": [[{"a": 1}]]});
    assert_eq!(example_value("refs", &object, Holds::List), r#"{"a":1}"#);
}

#[test]
fn such_as_is_looked_for_only_in_the_first_2048_bytes_of_a_description() {
    let early = json!({"type": "string", "description": "A path, such as /a/b."});
    assert_eq!(example_value("path", &early, Holds::Text), "/a/b");
    let late =
        json!({"type": "string", "description": format!("{}such as /a/b.", " ".repeat(4096))});
    assert_eq!(example_value("path", &late, Holds::Text), "<path>");
}

#[test]
fn a_flag_help_gives_its_whole_description_however_long_as_board_0_2_0_did() {
    let long = "é".repeat(1_000);
    let input = json!({
        "type": "object",
        "properties": {"path": {"type": "string", "description": long}}
    });
    let flags = flags(&offered(&input));
    assert_eq!(flags[0].help, long);
}

#[test]
fn a_schema_that_requires_more_than_64_names_gives_the_stdin_example() {
    let names = numbered("n", 65);
    let many = graft("tasks.due", &offered(&strings(&names, &names)), true);
    assert!(
        many.short.example().is_empty(),
        "{:?}",
        many.short.example()
    );
    let after = many.short.after("tasks.due");
    assert!(
        after.starts_with("Give the input as JSON on stdin"),
        "{after}"
    );
    // With 64 required names, every one a flag, the example gives them.
    let names = numbered("n", 64);
    let some = graft("tasks.due", &offered(&strings(&names, &names)), true);
    assert_eq!(some.short.example().len(), 2 * 64);
}

#[test]
fn the_example_gives_the_first_64_example_flags() {
    let names = numbered("o", 70);
    let mut input = strings(&names, &[]);
    input["x-board-example-flags"] = json!(names);
    let grafted = graft("tasks.due", &offered(&input), true);
    // The flags come in the order of the schema's properties.
    let mut given: Vec<String> = (grafted.short.example().into_iter())
        .filter(|word| word.starts_with("--"))
        .collect();
    given.sort();
    let mut first: Vec<String> = (0..64).map(|n| format!("--o{n}")).collect();
    first.sort();
    assert_eq!(given, first);
}

#[test]
fn a_property_whose_name_is_longer_than_1500_bytes_gets_no_flag() {
    let names = ["a".repeat(1_500), "b".repeat(1_501)];
    let found = flags(&offered(&strings(&names, &names)));
    let flagged: Vec<&str> = found.iter().map(|flag| flag.name.as_str()).collect();
    assert_eq!(flagged, [names[0].as_str()]);
}

#[test]
fn a_schema_with_40000_required_flags_is_grafted_quickly() {
    // Each flag's required name and each property's flag are looked up in
    // an ordered set; a scan of a list for each would take 1.6 billion
    // comparisons.
    let names = numbered("f", 40_000);
    let capability = offered(&strings(&names, &names));
    let started = Instant::now();
    let grafted = graft("tasks.due", &capability, true);
    let took = started.elapsed();
    assert!(took < Duration::from_secs(1), "the graft took {took:?}");
    let (_, flags, ..) = grafted.offered.as_ref().unwrap();
    assert_eq!(flags.len(), 40_000);
    assert!(flags.iter().all(|flag| flag.required));
}

#[test]
fn a_call_that_asks_for_no_help_builds_no_smallest_input() {
    let input = json!({
        "type": "object",
        "required": ["config"],
        "properties": {"config": {"type": "object", "required": ["a"], "properties": {"a": {"type": "string"}}}}
    });
    let called = offered(&input);
    let grafted = graft("tasks.due", &called, false);
    assert!(!called.input.smallest_built());
    let after = grafted.short.after("tasks.due");
    assert!(!after.contains("echo"), "{after}");
    // Its twin that asks for help builds it and prints it.
    let helped = offered(&input);
    let grafted = graft("tasks.due", &helped, true);
    assert!(helped.input.smallest_built());
    let after = grafted.short.after("tasks.due");
    assert!(after.contains("echo"), "{after}");
    let arguments = |words: &[&str]| -> Vec<std::ffi::OsString> {
        words.iter().map(std::ffi::OsString::from).collect()
    };
    assert!(!super::helping(&arguments(&[
        "board",
        "call",
        "tasks.due",
        "--config",
        "{}"
    ])));
    assert!(super::helping(&arguments(&[
        "board",
        "call",
        "tasks.due",
        "-h"
    ])));
}

#[test]
fn the_example_prints_under_example_after_the_required_flags_and_before_the_help_line() {
    let input = json!({
        "type": "object",
        "required": ["title"],
        "properties": {"title": {"type": "string", "examples": ["Paint the shed"]}}
    });
    let grafted = graft("tasks.due", &offered(&input), true);
    assert_eq!(
        grafted.short.after("tasks.due"),
        "Example:\n  board call tasks.due --title 'Paint the shed'\n\n\
         `board call tasks.due --help` lists every flag."
    );
    let piped = json!({
        "type": "object",
        "required": ["o"],
        "properties": {"o": {"type": "object"}}
    });
    let grafted = graft("tasks.due", &offered(&piped), true);
    assert_eq!(
        grafted.short.after("tasks.due"),
        "Give the input as JSON on stdin.\n\nExample:\n  echo '{\"o\":{}}' | board call tasks.due\n\n\
         `board call tasks.due --help` lists every flag."
    );
}

#[test]
fn a_value_the_scan_cuts_with_its_flag_becomes_the_flags_name_and_an_unscanned_example_quotes_no_schema()
 {
    let input = json!({
        "type": "object",
        "required": ["a", "b"],
        "properties": {
            "a": {"type": "string", "examples": ["KEY"]},
            "b": {"type": "string", "examples": ["plain"]}
        }
    });
    let mut grafted = graft("tasks.due", &offered(&input), true);
    grafted.shown(|texts| {
        for text in texts.iter_mut() {
            *text = text.replace("--a KEY", "*").replace("KEY", "*");
        }
        Ok::<bool, ()>(true)
    });
    assert_eq!(grafted.short.example(), ["--a", "<a>", "--b", "plain"]);
    let mut failed = graft("tasks.due", &offered(&input), true);
    failed.shown(|_| Err(()));
    assert_eq!(failed.short.example(), ["--a", "<a>", "--b", "<b>"]);
}
