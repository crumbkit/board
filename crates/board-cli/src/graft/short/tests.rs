use serde_json::json;

use super::super::{Holds, shortened};
use super::example_value;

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
fn a_flag_help_longer_than_its_cap_is_cut_and_ends_in_an_ellipsis() {
    assert_eq!(shortened("A path.", 1_500), "A path.");
    let long = "é".repeat(1_000);
    let cut = shortened(&long, 1_500);
    assert!(
        cut.ends_with('…') && cut.len() <= 1_500 + '…'.len_utf8(),
        "{cut}"
    );
}
