//! What the decoded copy of a text holds, where each string lies in it,
//! and that it keeps the text's length and lines.

use super::{DECODE_LIMIT, Layers, decoded_layers, decoded_strings};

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
    let layers = decoded_layers(text).expect("a line holds a backslash");
    let copy = &layers.layers[0];
    assert_eq!(copy, "say 12\" then \"q\"x\" 12\" \"y K\" end\n\nAB");
    assert_eq!(copy.lines().count(), text.lines().count());
    assert_eq!(layers.layers.len(), 1, "no line is escaped twice");
    assert_eq!(decoded_layers("no escape\nanywhere"), None);
}

#[test]
fn the_first_layer_decodes_a_line_whose_decode_changes_nothing() {
    let layers = decoded_layers("a \\q b\nplain").unwrap();
    assert_eq!(
        layers,
        Layers {
            layers: vec!["a \\q b\n".to_owned()],
            unsettled: Vec::new(),
        }
    );
}

#[test]
fn each_later_layer_holds_only_the_lines_the_decode_before_it_changed() {
    // A literal `\n` written into a JSON string, a doubled `\t` and a
    // line escaped once.
    let text = "x\\\\nK\nkept\ny\\\\\\\\tK\nz\\nK";
    let layers = decoded_layers(text).unwrap();
    assert_eq!(
        layers.layers,
        ["x\\nK\n\ny\\\\tK\nz K", "x K\n\ny\\tK\n", "\n\ny K\n",]
    );
    assert_eq!(layers.unsettled, Vec::<usize>::new());
    for layer in &layers.layers {
        assert_eq!(layer.split('\n').count(), text.split('\n').count());
    }
}

#[test]
fn a_line_escaped_past_the_limit_is_unsettled_and_one_inside_it_is_not() {
    let backslashes = |count: usize| "\\".repeat(count);
    let deep = format!("keep\nx{}nK\nx{}nK", backslashes(16), backslashes(8));
    let layers = decoded_layers(&deep).unwrap();
    assert_eq!(layers.unsettled, [1]);
    assert_eq!(layers.layers.len(), DECODE_LIMIT);
    assert_eq!(layers.layers[3], "\nx\\nK\nx K");
    let other = format!("x{}q", backslashes(32));
    assert_eq!(decoded_layers(&other).unwrap().unsettled, [0]);
    let settled = format!("x{}q", backslashes(16));
    assert_eq!(
        decoded_layers(&settled).unwrap().unsettled,
        Vec::<usize>::new()
    );
}

#[test]
fn a_line_is_unsettled_from_sixteen_backslashes_before_an_escape_and_seventeen_before_a_character_that_starts_none()
 {
    let unsettled = |run: usize, after: &str| {
        let line = format!("x{}{after}", "\\".repeat(run));
        !decoded_layers(&line).unwrap().unsettled.is_empty()
    };
    for letter in ["n", "t", "r", "b", "f", "\"", "/", "u0041"] {
        assert!((1..16).all(|run| !unsettled(run, letter)), "{letter}");
        assert!(unsettled(16, letter), "{letter}");
    }
    for other in ["q", "x", " ", ""] {
        assert!((1..17).all(|run| !unsettled(run, other)), "{other:?}");
        assert!(unsettled(17, other), "{other:?}");
    }
}
