//! What the decoded copy of a text holds, where each string lies in it,
//! and that it keeps the text's length and lines.

use super::{decoded_lines, decoded_strings};

#[test]
fn each_escape_is_decoded_once_and_padded_after_the_decoded_text() {
    let text = r#"{"a":"x\nK","b":"x\t\fK","c":"q\"K\\","d":"e\/K\u0001\u00e9"}"#;
    let (decoded, ranges) = decoded_strings(text).expect("the strings hold escapes");
    assert_eq!(
        decoded,
        r#"{"a":"x K ","b":"x  K  ","c":"q"K\  ","d":"e/K é          "}"#
    );
    assert_eq!(decoded.len(), text.len());
    let contents: Vec<&str> = ranges.iter().map(|(from, to)| &text[*from..*to]).collect();
    assert_eq!(
        contents,
        [r"x\nK", r"x\t\fK", r#"q\"K\\"#, r"e\/K\u0001\u00e9"]
    );
}

#[test]
fn a_key_an_escape_splits_is_whole_in_the_decoded_copy() {
    let text = r#""AKIA\u0041BCD" "\\u0067hp""#;
    let (decoded, _) = decoded_strings(text).expect("the strings hold escapes");
    assert_eq!(decoded, r#""AKIAABCD     " "\u0067hp ""#);
}

#[test]
fn a_surrogate_pair_is_one_character_and_a_lone_surrogate_or_unknown_escape_stays() {
    let text = r#""\ud83d\ude00x" "\ud83dx" "\qx" "\u12x""#;
    let (decoded, _) = decoded_strings(text).expect("the strings hold escapes");
    assert_eq!(
        decoded,
        "\"\u{1f600}x        \" \"\\ud83dx\" \"\\qx\" \"\\u12x\""
    );
    assert_eq!(decoded.len(), text.len());
}

#[test]
fn an_unterminated_string_is_decoded_to_its_line_break_and_lines_keep_their_place() {
    let text = "\"open x\\nK\nnext \"y\\tZ\" after \"tail\\n";
    let (decoded, ranges) = decoded_strings(text).expect("the strings hold escapes");
    assert_eq!(decoded, "\"open x K \nnext \"y Z \" after \"tail  ");
    assert_eq!(decoded.lines().count(), text.lines().count());
    assert_eq!(ranges.len(), 3);
}

#[test]
fn a_text_without_a_string_or_a_backslash_in_one_gives_none() {
    assert_eq!(decoded_strings("plain words"), None);
    assert_eq!(decoded_strings(r#"{"a":"b"} \n outside"#), None);
    assert_eq!(decoded_strings(""), None);
}

#[test]
fn a_long_or_deep_string_is_decoded_whole() {
    let deep = format!("{}\"x\\nK\"{}", "[".repeat(10_000), "]".repeat(10_000));
    let (decoded, _) = decoded_strings(&deep).expect("the string holds an escape");
    assert!(decoded.contains("\"x K \""));
    let long = format!("\"{}K\"", "x\\n".repeat(1 << 20));
    let (decoded, _) = decoded_strings(&long).expect("the string holds escapes");
    assert_eq!(decoded.len(), long.len());
    assert!(decoded.starts_with("\"x x x "));
    assert!(decoded.contains("x x K "));
}

#[test]
fn each_line_with_a_backslash_is_decoded_once_and_every_other_line_is_empty() {
    let text = "say 12\" then \"q\\\"x\" 12\" \"y\\nK\" end\nno escape here\n\\u0041B";
    let copy = decoded_lines(text).expect("a line holds a backslash");
    assert_eq!(copy, "say 12\" then \"q\"x\" 12\" \"y K\" end\n\nAB");
    assert_eq!(copy.lines().count(), text.lines().count());
    assert_eq!(decoded_lines("no escape\nanywhere"), None);
}
