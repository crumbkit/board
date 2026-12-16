//! The shapes gitleaks finds in raw bytes, which put refuses because it
//! sends every write to gitleaks: encoded tokens, AWS key ids with a
//! letters-only tail, a prefix straight after a letter, a Slack webhook
//! URL, generic keys, the escapes and prefixed hex tails the fourth review
//! found the prefilter missing, and the same shapes in a new path and in a
//! commit message. Each is made for this run, so no secret is written in a
//! test file.

use board_model::Code;
use board_scenario::credentials::{
    HEX, LETTERS, LOWER, drawn, generic_key, github, short_key, upper_escaped,
};

use super::{board, flagged, gitleaks, path, scanned, shown};
use crate::gitleaks::Gitleaks;
use crate::put::Expect;

/// The first value `draw` makes that gitleaks flags: its generic rule skips
/// a draw whose entropy is low, so a fixed draw would make the test flaky.
fn entropic(draw: impl Fn() -> String) -> String {
    (0..20)
        .map(|_| draw())
        .find(|value| flagged(&format!("v: {value}")))
        .expect("gitleaks flags one of twenty draws")
}

/// Each shape of the shared table, and the generic keys, whose draws are
/// kept only when gitleaks flags them.
fn shapes() -> Vec<(&'static str, String)> {
    board_scenario::credentials::shapes()
        .into_iter()
        .chain([
            (
                "a generic key with 40 hex digits",
                entropic(|| format!("api_key = {}", drawn(HEX, 40))),
            ),
            (
                "a generic key with 64 hex digits",
                entropic(|| format!("secret: {}", drawn(HEX, 64))),
            ),
        ])
        .collect()
}

#[test]
fn gitleaks_flags_every_shape_and_none_of_their_plain_twins() {
    for (shape, line) in shapes() {
        assert!(flagged(&format!("v: {line}")), "{shape}: {line}");
    }
    assert!(!flagged(
        "v: a%20b and caf\\u00e9 and fieldName2026RenamedV2Key"
    ));
}

#[test]
fn a_put_of_each_shape_is_refused_and_a_put_of_its_plain_twin_is_written() {
    let scenario = board();
    let board = scanned(&scenario);
    for (shape, line) in shapes() {
        let text = format!("# Note\n\nv: {line}\n");
        let error = (board.put_file(&path("/notes/shape.md"), Expect::Any, text.as_bytes()))
            .expect_err(shape);
        assert_eq!(error.code(), Code::PutCredential, "{shape}: {error}");
        assert!(!shown(&error).contains(&line), "{shape}: {error}");
    }
    assert!(!scenario.workdir().join("notes/shape.md").exists());
    let plain = "# Note\n\nv: a%20b and caf\\u00e9\n";
    board
        .put_file(&path("/notes/shape.md"), Expect::Any, plain.as_bytes())
        .unwrap();
}

#[test]
fn a_new_path_and_a_commit_message_holding_a_missed_shape_are_refused_and_plain_ones_written() {
    let scenario = board();
    let board = scanned(&scenario);
    let token = upper_escaped(&github());
    let at = format!("/notes/p/{token}.md");
    let error = (board.put_file(&path(&at), Expect::Any, b"# Note\n")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!shown(&error).contains(&token), "{}", shown(&error));
    assert!(!flagged(&shown(&error)), "{}", shown(&error));
    let mut bulk = scanned(&scenario);
    let reason = format!("api_token = \"{}\"", generic_key(26, LOWER));
    bulk.mark_bulk(crate::Bulk::new(&reason).unwrap());
    let error = (bulk.put_file(&path("/notes/b.md"), Expect::Any, b"# Note\n")).unwrap_err();
    assert_eq!(error.code(), Code::PutCredential, "{error}");
    assert!(!flagged(&shown(&error)), "{}", shown(&error));
    assert!(!scenario.workdir().join("notes").exists());
    board
        .put_file(&path("/notes/p/plain-name.md"), Expect::Any, b"# Note\n")
        .unwrap();
    let mut plain = scanned(&scenario);
    plain.mark_bulk(crate::Bulk::new("U+0041 is the letter A").unwrap());
    plain
        .put_file(&path("/notes/b.md"), Expect::Any, b"# Note\n")
        .unwrap();
}

/// Each random credential the shared table and these tests draw, as the
/// lines of one entry of a scanned input: every shape of the shared table,
/// the alternating generic key, the short key, and the generic key a blank
/// line parts from its key word.
fn draws() -> Vec<(String, Vec<String>)> {
    let mut drawn: Vec<(String, Vec<String>)> = (board_scenario::credentials::shapes().into_iter())
        .map(|(shape, line)| (shape.to_owned(), vec![format!("v: {line}")]))
        .collect();
    drawn.push((
        "a generic key that alternates letters and digits".to_owned(),
        vec![format!("api_token = \"{}\"", generic_key(26, LOWER))],
    ));
    drawn.push((
        "a short key".to_owned(),
        vec![format!("v: {}", short_key())],
    ));
    drawn.push((
        "a generic key a blank line parts from its key word".to_owned(),
        vec![
            "plain".to_owned(),
            "api_key:".to_owned(),
            String::new(),
            generic_key(36, LETTERS),
        ],
    ));
    drawn
}

/// Gitleaks 8.30.1, scanning through the path put uses, reports every one
/// of 2,000 draws of each random credential the tests use, in batches of
/// 500 entries. A draw gitleaks skips, for a low entropy, a stopword, an
/// allowlist or base64 it will not decode, would make a test that expects
/// a refusal fail at random.
#[test]
fn gitleaks_reports_every_one_of_two_thousand_draws_of_each_random_credential() {
    let state = tempfile::tempdir().unwrap();
    let scan = Gitleaks::new(
        gitleaks(),
        Vec::new(),
        state.path().to_path_buf(),
        std::time::Duration::from_secs(60),
    );
    let mut by_kind = vec![Vec::new(); draws().len()];
    for _ in 0..2_000 {
        for (kind, entry) in draws().into_iter().enumerate() {
            by_kind[kind].push(entry);
        }
    }
    for batch in by_kind.iter().flat_map(|entries| entries.chunks(500)) {
        let (mut input, mut ranges) = (String::new(), Vec::new());
        let mut line = 1_u64;
        for (_, lines) in batch {
            let count = u64::try_from(lines.len()).unwrap();
            ranges.push(line..line + count);
            line += count;
            for text in lines {
                input.push_str(text);
                input.push('\n');
            }
        }
        let found = scan.stdin(input.as_bytes()).unwrap();
        for ((shape, lines), range) in batch.iter().zip(ranges) {
            assert!(
                (found.iter()).any(|finding| finding.line < range.end
                    && finding.end_line.max(finding.line) >= range.start),
                "gitleaks skipped {shape}: {lines:?}"
            );
        }
    }
}
