use serde_json::{Value, json};

use super::listed;

/// A schema shaped like a plan-writing capability's input: two flags and three
/// properties that go only on stdin, one of them through a `$ref`.
fn plan_like() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "path": {"type": "string", "description": "The change's logical path."},
            "text": {"type": "string", "description": "The plan in Markdown."},
            "answers": {
                "$ref": "#/$defs/Answers",
                "description": "The plan's typed answers, which decide\nthe checks that apply."
            },
            "considered": {
                "type": "array",
                "items": {"$ref": "#/$defs/Considered"},
                "description": "The records the change surfaced that the plan does not build on."
            },
            "owed": {
                "type": "array",
                "items": {"$ref": "#/$defs/Owed"},
                "description": "The obligations the change leaves owed, each with why."
            }
        }
    })
}

#[test]
fn help_lists_each_stdin_property_with_its_description() {
    let schema = plan_like();
    let help = listed(
        &["answers", "considered", "owed"],
        schema["properties"].as_object(),
    );
    assert_eq!(
        help,
        "These properties go on stdin:\n  \
         answers: The plan's typed answers, which decide the checks that apply.\n  \
         considered: The records the change surfaced that the plan does not build on.\n  \
         owed: The obligations the change leaves owed, each with why."
    );
}

#[test]
fn a_stdin_property_with_no_description_is_listed_by_name_alone() {
    let schema = json!({
        "type": "object",
        "properties": {
            "tags": {"type": "array"},
            "owed": {"type": "array", "description": "  "}
        }
    });
    let help = listed(&["tags", "owed"], schema["properties"].as_object());
    assert_eq!(help, "These properties go on stdin:\n  tags\n  owed");
}

#[test]
fn a_stdin_name_and_description_are_listed_whole_however_long_as_board_0_2_0_did() {
    let long = "n".repeat(64 * 1024);
    let said = "word ".repeat(16 * 1024);
    let schema = json!({
        "type": "object",
        "properties": {
            "said": {"type": "object", "description": said},
            long.clone(): {"type": "object"}
        }
    });
    let help = listed(&["said", &long], schema["properties"].as_object());
    let lines: Vec<&str> = help.lines().collect();
    assert_eq!(lines[1], format!("  said: {}", said.trim_end()));
    assert_eq!(lines[2], format!("  {long}"));
}
