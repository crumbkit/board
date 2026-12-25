//! `plans.decide` writes each decision as a Markdown file whose header holds
//! `decision` and `why` as literal blocks. These tests prove that Board reads
//! back every text unchanged, and that the readers that select decisions by
//! type find a Markdown decision beside a JSON one. They do not prove how
//! GitHub shows the file.

use super::*;

/// Texts a literal block holds as they are, and texts it cannot return
/// unchanged, which fall back to one JSON line.
fn texts() -> Vec<String> {
    let mut texts: Vec<String> = [
        "---\nafter a line that would close the header",
        "say \"hi\" and 'bye'",
        "key: value",
        "one\ntwo\n\nfour",
        "a `tick` in it",
        "#hash first",
        "- a dash first",
        "| a bar first",
        " a leading space",
        "\ta leading tab",
        "a trailing line break\n",
        "a tab\tinside",
        "a carriage\r\nreturn",
        "Ünïcødé — ✓ 😀",
        "a line separator \u{2028} inside",
        "a control \u{7} inside",
        "a delete \u{7f} inside",
        "a next line \u{85} inside",
        "a paragraph separator \u{2029} inside",
        "a byte order mark \u{feff} inside",
        "a noncharacter \u{fffe} inside",
        "\nthen a plain line",
        "\n an indented line after a line break",
        "\n\n\tan indented line after two line breaks",
        "a last line of spaces\n  ",
        "trailing spaces  \nthen a line",
        "\n   \na line of spaces before the first text",
    ]
    .map(str::to_owned)
    .to_vec();
    texts.push("x".repeat(2_000));
    texts
}

/// The path `plans decide` returns for a decision that says `said` because
/// of `why`, given on standard input.
fn decided(board: &Fixture, said: &str, why: &str) -> String {
    let input = json!({"decision": said, "why": why, "refs": ["/projects/a"], "person": "pat"});
    let written = board.run_with(&["--json", "plans", "decide"], &input.to_string());
    assert_eq!(written.code, 0, "{said:?}: {}", text(&written.stdout));
    let report = json(&written);
    report["data"]["output"]["path"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn every_decision_and_why_reads_back_unchanged_and_check_reports_nothing() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    for text in texts() {
        let path = decided(&board, &text, &text);
        assert!(is_markdown(&path), "{path}");
        let record = &board.json(&["get", &path])["data"][0]["record"];
        assert_eq!(record["decision"], json!(text), "{text:?}");
        assert_eq!(record["why"], json!(text), "{text:?}");
        assert_eq!(board.checked(&path), codes(&[(&path, None)]), "{text:?}");
    }
}

#[test]
fn the_readers_of_decisions_find_a_markdown_decision_beside_a_json_one() {
    let board = board();
    board.write("projects/a.md", "# A\n").write(
        "decisions/old.json",
        &decision(&json!({"why": " ", "refs": ["/projects/a.md"]})),
    );
    let new = decided(&board, "Do it again.", " ");
    assert!(is_markdown(&new), "{new}");
    let mut both = ["/decisions/old".to_owned(), new];
    both.sort_unstable();
    let lint = board.call("plans.decisions-without-why", &[]);
    let mut linted: Vec<&str> = (lint["findings"].as_array().unwrap().iter())
        .map(|finding| finding["path"].as_str().unwrap())
        .collect();
    linted.sort_unstable();
    assert_eq!(linted, both, "{lint}");
    let search = board.json(&["search", "type:decision"]);
    let mut found: Vec<&str> = (search["data"]["results"].as_array().unwrap().iter())
        .map(|result| result["path"].as_str().unwrap())
        .collect();
    found.sort_unstable();
    assert_eq!(found, both, "{search}");
    let refs = board.json(&["refs", "/projects/a.md"]);
    let mut to: Vec<&str> = (refs["data"][0]["to"].as_array().unwrap().iter())
        .map(|found| found["logical"].as_str().unwrap())
        .collect();
    to.sort_unstable();
    assert_eq!(to, both, "{refs}");
}
