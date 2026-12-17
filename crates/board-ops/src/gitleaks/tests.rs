//! The version check, the check token and the windows a long input is
//! sent in.

use super::canary::{ALPHABET, EVEN, fresh};
use super::windows::{FIXED, Layout, OVERLAP, WINDOW, windows};
use super::{Checked, LEAD, OLDEST, Reported, version};

#[test]
fn a_version_reads_with_or_without_its_v_and_orders_by_number() {
    assert_eq!(version("8.30.1"), Some((8, 30, 1)));
    assert_eq!(version("v8.19.0\n"), Some((8, 19, 0)));
    assert!(version("8.18.4") < Some(OLDEST));
    assert!(version("8.26.1") < Some(OLDEST));
    assert!(version("8.27.0") >= Some(OLDEST));
    assert_eq!(version("dev"), None);
}

fn finding(line: u64) -> Reported {
    Reported {
        rule: "github-pat".to_owned(),
        commit: None,
        file: String::new(),
        line,
        end_line: line,
        start_column: 0,
        end_column: 0,
    }
}

/// The check token, the last line of what gitleaks reads.
fn token(checked: &Checked) -> String {
    let text = String::from_utf8(checked.bytes().to_vec()).unwrap();
    text.lines().last().unwrap().to_owned()
}

#[test]
fn a_checked_input_sits_between_the_lead_and_a_fresh_token_on_a_line_of_its_own() {
    for (input, line) in [(&b"one\ntwo\n"[..], 6), (b"one\ntwo", 6), (b"", 4)] {
        let checked = Checked::new(input).unwrap();
        let bytes = checked.bytes();
        assert!(bytes.starts_with(LEAD.as_bytes()));
        assert!(bytes[LEAD.len()..].starts_with(input));
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert_eq!(text.lines().count(), line, "{input:?}");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[line - 3..line - 1],
            ["", FIXED.trim_end()],
            "{input:?}"
        );
        let token = token(&checked);
        assert_eq!(token.len(), 40);
        assert_eq!(&token[..4], ["gh", "p_"].concat());
        assert!(token[4..].bytes().all(|byte| byte.is_ascii_alphanumeric()));
        assert_ne!(token, self::token(&Checked::new(input).unwrap()));
    }
}

/// The lines of `tokens`, one on each line, that the trusted gitleaks
/// reports, from 1.
fn reported(tokens: &[String]) -> std::collections::BTreeSet<u64> {
    let cache = tempfile::tempdir().unwrap();
    let gitleaks = super::Gitleaks::new(
        super::TRUSTED.to_owned(),
        Vec::new(),
        cache.path().to_owned(),
        super::Gitleaks::DEADLINE,
    );
    let found = gitleaks.stdin(tokens.join("\n").as_bytes()).unwrap();
    found.into_iter().map(|finding| finding.line).collect()
}

/// Made-up tokens of the check token's shape, each marked with whether the
/// pinned gitleaks reports it.
#[test]
fn the_pinned_gitleaks_reports_the_expected_made_up_check_tokens() {
    let start = "Q7wE9rT2yU4iO6p";
    let end = "A8sD1fG3hJ5kZ0zX";
    let tokens = [
        (format!("{start}false{end}"), false),
        (format!("{start}FaLsE{end}"), false),
        (format!("{start}{end}xnull"), false),
        (format!("{start}{end}xNULL"), false),
        (format!("{start}fa1se{end}"), true),
        (format!("{start}{end}xnu11"), true),
        (format!("{start}null{end}x"), true),
        (format!("true{start}{end}x"), true),
    ];
    let lines: Vec<String> = (tokens.iter())
        .map(|(random, _)| {
            assert_eq!(random.len(), 36);
            ["gh", "p_", random].concat()
        })
        .collect();
    let expected = (1..)
        .zip(&tokens)
        .filter(|(_, (_, kept))| *kept)
        .map(|(line, _)| line)
        .collect();
    assert_eq!(reported(&lines), expected);
}

#[test]
fn a_check_token_draws_evenly_from_every_letter_and_digit_but_l_in_either_case() {
    let expected: Vec<u8> = (b'A'..=b'Z')
        .chain(b'a'..=b'z')
        .chain(b'0'..=b'9')
        .filter(|byte| !byte.eq_ignore_ascii_case(&b'l'))
        .collect();
    assert_eq!(ALPHABET[..], expected[..]);
    // The bytes below EVEN stand for each character equally often, and no
    // further whole round of them fits in a byte.
    assert_eq!(EVEN % ALPHABET.len(), 0);
    assert!(EVEN <= 256 && EVEN + ALPHABET.len() > 256, "{EVEN}");
}

#[test]
fn gitleaks_reports_every_one_of_two_thousand_drawn_check_tokens() {
    let tokens: Vec<String> = (0..2_000).map(|_| fresh().unwrap()).collect();
    for token in &tokens {
        assert!(
            token[4..].bytes().all(|byte| ALPHABET.contains(&byte)),
            "{token}"
        );
    }
    assert_eq!(reported(&tokens), (1..=2_000).collect());
}

#[test]
fn findings_drop_the_token_and_number_lines_after_the_lead_and_a_report_without_it_is_none() {
    let checked = Checked::new(b"one\ntwo\n").unwrap();
    let found = checked.found(vec![finding(3), finding(6)]).unwrap();
    assert_eq!(found, [finding(2)]);
    assert_eq!(checked.found(vec![finding(6)]), Some(Vec::new()));
    assert_eq!(checked.found(vec![finding(3)]), None);
    assert_eq!(checked.found(Vec::new()), None);
}

/// 200,000 bytes of input: short lines, then one line of 120,000 bytes,
/// then short lines again, so windows fall both at line starts and inside
/// a line.
fn long_input() -> Vec<u8> {
    let mut input = "short line of text\n".repeat(2_000);
    input.push_str(&"x ".repeat(60_000));
    input.push('\n');
    while input.len() < 200_000 {
        input.push_str("another short line\n");
    }
    input.into_bytes()
}

#[test]
fn a_short_input_is_one_window_and_a_long_one_is_windows_that_overlap_and_each_fit_well_under_a_fragment()
 {
    assert_eq!(windows(b""), vec![std::ops::Range { start: 0, end: 0 }]);
    let short = vec![b'x'; WINDOW];
    let whole = std::ops::Range {
        start: 0,
        end: WINDOW,
    };
    assert_eq!(windows(&short), vec![whole]);
    let input = long_input();
    let cut = windows(&input);
    assert!(cut.len() > 10, "{}", cut.len());
    assert_eq!(cut[0].start, 0);
    assert_eq!(cut.last().unwrap().end, input.len());
    for pair in cut.windows(2) {
        assert!(pair[0].end - pair[0].start <= WINDOW, "{pair:?}");
        assert!(pair[1].start > pair[0].start, "{pair:?}");
        assert!(pair[0].end >= pair[1].start + OVERLAP, "{pair:?}");
    }
    // Where lines are short, each window starts and ends at a line start.
    let at_line_start = |at: usize| at == 0 || input[at - 1] == b'\n';
    assert!(at_line_start(cut[1].start) && at_line_start(cut[0].end));
    // gitleaks reads at most 25,000 bytes past a read for a blank line, so
    // one must come well within that of every byte.
    let checked = Checked::new(&input).unwrap();
    let text = String::from_utf8(checked.bytes().to_vec()).unwrap();
    let longest = text.split("\n\n").map(str::len).max().unwrap();
    assert!(longest <= WINDOW + FIXED.len() + 2, "{longest}");
}

#[test]
fn a_window_never_cuts_a_character_in_two() {
    let input = "é".repeat(WINDOW);
    for window in windows(input.as_bytes()) {
        assert!(input.is_char_boundary(window.start) && input.is_char_boundary(window.end));
    }
}

fn spanning(line: u64, end_line: u64, start_column: u64, end_column: u64) -> Reported {
    Reported {
        end_line,
        start_column,
        end_column,
        ..finding(line)
    }
}

#[test]
fn a_finding_in_a_window_is_numbered_at_its_input_line_and_column_and_one_across_windows_covers_whole_lines()
 {
    // One line of 100,000 bytes after a short first line.
    let input = format!("first\n{}\n", "y".repeat(100_000));
    let cut = windows(input.as_bytes());
    let layout = Layout::new(LEAD, input.as_bytes());
    // Window 0 takes stream lines 2 and 3, then a blank line and FIXED;
    // window 1 starts inside input line 2, on stream line 6.
    assert_eq!(
        layout.number(spanning(3, 3, 12, 51)),
        spanning(2, 2, 12, 51)
    );
    let shift = u64::try_from(cut[1].start - "first\n".len()).unwrap();
    assert_eq!(
        layout.number(spanning(6, 6, 12, 51)),
        spanning(2, 2, 12 + shift, 51 + shift)
    );
    // From window 0 into the blank line and FIXED after it, or into window
    // 1: whole lines.
    assert_eq!(layout.number(spanning(3, 5, 12, 3)), spanning(2, 2, 12, 0));
    assert_eq!(layout.number(spanning(2, 6, 1, 9)), spanning(1, 2, 0, 0));
    assert_eq!(layout.number(spanning(1, 1, 1, 5)), spanning(0, 0, 1, 5));
}

#[test]
fn windows_of_bytes_that_are_all_continuation_bytes_move_forward_and_cover_them_and_utf8_text_is_cut_at_characters()
 {
    // No caller sends bytes that are not UTF-8 today, but `Gitleaks::stdin`
    // takes any bytes, so a run of continuation bytes must not stop the
    // windows or push one past the input.
    let input = vec![0x80_u8; 3 * WINDOW];
    let ranges = windows(&input);
    assert_eq!(ranges.first().map(|range| range.start), Some(0));
    assert_eq!(ranges.last().map(|range| range.end), Some(input.len()));
    for pair in ranges.windows(2) {
        assert!(pair[1].start > pair[0].start, "{ranges:?}");
        assert!(pair[0].end - pair[1].start >= OVERLAP, "{ranges:?}");
    }
    let text = "é".repeat(2 * WINDOW);
    for range in windows(text.as_bytes()) {
        assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
    }
}

#[test]
fn a_blank_or_whitespace_line_is_sent_as_a_backtick_line_so_only_boards_own_blank_lines_end_a_fragment_and_lines_keep_their_numbers()
 {
    let input = b"\none\n\ntwo\n  \t\nthree\r\n\r\nfour\n   ";
    let layout = Layout::new(LEAD, input);
    let sent = String::from_utf8(layout.bytes.clone()).unwrap();
    let body = sent.strip_prefix(LEAD).unwrap();
    assert_eq!(
        body,
        format!("`\none\n`\ntwo\n`\nthree\r\n`\nfour\n`\n\n{FIXED}")
    );
    // The only blank line left is the one after the window.
    assert_eq!(sent.matches("\n\n").count(), 1, "{sent:?}");
    // A finding on `four`, line 8 of the input, is numbered back to it.
    assert_eq!(layout.number(finding(9)).line, 8);
    // An input with no blank line is sent as it is.
    let plain = Layout::new(LEAD, b"one\ntwo\n");
    assert_eq!(
        plain.bytes,
        format!("{LEAD}one\ntwo\n\n{FIXED}").into_bytes()
    );
}

/// The shortest of five `stdin` scans of a short input by `program`, each
/// of which must succeed, with one [`super::Gitleaks`] value and a fresh
/// cache folder, as one run of Board scans. The shortest, so a loaded
/// machine slowing some scans cannot fail the check, while a build whose
/// every scan starts slowly still does.
fn fastest_scan(program: &str) -> std::time::Duration {
    let cache = tempfile::tempdir().unwrap();
    let gitleaks = super::Gitleaks::new(
        program.to_owned(),
        Vec::new(),
        cache.path().to_owned(),
        super::Gitleaks::DEADLINE,
    );
    let times: Vec<std::time::Duration> = (0..5)
        .map(|_| {
            let started = std::time::Instant::now();
            let found = gitleaks.stdin(b"hello world\n");
            assert_eq!(found, Ok(Vec::new()), "{program}");
            started.elapsed()
        })
        .collect();
    times.into_iter().min().unwrap()
}

/// How long a scan of a short input may take: Homebrew's gitleaks, built
/// with Go's own regexp, takes 20 to 60 ms, and the release archive's,
/// built with RE2 compiled to WebAssembly, 0.3 to 1 s.
const SHORT_SCAN: std::time::Duration = std::time::Duration::from_millis(100);

#[test]
fn the_trusted_gitleaks_scans_a_short_input_in_a_tenth_of_a_second() {
    assert!(
        std::path::Path::new(super::TRUSTED).is_file(),
        "no gitleaks is installed at {}; on CI, run bin/install-gitleaks first",
        super::TRUSTED
    );
    let fastest = fastest_scan(super::TRUSTED);
    assert!(fastest < SHORT_SCAN, "{fastest:?}");
}

#[test]
fn a_gitleaks_that_waits_three_tenths_of_a_second_fails_the_short_scan_check() {
    let fake = board_scenario::Scenario::new();
    // It answers as gitleaks does, with the check token on the input's last
    // line, after waiting.
    let script = concat!(
        "#!/bin/sh\n",
        "sleep 0.3\n",
        "case \"$1\" in version) echo 8.30.1; exit 0 ;; esac\n",
        "input=$(cat)\n",
        "while [ $# -gt 0 ]; do [ \"$1\" = --report-path ] && report=\"$2\"; shift; done\n",
        "line=$(printf '%s\\n' \"$input\" | wc -l | tr -d ' ')\n",
        "printf '[{\"RuleID\": \"github-pat\", \"File\": \"\", \"StartLine\": %s}]' \"$line\" > \"$report\"\n",
        "exit 3\n",
    );
    fake.write("gitleaks", board_scenario::Item::Executable(script));
    let program = fake
        .workdir()
        .join("gitleaks")
        .to_string_lossy()
        .into_owned();
    let fastest = fastest_scan(&program);
    assert!(fastest >= SHORT_SCAN, "{fastest:?}");
}

#[test]
fn an_escaped_newline_tab_or_return_is_spaced_in_place_and_an_escaped_backslash_is_read_as_one_escape()
 {
    let text = r#""x\nAKIA" "y\tB" "z\rC" "w\\nD" "é\n""#;
    let spaced = super::spaced_escapes(text).expect("the text holds escapes");
    assert_eq!(spaced, r#""x  AKIA" "y  B" "z  C" "w  nD" "é  ""#);
    assert_eq!(spaced.len(), text.len());
    assert_eq!(super::spaced_escapes(r#""plain""#), None);
}

#[test]
fn every_json_string_escape_is_spaced_to_its_own_length() {
    let text = r#""a\bK" "b\fK" "c\"K" "d\\K" "e\/K" "f\u0001K" "g\u00e9K""#;
    let spaced = super::spaced_escapes(text).expect("the text holds escapes");
    assert_eq!(
        spaced,
        r#""a  K" "b  K" "c  K" "d  K" "e  K" "f      K" "g      K""#
    );
    assert_eq!(spaced.len(), text.len());
    // A backslash before a character that is no escape stays.
    assert_eq!(super::spaced_escapes(r#""x\qK" "\u12K""#), None);
}

#[test]
fn every_rust_debug_escape_a_refusal_writes_is_spaced_to_its_own_length() {
    // A refusal writes a control character in a name, and a pointer that
    // needs escaping, in Rust's debug form: NUL as `\0` and others as
    // `\u{...}` with one to six hex digits.
    let text = r#"`\0AKIA` "/\0K" `a\u{7}K` `b\u{1b}K` `c\u{85}K` `d\u{10ffff}K` `e\u{FEFF}K`"#;
    let spaced = super::spaced_escapes(text).expect("the text holds escapes");
    assert_eq!(
        spaced,
        r#"`  AKIA` "/  K" `a     K` `b      K` `c      K` `d          K` `e        K`"#
    );
    assert_eq!(spaced.len(), text.len());
    // An escaped backslash before `0` or `u{` is one escape, and a `\u{`
    // with no hex digit, more than six or no closing brace is no escape.
    assert_eq!(
        super::spaced_escapes(r"`\\0K` `\\u{7}K`").as_deref(),
        Some(r"`  0K` `  u{7}K`")
    );
    assert_eq!(
        super::spaced_escapes(r"`\u{}K` `\u{1234567}K` `\u{12K` `\u{xy}K`"),
        None
    );
}

#[test]
fn u_escapes_behind_escaped_backslashes_are_halved_wherever_they_sit_and_map_back_to_their_bytes() {
    // Four backslashes before each `u`, as a refusal quotes a value that
    // holds `\\u` escapes, and two, as JSON holds one.
    let text = r#"at /a: "\\\\u0067\\\\u0068" and "\\u0041é" "\\\u0042" "\u0043" "gh\\u0070_Zx""#;
    let halved = super::halved_escapes(text).expect("the text holds doubled escapes");
    assert_eq!(
        halved.text,
        r#"at /a: "\u0067\u0068" and "\u0041é" "\\\u0042" "\u0043" "gh\u0070_Zx""#
    );
    // A span in the copy maps to the bytes it came from, each escape whole.
    let copy = |part: &str| {
        let at = halved.text.find(part).unwrap();
        (at, at + part.len())
    };
    let source = |part: &str| {
        let at = text.find(part).unwrap();
        (at, at + part.len())
    };
    assert_eq!(
        halved.source(copy(r"\u0067\u0068")),
        source(r"\\\\u0067\\\\u0068")
    );
    assert_eq!(halved.source(copy(r"068")), source(r"\\\\u0068"));
    assert_eq!(halved.source(copy(r"gh\u0070_Zx")), source(r"gh\\u0070_Zx"));
    assert_eq!(halved.source(copy(r"_Zx")), source(r"_Zx"));
    assert_eq!(halved.source(copy("é")), source("é"));
    // An odd run of backslashes or a single escape is left to the plain scan.
    assert!(super::halved_escapes(r#""\\\u0042" "\u0043" "\\uZZ""#).is_none());
}

#[test]
fn a_json_pointers_escapes_are_decoded_in_their_run_and_padded_in_place() {
    let text = "at \"/https:~1~1h.example~1a~0b\": x, `/c~1d` and /plain é ~2";
    let (decoded, runs) = super::decoded_pointers(text).expect("the text holds escapes");
    assert_eq!(
        decoded,
        "at \"/https://h.example/a~b    \": x, `/c/d ` and /plain é ~2"
    );
    assert_eq!(decoded.len(), text.len());
    assert_eq!(runs, [(4, 30), (37, 42)]);
    assert_eq!(super::decoded_pointers("/plain ~2 and ~"), None);
}
