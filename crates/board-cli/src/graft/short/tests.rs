use board_plugin::{Capability, Manifest};
use serde_json::{Value, json};

use super::super::{Holds, flags};
use super::{example_value, short};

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

/// The example line of the short help of `tasks.due`, whose input schema
/// is `input`.
fn example(input: &Value) -> String {
    let offered = offered(input);
    let after = short("tasks.due", &offered, &flags(&offered)).after;
    let line = after.lines().skip_while(|line| *line != "Example:").nth(1);
    line.unwrap().trim_start().to_owned()
}

#[test]
fn an_example_value_that_is_not_plain_prints_as_its_placeholder() {
    for value in [
        "it's",
        "a\\b",
        "a\"b",
        "a`b`",
        "a b",
        "a\u{1b}[2Kb",
        "a\nb",
        "a\u{7f}b",
        "a\u{202e}b",
        "a\u{200b}b",
        "café",
        "$HOME",
        "a;b",
        "-x",
        "=ls",
        "",
    ] {
        let schema = json!({"type": "string", "examples": [value]});
        assert_eq!(
            example_value("title", &schema, Holds::Text),
            "<title>",
            "{value:?}"
        );
        let schema = json!({"type": "string", "enum": [value]});
        assert_eq!(
            example_value("status", &schema, Holds::Text),
            "<status>",
            "{value:?}"
        );
    }
    let said = json!({"type": "string", "description": "A path, such as /a\\'b."});
    assert_eq!(example_value("path", &said, Holds::Text), "<path>");
}

#[test]
fn a_plain_example_value_prints_as_it_is() {
    for value in ["open", "/repos/board", "a.b_c-d/e:f@g,h=i+j", "42"] {
        let schema = json!({"type": "string", "examples": [value]});
        assert_eq!(example_value("title", &schema, Holds::Text), value);
    }
    let said = json!({"type": "string", "description": "A path, such as /a/b."});
    assert_eq!(example_value("path", &said, Holds::Text), "/a/b");
    let listed = json!({"type": "array", "items": {"type": "string", "examples": ["/x"]}});
    assert_eq!(example_value("refs", &listed, Holds::List), "/x");
    let long = json!({"type": "string", "examples": ["v".repeat(201)]});
    assert_eq!(example_value("title", &long, Holds::Text), "<title>");
    let number = json!({"type": "integer", "minimum": 3});
    assert_eq!(example_value("limit", &number, Holds::Number), "3");
    let flag = json!({"type": "boolean"});
    assert_eq!(example_value("all", &flag, Holds::Boolean), "true");
}

#[test]
fn the_example_gives_each_required_flag_when_every_required_property_is_one() {
    let input = json!({
        "type": "object",
        "required": ["title", "refs"],
        "properties": {
            "title": {"type": "string"},
            "refs": {"type": "array", "items": {"type": "string"}, "description": "Such as /p."},
            "note": {"type": "string", "examples": ["n"]}
        },
        "additionalProperties": false
    });
    assert_eq!(
        example(&input),
        "board call tasks.due --refs <refs> --title <title>"
    );
    let offered = offered(&input);
    let page = short("tasks.due", &offered, &flags(&offered));
    assert_eq!(page.required, ["refs", "title"]);
    assert_eq!(
        page.usage.as_deref(),
        Some("board call tasks.due --refs <refs>... --title <title> [OPTIONS]")
    );
}

#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the test runs the printed line in /bin/sh to see that it prints the JSON"
)]
fn the_stdin_example_pipes_the_smallest_input_with_printf() {
    let input = json!({
        "type": "object",
        "required": ["when"],
        "properties": {"when": {"type": "object", "required": ["day"], "properties": {"day": {"const": "monday"}}}}
    });
    let line = example(&input);
    assert_eq!(
        line,
        r#"printf '%s' '{"when":{"day":"monday"}}' | board call tasks.due"#
    );
    if !std::path::Path::new("/bin/sh").exists() {
        return;
    }
    let printed = line.split(" | ").next().unwrap();
    let ran = std::process::Command::new("/bin/sh")
        .args(["-c", printed])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(ran.stdout).unwrap(),
        r#"{"when":{"day":"monday"}}"#
    );
}

#[test]
fn a_smallest_input_that_does_not_print_as_it_is_gives_the_json_placeholder() {
    for value in ["it's", "a\\b", "a\nb", "a\u{202e}b", "a\u{1b}b"] {
        let input = json!({
            "type": "object",
            "required": ["when"],
            "properties": {"when": {"type": "object", "required": ["day"], "properties": {"day": {"const": value}}}}
        });
        assert_eq!(
            example(&input),
            "printf '%s' '<json>' | board call tasks.due",
            "{value:?}"
        );
    }
}

#[test]
fn a_number_example_meets_every_bound_the_schema_states() {
    for (schema, value) in [
        (json!({"type": "integer", "exclusiveMinimum": 3}), "4"),
        (json!({"type": "number", "exclusiveMinimum": 3}), "4"),
        (json!({"type": "integer", "maximum": 0}), "0"),
        (json!({"type": "number", "exclusiveMaximum": 0.5}), "0"),
        (json!({"type": "number", "minimum": 1.5}), "1.5"),
        (json!({"type": "integer", "minimum": 1.5}), "2"),
        (json!({"type": "integer", "minimum": 2, "maximum": 4}), "2"),
        (
            json!({"type": "integer", "minimum": 3, "multipleOf": 5}),
            "5",
        ),
        (
            json!({"type": "number", "minimum": 0.5, "maximum": 0.5}),
            "0.5",
        ),
        // Below 2^53 a number bound is exact as an f64.
        (
            json!({"type": "number", "minimum": 9_007_199_254_740_991_u64}),
            "9007199254740991",
        ),
        // Above 2^53 an integer bound is compared exactly.
        (
            json!({"type": "integer", "minimum": 9_007_199_254_740_993_u64}),
            "9007199254740993",
        ),
        (
            json!({"type": "integer", "exclusiveMinimum": 9_007_199_254_740_993_u64}),
            "9007199254740994",
        ),
    ] {
        assert_eq!(
            example_value("limit", &schema, Holds::Number),
            value,
            "{schema}"
        );
    }
}

#[test]
fn a_number_example_that_no_simple_value_meets_prints_as_its_placeholder() {
    for schema in [
        json!({"type": "integer", "minimum": 5, "maximum": 4}),
        json!({"type": "integer", "minimum": 1.2, "maximum": 1.8}),
        json!({"type": "number", "exclusiveMinimum": 0, "exclusiveMaximum": 1}),
        json!({"type": "number", "minimum": 0.25, "multipleOf": 0.1}),
        json!({"type": "integer", "minimum": "3"}),
        json!({"type": "integer", "minimum": 1e300}),
        // A negative value starts with `-`, so it is not plain.
        json!({"type": "integer", "maximum": -5}),
        json!({"type": "number", "exclusiveMaximum": 0}),
        // A number bound or example of magnitude 2^53 or more.
        json!({"type": "number", "minimum": 9_007_199_254_740_993_u64}),
        json!({"type": "number", "minimum": 1_152_921_504_606_847_000_u64}),
        json!({"type": "number", "minimum": 1_152_921_504_606_846_976_u64}),
        json!({"type": "number", "maximum": -1_152_921_504_606_846_976_i64}),
        json!({"type": "number", "exclusiveMinimum": 9_007_199_254_740_991_u64}),
        json!({"type": "number", "multipleOf": 9_007_199_254_740_992_u64}),
        // An integer bound past the range of an integer flag.
        json!({"type": "integer", "minimum": u64::MAX}),
    ] {
        assert_eq!(
            example_value("limit", &schema, Holds::Number),
            "<limit>",
            "{schema}"
        );
    }
}
