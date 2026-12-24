//! What the decoded copy of a text holds, where each string lies in it,
//! and that it keeps the text's length and lines.

use super::{Pairing, decoded_strings};

#[test]
fn each_escape_is_decoded_once_and_padded_after_the_decoded_text() {
    let text = r#"{"a":"x\nK","b":"x\t\fK","c":"q\"K\\","d":"e\/K\u0001\u00e9"}"#;
    let (decoded, ranges) =
        decoded_strings(text, Pairing::First).expect("the strings hold escapes");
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
    let (decoded, _) = decoded_strings(text, Pairing::First).expect("the strings hold escapes");
    assert_eq!(decoded, r#""AKIAABCD     " "\u0067hp ""#);
}

#[test]
fn a_surrogate_pair_is_one_character_and_a_lone_surrogate_or_unknown_escape_stays() {
    let text = r#""\ud83d\ude00x" "\ud83dx" "\qx" "\u12x""#;
    let (decoded, _) = decoded_strings(text, Pairing::First).expect("the strings hold escapes");
    assert_eq!(
        decoded,
        "\"\u{1f600}x        \" \"\\ud83dx\" \"\\qx\" \"\\u12x\""
    );
    assert_eq!(decoded.len(), text.len());
}

#[test]
fn an_unterminated_string_is_decoded_to_its_line_break_and_lines_keep_their_place() {
    let text = "\"open x\\nK\nnext \"y\\tZ\" after \"tail\\n";
    let (decoded, ranges) =
        decoded_strings(text, Pairing::First).expect("the strings hold escapes");
    assert_eq!(decoded, "\"open x K \nnext \"y Z \" after \"tail  ");
    assert_eq!(decoded.lines().count(), text.lines().count());
    assert_eq!(ranges.len(), 3);
}

#[test]
fn a_text_without_a_string_or_a_backslash_in_one_gives_none() {
    assert_eq!(decoded_strings("plain words", Pairing::First), None);
    assert_eq!(
        decoded_strings(r#"{"a":"b"} \n outside"#, Pairing::First),
        None
    );
    assert_eq!(decoded_strings("", Pairing::First), None);
}

#[test]
fn a_long_or_deep_string_is_decoded_whole() {
    let deep = format!("{}\"x\\nK\"{}", "[".repeat(10_000), "]".repeat(10_000));
    let (decoded, _) = decoded_strings(&deep, Pairing::First).expect("the string holds an escape");
    assert!(decoded.contains("\"x K \""));
    let long = format!("\"{}K\"", "x\\n".repeat(1 << 20));
    let (decoded, _) = decoded_strings(&long, Pairing::First).expect("the string holds escapes");
    assert_eq!(decoded.len(), long.len());
    assert!(decoded.starts_with("\"x x x "));
    assert!(decoded.contains("x x K "));
}

#[test]
fn the_second_pairing_reads_the_first_quote_of_each_line_as_text() {
    let text = "say 12\" then \"x\\nK\" end\n\"a\\tB\"";
    // The second pairing reads the first quote of each line as text.
    let (first, _) = decoded_strings(text, Pairing::First).expect("a string holds a backslash");
    assert!(!first.contains("\"x K \""), "{first}");
    let (second, ranges) =
        decoded_strings(text, Pairing::Second).expect("a string holds a backslash");
    assert_eq!(second, "say 12\" then \"x K \" end\n\"a\\tB\"");
    assert_eq!(second.len(), text.len());
    assert_eq!(ranges.len(), 1);
}
