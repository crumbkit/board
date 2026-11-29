//! The shapes gitleaks finds in raw bytes that the prefilter must pass:
//! encoded tokens, AWS key ids with a letters-only tail, a prefix straight
//! after a letter, a Slack webhook URL and a generic key with a hex value.
//! Each is made for this run, so no secret is written in a test file.

use std::fmt::Write as _;

use board_model::Code;

use super::{board, path, scanned};
use crate::put::Expect;
use crate::put::credential::could_hold;

const ALPHANUMERIC: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const HEX: &str = "0123456789abcdef";

/// `length` characters drawn from `alphabet` for this run.
fn drawn(alphabet: &str, length: usize) -> String {
    use std::hash::{BuildHasher, Hasher};
    let alphabet: Vec<char> = alphabet.chars().collect();
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    (0..length as u64)
        .map(|round| {
            hasher.write_u64(round);
            let index = usize::try_from(hasher.finish()).unwrap() % alphabet.len();
            alphabet[index]
        })
        .collect()
}

fn github() -> String {
    format!("ghp_{}", drawn(ALPHANUMERIC, 36))
}

fn aws() -> String {
    format!("AKIA{}", drawn("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", 16))
}

fn stripe() -> String {
    format!("sk_live_{}", drawn(ALPHANUMERIC, 24))
}

fn percent(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "%{byte:02X}");
        out
    })
}

fn escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "\\u{:04x}", u32::from(c));
        out
    })
}

fn hex(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Standard base64 with padding, for the test's own input.
fn base64(text: &str) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in text.as_bytes().chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let joined = u32::from(bytes[0]) << 16 | u32::from(bytes[1]) << 8 | u32::from(bytes[2]);
        for at in 0..4 {
            if at <= chunk.len() {
                let index = usize::try_from((joined >> (18 - 6 * at)) & 63).unwrap();
                out.push(char::from(ALPHABET[index]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Each shape the review found put storing, as the line of a Markdown file.
fn shapes() -> Vec<(&'static str, String)> {
    vec![
        ("a percent-encoded GitHub token", percent(&github())),
        ("a percent-encoded AWS key id", percent(&aws())),
        ("a percent-encoded Stripe key", percent(&stripe())),
        ("a \\u-escaped GitHub token", escaped(&github())),
        ("a \\u-escaped AWS key id", escaped(&aws())),
        ("a hex-encoded AWS key id of 40 digits", hex(&aws())),
        ("a hex-encoded Stripe key of 64 digits", hex(&stripe())),
        ("an ABIA key id", format!("ABIA{}", drawn(UPPER, 16))),
        ("an ACCA key id", format!("ACCA{}", drawn(UPPER, 16))),
        ("an A3T key id", format!("A3TX{}", drawn(UPPER, 16))),
        (
            "a GitHub prefix after a letter",
            format!("xghp_{}", drawn(LETTERS, 36)),
        ),
        (
            "a Slack incoming webhook",
            format!(
                "https://hooks.slack.com/services/T{}/B{}/{}",
                drawn("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", 10),
                drawn("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", 10),
                drawn(ALPHANUMERIC, 24)
            ),
        ),
        (
            "a generic key with 40 hex digits",
            format!("api_key = {}", drawn(HEX, 40)),
        ),
        (
            "a generic key with 64 hex digits",
            format!("secret: {}", drawn(HEX, 64)),
        ),
        (
            "a base64 GitHub prefix with a letters-only tail",
            base64(&format!("xghp_{}", drawn(LETTERS, 36))),
        ),
    ]
}

#[test]
fn every_shape_gitleaks_finds_in_raw_bytes_passes_the_prefilter() {
    for (shape, line) in shapes() {
        assert!(could_hold(&format!("v: {line}")), "{shape}: {line}");
    }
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
        assert!(!error.to_string().contains(&line), "{shape}: {error}");
    }
    assert!(!scenario.workdir().join("notes/shape.md").exists());
    let plain = "# Note\n\nv: a%20b and caf\\u00e9\n";
    board
        .put_file(&path("/notes/shape.md"), Expect::Any, plain.as_bytes())
        .unwrap();
}
