//! gitleaks 8.30.1's `stdin` reads its input in fragments: one read of up
//! to 100,000 bytes, extended by up to 25,000 bytes until a blank line,
//! and it matches each fragment alone. A match that crosses the end of a
//! fragment is in neither, so a long input with no blank line once hid a
//! token at a fixed byte. Board now sends a long input as overlapping
//! windows with a blank line after each, so every fragment ends between
//! windows and every match short enough to fit the overlap is whole in one
//! window. These tests place tokens at every byte region of long inputs
//! and show each one refused, with a plain twin written.

use std::time::Duration;

use board_model::Code;
use board_tree::LOCK_WAIT;

use super::{board, gitleaks, path, scanned, secret, shown};
use crate::gitleaks::Gitleaks;
use crate::put::{Expect, Referrers, Removing, Unmatched};

fn scan() -> (tempfile::TempDir, Gitleaks) {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        Duration::from_secs(30),
    );
    (state, scan)
}

/// Markdown of 79-byte lines with no blank line, `total` bytes long, with
/// `token` starting at byte `at`.
fn lines_with(token: &str, at: usize, total: usize) -> String {
    let line = format!("{}\n", "w".repeat(78));
    let mut text = line.repeat(total / line.len() + 1);
    text.truncate(total);
    text.replace_range(at..at + token.len(), token);
    text
}

/// One line of `x x x ...`, `total` bytes long, with `token` starting at
/// byte `at` of it.
fn long_line_with(token: &str, at: usize, total: usize) -> String {
    let mut text = "x ".repeat(total / 2);
    text.replace_range(at..at + token.len(), token);
    text
}

/// The offsets a sweep puts a token at: every 16th byte from `from` to
/// `to`, which spans where gitleaks 8.30.1 once cut its fragments.
fn offsets(from: usize, to: usize) -> impl Iterator<Item = usize> {
    (from..=to).step_by(16)
}

#[test]
fn a_scan_of_long_lines_of_adjacent_tokens_reports_every_token_and_a_plain_twin_reports_none() {
    let (_state, scan) = scan();
    // One line of tokens with a space between, so any byte where gitleaks
    // could cut a fragment falls in or beside a token, and the same tokens
    // as Markdown lines of three with no blank line.
    let tokens: Vec<String> = (0..3_600).map(|_| secret()).collect();
    for (shape, separator) in [("one line", " "), ("lines", "\n")] {
        let mut input = String::new();
        let mut starts: Vec<(u64, u64)> = Vec::new();
        let (mut line, mut line_start) = (1_u64, 0_usize);
        for (index, token) in tokens.iter().enumerate() {
            starts.push((line, u64::try_from(input.len() - line_start).unwrap()));
            input.push_str(token);
            if separator == "\n" && index % 3 == 2 {
                input.push('\n');
                (line, line_start) = (line + 1, input.len());
            } else {
                input.push(' ');
            }
        }
        input.push('\n');
        let found = scan.stdin(input.as_bytes()).unwrap();
        for (line, offset) in &starts {
            // gitleaks counts a column from 1 on a fragment's first line
            // and from 2 on every other.
            let reported = found.iter().any(|finding| {
                finding.line == *line
                    && (1..=2).contains(&finding.start_column.wrapping_sub(*offset))
            });
            assert!(
                reported,
                "{shape}: no finding at line {line}, byte {offset}"
            );
        }
        let plain = input.replace(&["gh", "p_"].concat(), "none");
        assert_eq!(scan.stdin(plain.as_bytes()), Ok(Vec::new()), "{shape}");
    }
}

#[test]
fn a_put_of_long_markdown_with_no_blank_line_is_refused_at_every_offset_and_a_plain_twin_is_written()
 {
    let scenario = board();
    let board = scanned(&scenario);
    for at in offsets(119_100, 119_260).chain(offsets(90_440, 90_600)) {
        let token = secret();
        let held = lines_with(&token, at, 140_000);
        let error =
            (board.put_file(&path("/notes/long.md"), Expect::Any, held.as_bytes())).unwrap_err();
        assert_eq!(error.code(), Code::PutCredential, "byte {at}: {error}");
        assert!(!shown(&error).contains(&token), "{}", shown(&error));
        assert!(!scenario.workdir().join("notes/long.md").exists());
    }
    let plain = lines_with("plain", 119_190, 140_000);
    (board.put_file(&path("/notes/long.md"), Expect::Any, plain.as_bytes())).unwrap();
}

#[test]
fn a_put_of_one_long_line_is_refused_at_every_offset_and_a_plain_twin_is_written() {
    let scenario = board();
    let board = scanned(&scenario);
    for at in offsets(90_440, 90_600).chain(offsets(119_100, 119_260)) {
        let token = secret();
        let held = format!("# H\n{}\n", long_line_with(&token, at, 140_000));
        let error =
            (board.put_file(&path("/notes/line.md"), Expect::Any, held.as_bytes())).unwrap_err();
        assert_eq!(error.code(), Code::PutCredential, "byte {at}: {error}");
        assert!(!shown(&error).contains(&token), "{}", shown(&error));
        assert!(!scenario.workdir().join("notes/line.md").exists());
    }
    let plain = format!("# H\n{}\n", long_line_with("plain", 90_500, 140_000));
    (board.put_file(&path("/notes/line.md"), Expect::Any, plain.as_bytes())).unwrap();
}

#[test]
fn a_removal_whose_long_message_holds_a_token_is_refused_at_every_offset_and_a_plain_twin_removes()
{
    let scenario = board();
    let board = scanned(&scenario);
    (board.put_file(&path("/notes/a.md"), Expect::Any, b"# A\n")).unwrap();
    let remove = |message: &str| {
        board.remove_waiting(
            &path("/notes/a.md"),
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::Check(None),
            Some(message),
            LOCK_WAIT,
        )
    };
    for at in offsets(90_440, 90_600).chain(offsets(119_100, 119_260)) {
        let token = secret();
        let error = remove(&long_line_with(&token, at, 140_000)).unwrap_err();
        assert_eq!(error.code(), Code::PutCredential, "byte {at}: {error}");
        assert!(!shown(&error).contains(&token), "{}", shown(&error));
        assert!(scenario.workdir().join("notes/a.md").exists());
    }
    remove(&long_line_with("plain", 90_500, 140_000)).unwrap();
    assert!(!scenario.workdir().join("notes/a.md").exists());
}

#[test]
fn redaction_of_a_long_value_cuts_its_token_at_every_offset_and_leaves_a_plain_twin_as_it_was() {
    let (_state, scan) = scan();
    for pad in offsets(90_440, 90_600).chain(offsets(119_100, 119_260)) {
        let token = secret();
        let mut texts = vec![format!("{} {token}", "w".repeat(pad))];
        assert!(scan.redact(&mut texts).unwrap(), "pad {pad}");
        assert!(!texts[0].contains(&token[4..]), "pad {pad}");
        assert!(texts[0].contains('*'), "pad {pad}");
    }
    let plain = format!("{} plain", "w".repeat(119_190));
    let mut texts = vec![plain.clone()];
    assert!(!scan.redact(&mut texts).unwrap());
    assert_eq!(texts, [plain]);
}

#[test]
fn an_input_whose_last_line_ends_with_a_key_word_is_clean_and_one_with_a_value_after_it_is_found() {
    let (_state, scan) = scan();
    for last in ["Token:", "password =", "api_key:", "secret,"] {
        let found = scan.stdin(format!("plain\n{last}").as_bytes());
        assert_eq!(found, Ok(Vec::new()), "{last}");
        let token = secret();
        let found = scan
            .stdin(format!("plain\n{last} {token}").as_bytes())
            .unwrap();
        assert!(!found.is_empty(), "{last}");
        assert!(
            found.iter().all(|finding| finding.line == 2),
            "{last}: {found:?}"
        );
    }
}

#[test]
fn a_removal_whose_message_ends_with_a_key_word_removes_and_its_twin_with_a_token_is_refused() {
    let scenario = board();
    let board = scanned(&scenario);
    (board.put_file(&path("/notes/plain.md"), Expect::Any, b"# Plain\n")).unwrap();
    let remove = |message: &str| {
        board.remove_waiting(
            &path("/notes/plain.md"),
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::Check(None),
            Some(message),
            LOCK_WAIT,
        )
    };
    let token = secret();
    let message = "remove the note about the api key:";
    let error = remove(&format!("{message} {token}")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(scenario.workdir().join("notes/plain.md").exists());
    remove(message).unwrap();
    assert!(!scenario.workdir().join("notes/plain.md").exists());
}
