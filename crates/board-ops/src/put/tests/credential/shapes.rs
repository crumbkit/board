//! The shapes gitleaks finds in raw bytes, which put refuses because it
//! sends every write to gitleaks: encoded tokens, AWS key ids with a
//! letters-only tail, a prefix straight after a letter, a Slack webhook
//! URL, generic keys, the escapes and prefixed hex tails the fourth review
//! found the prefilter missing, and the same shapes in a new path and in a
//! commit message. Each is made for this run, so no secret is written in a
//! test file.

use board_model::Code;
use board_scenario::credentials::{HEX, drawn, github, upper_escaped};

use super::{board, flagged, path, scanned, shown};
use crate::put::Expect;
use crate::put::credential::could_hold;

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
fn text_that_only_looks_encoded_does_not_pass_the_prefilter() {
    for line in [
        "a path with spaces: /notes/a%20b%20c.md",
        "caf\\u00e9 au lait",
        &format!("  \"blob\": \"{}\",", drawn(HEX, 40)),
        &format!("commit {}", drawn(HEX, 64)),
        "see https://hooks.example.com/services/a/b",
        "an xghp_ that is short",
        "the xABIAteam and the xACCAteam",
        "remove the credential; the owner removes /effects/seen/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        "a task-runner and a disk-bound job",
        "  \"additionalProperties\": false,",
    ] {
        assert!(!could_hold(line), "{line}");
    }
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
    let reason = format!(
        "api_token = \"{}\"",
        drawn("abcdefghijklmnopqrstuvwxyz0123456789", 26)
    );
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
