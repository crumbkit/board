//! A refusal prints each Unicode format character (category Cf), such as
//! U+202E, which reverses the text after it, and U+200B, a zero-width
//! space, as `\u{202e}` and `\u{200b}` in every fault line and in its
//! smallest input, as crumbkit prints one in a refusal's `error:` message.

use super::*;

/// A schema whose `a`, `\u{200b}m` and `\u{202e}k` take integers, the
/// last two required, and whose `z` takes only `k`.
fn formatted() -> Value {
    json!({
        "type": "object",
        "required": ["\u{202e}k", "\u{200b}m"],
        "properties": {
            "$type": {"const": "lr/formatted/v1"},
            "a": {"type": "integer"},
            "\u{200b}m": {"type": "integer"},
            "\u{202e}k": {"type": "integer"},
            "z": {"type": "object", "properties": {"k": {}}, "additionalProperties": false}
        },
        "additionalProperties": false
    })
}

#[test]
fn a_format_character_in_a_later_fault_line_and_the_smallest_input_prints_as_its_escape() {
    let scenario = board();
    scenario
        .write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
        )
        .write(
            ".board/types/lr/formatted/v1.schema.json",
            Item::File(&formatted().to_string()),
        );
    // In pointer order: `/a`, then `/z` with an extra name, then the two
    // failing keys.
    let record = json!({
        "$type": "lr/formatted/v1",
        "a": "x",
        "z": {"\u{202e}x\u{200b}": 1},
        "\u{200b}m": "y",
        "\u{202e}k": "w"
    })
    .to_string();
    let raw = ['\u{202e}', '\u{200b}'];
    let refused = board_with(
        scenario.workdir(),
        None,
        &["put", "--strict", "/f/a"],
        record.as_bytes(),
    );
    let stderr = text(&refused.stderr);
    assert_eq!(refused.code, 1, "{stderr}");
    assert!(stderr.contains("in 4 places"), "{stderr}");
    assert!(!stderr.contains(raw), "{stderr:?}");
    let line = |start: &str| {
        (stderr.lines())
            .find(|line| line.trim_start().starts_with(start))
            .unwrap_or_else(|| panic!("{start}: {stderr}"))
    };
    assert!(
        line("at \"/z\": ").contains(r"\u{202e}x\u{200b}"),
        "{stderr}"
    );
    let smallest = line("smallest input: ");
    assert!(
        smallest.contains(r"\u{202e}k") && smallest.contains(r"\u{200b}m"),
        "{stderr}"
    );
    let refused = board_with(
        scenario.workdir(),
        None,
        &["--json", "put", "--strict", "/f/a"],
        record.as_bytes(),
    );
    let document = json(&refused);
    let message = document["message"].as_str().unwrap();
    assert!(!message.contains(raw), "{message:?}");
    assert!(message.contains(r"\u{202e}x\u{200b}"), "{message}");
    assert!(message.contains(r"smallest input: "), "{message}");
}
