//! How a pattern file is read, how its matches are numbered, and which lines
//! of a Markdown file lie in a fenced code block.

use board_plugin::shape::Open;
use regex::RegexBuilder;
use serde_json::json;

use super::*;
use crate::records::{Pattern, Quote};

#[test]
fn a_parser_message_never_reaches_a_match_only_error_and_a_shown_one_quotes_the_line() {
    let rule = |quote: Quote| Pattern {
        file: "/private/names.txt".to_owned(),
        quote: Open::Known(quote),
        except: None,
    };
    for line in [
        "(?P=acmename)",
        "acme\\q",
        "(?P<1acme>x)",
        "a{99999999999}",
        "(?=acme)",
        "[acme",
    ] {
        let source = format!("ok\n{line}\n").into_bytes();
        let hidden = expressions("/controls/names", &rule(Quote::MatchOnly), &source).unwrap_err();
        assert_eq!(hidden.code, "rules::pattern::invalid", "{line}");
        assert!(!hidden.message.contains("acme"), "{}", hidden.message);
        assert!(!hidden.message.contains(line), "{}", hidden.message);
        assert!(
            hidden.message.starts_with("line 2 of /private/names.txt"),
            "{}",
            hidden.message
        );
        assert_eq!(hidden.fields["line"], json!(2));
        let shown = expressions("/controls/names", &rule(Quote::Pattern), &source).unwrap_err();
        assert!(
            shown.message.contains(&format!("{line:?}")),
            "{}",
            shown.message
        );
    }
    let source = b"(?P<acmename>acme)\n\n".to_vec();
    let admitted = expressions("/controls/names", &rule(Quote::MatchOnly), &source).unwrap();
    assert_eq!(admitted.len(), 1);
}

#[test]
fn a_match_names_the_line_it_starts_on_and_a_match_of_no_characters_is_no_finding() {
    let expressions = vec![compiled("b+"), compiled("^"), compiled("a$")];
    let (found, total) = matches(&expressions, false, "a\nbb\nxa");
    assert_eq!(total, 3);
    let quoted: Vec<(&str, usize)> = (found.iter())
        .map(|finding| (finding.text.as_str(), finding.line))
        .collect();
    assert_eq!(quoted, [("a", 1), ("bb", 2), ("a", 3)]);
}

fn compiled(line: &str) -> (String, regex::Regex) {
    (
        line.to_owned(),
        RegexBuilder::new(line).multi_line(true).build().unwrap(),
    )
}

#[test]
fn numbering_the_lines_of_many_matches_scans_each_byte_once_per_expression_and_keeps_only_the_shown()
 {
    // 4,000 lines of 50 `x` give 200,000 matches of `x`.
    let text = format!("{}\n", "x".repeat(50)).repeat(4_000);
    let expressions = vec![compiled("x"), compiled("^x")];
    let (hits, scanned) = hits(&expressions, &text);
    assert_eq!(hits.len(), 204_000);
    assert!(
        scanned <= text.len() * expressions.len(),
        "scanned {scanned} bytes"
    );
    let last = hits.iter().map(|hit| hit.line).max();
    assert_eq!(last, Some(4_000));
    let (found, total) = matches(&expressions, false, &text);
    assert_eq!(total, 204_000);
    assert_eq!(found.len(), SHOWN);
    assert!(found.iter().all(|finding| finding.line == 1));
    // A part with fewer matches than are shown keeps them all.
    let (found, total) = matches(&expressions, false, "x\ny");
    assert_eq!((found.len(), total), (2, 2));
}

#[test]
fn a_pattern_match_is_numbered_by_the_same_line_breaks_a_judged_part_is_split_at() {
    let text = "a\r\nb\rc\u{2028}d\n\nx";
    let expressions = vec![compiled("x"), compiled("d")];
    let (found, _) = matches(&expressions, false, text);
    let numbered: Vec<(&str, usize)> = (found.iter())
        .map(|finding| (finding.text.as_str(), finding.line))
        .collect();
    assert_eq!(numbered, [("d", 4), ("x", 6)]);
    assert_eq!(lines(text), ["a", "b", "c", "d", "", "x"]);
    assert_eq!(lines("a\n"), ["a"]);
    assert_eq!(lines(""), Vec::<&str>::new());
}

#[test]
fn a_match_names_its_expression_only_when_shown() {
    let expressions = vec![compiled(r"\w+\.rs:\d+")];
    let (hidden, _) = matches(&expressions, false, "see main.rs:273");
    assert_eq!(hidden[0].text, "main.rs:273");
    assert_eq!(hidden[0].pattern, None);
    let (shown, _) = matches(&expressions, true, "see main.rs:273");
    assert_eq!(shown[0].pattern.as_deref(), Some(r"\w+\.rs:\d+"));
}

/// The lines of `text` that a match can still reach once fences are
/// skipped, each with its number.
fn kept(text: &str) -> Vec<(usize, String)> {
    let expressions = vec![compiled(r"[^\s][^\r\n]*")];
    let (found, _) = matches(&expressions, false, &unfenced(text));
    (found.into_iter())
        .map(|finding| (finding.line, finding.text))
        .collect()
}

#[test]
fn a_line_inside_a_backtick_or_tilde_fence_is_skipped_and_the_lines_after_keep_their_numbers() {
    let text = "a\n```text\nb\n```\nc\n~~~~\nd\n```\ne\n~~~~\nf\n";
    assert_eq!(
        kept(text),
        [
            (1, "a".to_owned()),
            (5, "c".to_owned()),
            (11, "f".to_owned())
        ]
    );
}

#[test]
fn a_line_outside_any_fence_is_kept_whole() {
    let text = "a `b` c\n``not a fence``\n````x`y\n    ```\n";
    assert_eq!(
        kept(text),
        [
            (1, "a `b` c".to_owned()),
            (2, "``not a fence``".to_owned()),
            (3, "````x`y".to_owned()),
            (4, "```".to_owned()),
        ]
    );
}

#[test]
fn a_fence_closes_only_on_its_own_character_at_least_as_long_with_nothing_after() {
    let text = "````\n```\n~~~~\n```` x\n   ````  \nafter\n";
    assert_eq!(kept(text), [(6, "after".to_owned())]);
}

#[test]
fn a_fence_left_open_skips_the_rest_of_the_file() {
    let text = "a\r\n```\r\nb\r\nc\r\n";
    assert_eq!(kept(text), [(1, "a".to_owned())]);
}

#[test]
fn a_file_with_a_nul_byte_in_its_first_8_kb_is_binary_and_one_with_it_later_is_not() {
    assert!(is_binary(b"abc\0def"));
    assert!(!is_binary(b"abc def"));
    let late = [vec![b'a'; 8192], vec![0]].concat();
    assert!(!is_binary(&late));
    let early = [vec![b'a'; 8191], vec![0]].concat();
    assert!(is_binary(&early));
}
