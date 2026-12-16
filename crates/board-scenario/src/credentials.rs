//! Credential shapes that gitleaks finds, each made for this run so no test
//! file holds a secret: tokens, key ids, a webhook URL, and the same tokens
//! percent-encoded, escaped, hex-encoded and base64-encoded. One table
//! serves every test of what put refuses and of what a refusal or a
//! warning shows.

use std::fmt::Write as _;

pub const ALPHANUMERIC: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
pub const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
pub const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
pub const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
pub const HEX: &str = "0123456789abcdef";
const DIGITS: &str = "0123456789";
/// The characters gitleaks's AWS rule allows after a key id's prefix.
const AWS_TAIL: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// `length` characters drawn from `alphabet` for this run.
pub fn drawn(alphabet: &str, length: usize) -> String {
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

/// The Shannon entropy of `text` in bits per character, as gitleaks
/// computes it before it compares a match with its rule's threshold.
#[must_use]
pub fn entropy(text: &str) -> f64 {
    let mut counts = std::collections::HashMap::<char, u32>::new();
    for c in text.chars() {
        *counts.entry(c).or_default() += 1;
    }
    let length = f64::from(u32::try_from(text.chars().count()).unwrap());
    counts
        .values()
        .map(|count| f64::from(*count) / length)
        .map(|share| -share * share.log2())
        .sum()
}

/// Whether gitleaks's global allowlist, `(?i)^true|false|null$`, drops
/// `secret`: one that starts with true, holds false or ends with null.
#[must_use]
pub fn allowlisted(secret: &str) -> bool {
    let lower = secret.to_ascii_lowercase();
    lower.starts_with("true") || lower.contains("false") || lower.ends_with("null")
}

/// How many draws a generator makes before it stops. The weakest generator,
/// `decodable(aws)`, refuses about one draw in ten, so only a generator that
/// can almost never pass its check reaches the limit.
const MAX_DRAWS: u32 = 1_000;

/// The first value of `draw` that `kept` accepts. Panics after `MAX_DRAWS`
/// refused draws, naming the line that called the generator and no draw.
#[track_caller]
fn redrawn(draw: impl Fn() -> String, kept: impl Fn(&str) -> bool) -> String {
    for _ in 0..MAX_DRAWS {
        let value = draw();
        if kept(&value) {
            return value;
        }
    }
    let caller = std::panic::Location::caller();
    panic!(
        "the credential generator called at {}:{} stopped: its check refused all {MAX_DRAWS} draws",
        caller.file(),
        caller.line()
    );
}

/// The first value of `draw` whose entropy is above `threshold` and that
/// the global allowlist keeps, as gitleaks needs to report a rule's match.
/// A rule with no threshold takes 0.
#[track_caller]
pub fn above(threshold: f64, draw: impl Fn() -> String) -> String {
    redrawn(draw, |value| {
        entropy(value) > threshold && !allowlisted(value)
    })
}

pub fn github() -> String {
    above(3.0, || format!("ghp_{}", drawn(ALPHANUMERIC, 36)))
}

/// A GitHub token's prefix straight after a letter, with a letters-only
/// tail.
pub fn xghp() -> String {
    above(3.0, || format!("xghp_{}", drawn(LETTERS, 36)))
}

/// An AWS key id: `prefix` and 16 characters from `alphabet`, redrawn
/// while gitleaks's AWS rule would skip it for an entropy of 3 or less or
/// for ending in `EXAMPLE`.
#[track_caller]
pub fn aws_shaped(prefix: &str, alphabet: &str) -> String {
    aws_key(prefix, || drawn(alphabet, 16))
}

/// The first key id of `prefix` and a tail from `tail` that gitleaks's AWS
/// rule reports.
#[track_caller]
fn aws_key(prefix: &str, tail: impl Fn() -> String) -> String {
    redrawn(
        || format!("{prefix}{}", tail()),
        |key| entropy(key) > 3.0 && !allowlisted(key) && !key.ends_with("EXAMPLE"),
    )
}

pub fn aws() -> String {
    aws_shaped("AKIA", AWS_TAIL)
}

pub fn stripe() -> String {
    above(2.0, || format!("sk_live_{}", drawn(ALPHANUMERIC, 24)))
}

/// A Slack incoming webhook URL whose three random parts come from `draw`.
/// gitleaks reports the whole URL as the secret, so the global allowlist
/// applies to all of it; its rule has no entropy threshold.
fn slack_webhook(draw: impl Fn(&str, usize) -> String) -> String {
    const ID: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    above(0.0, || {
        format!(
            "https://hooks.slack.com/services/T{}/B{}/{}",
            draw(ID, 10),
            draw(ID, 10),
            draw(ALPHANUMERIC, 24)
        )
    })
}

/// A generic key of `length` characters that alternates one of `letters`
/// with a digit, redrawn while its entropy is 3.5 or less. No two letters
/// are adjacent, so it holds none of the generic rule's stopwords, no
/// allowlisted word, and no letters-only run.
#[track_caller]
pub fn generic_key(length: usize, letters: &str) -> String {
    let draw = || {
        let (letters, digits) = (
            drawn(letters, length.div_ceil(2)),
            drawn(DIGITS, length / 2),
        );
        let mut digits = digits.chars();
        (letters.chars())
            .flat_map(|letter| std::iter::once(letter).chain(digits.next()))
            .collect()
    };
    redrawn(draw, |key| entropy(key) > 3.5)
}

/// `secret=` and a key under 20 characters that gitleaks's generic rule
/// flags: 12 distinct characters, alternating a letter and a digit, so its
/// entropy is always log2(12), about 3.585, and it holds no stopword.
pub fn short_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut letters: Vec<char> = "abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ"
        .chars()
        .collect();
    let mut digits: Vec<char> = "23456789".chars().collect();
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let mut key = "secret=".to_owned();
    for round in 0..12_u64 {
        hasher.write_u64(round);
        let pool = if round % 2 == 1 {
            &mut digits
        } else {
            &mut letters
        };
        let index = usize::try_from(hasher.finish()).unwrap() % pool.len();
        key.push(pool.remove(index));
    }
    key
}

/// The base64 encoding of the first value of `draw` whose encoding holds
/// a digit or one of `+ / - _`: gitleaks decodes no base64 segment
/// without one.
#[track_caller]
pub fn decodable(draw: impl Fn() -> String) -> String {
    redrawn(
        || base64(&draw()),
        |encoded| encoded.contains(|c: char| c.is_ascii_digit() || "+/-_".contains(c)),
    )
}

pub fn percent(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "%{byte:02X}");
        out
    })
}

pub fn escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "\\u{:04x}", u32::from(c));
        out
    })
}

/// `\\U` escapes with four hex digits, which gitleaks reads whatever the
/// case of the `u`.
pub fn upper_escaped(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "\\U{:04X}", u32::from(c));
        out
    })
}

/// `\\\\u` escapes, with the backslash doubled as a JSON string holds it.
pub fn doubled(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        let _ = write!(out, "\\\\u{:04x}", u32::from(c));
        out
    })
}

/// `U+XXXX` code points separated by spaces.
pub fn code_points(text: &str) -> String {
    (text.chars())
        .map(|c| format!("U+{:04X}", u32::from(c)))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn hex(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// Standard base64 with padding, for the test's own input.
pub fn base64(text: &str) -> String {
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

/// Each credential shape put refuses and a refusal or a warning shows as
/// `*`, as the line of a Markdown file: every shape the reviews found put
/// storing, except the hex generic keys, which board-ops draws through
/// gitleaks itself. Every draw passes the filters gitleaks applies before
/// it reports a match, so gitleaks flags each one.
pub fn shapes() -> Vec<(&'static str, String)> {
    vec![
        ("a percent-encoded GitHub token", percent(&github())),
        ("a percent-encoded AWS key id", percent(&aws())),
        ("a percent-encoded Stripe key", percent(&stripe())),
        ("a \\u-escaped GitHub token", escaped(&github())),
        ("a \\u-escaped AWS key id", escaped(&aws())),
        ("a hex-encoded AWS key id of 40 digits", hex(&aws())),
        ("a hex-encoded Stripe key of 64 digits", hex(&stripe())),
        ("an ABIA key id", aws_shaped("ABIA", UPPER)),
        ("an ACCA key id", aws_shaped("ACCA", UPPER)),
        ("an A3T key id", aws_shaped("A3TX", UPPER)),
        ("a GitHub prefix after a letter", xghp()),
        ("a Slack incoming webhook", slack_webhook(drawn)),
        (
            "a base64 GitHub prefix with a letters-only tail",
            decodable(xghp),
        ),
    ]
    .into_iter()
    .chain(missed())
    .collect()
}

/// The shapes the fourth review found put storing because the prefilter
/// did not pass them, each with a prefix split so no file holds it whole.
fn missed() -> Vec<(&'static str, String)> {
    let [gitlab, shippo, intra, slack] = hex_tails().map(|(_, key)| key);
    vec![
        ("a \\U-escaped GitHub token", upper_escaped(&github())),
        ("a doubled \\u-escaped GitHub token", doubled(&github())),
        ("U+ escapes of a GitHub token", code_points(&github())),
        (
            "key= and a base64 AWS key id",
            format!("key={}", decodable(aws)),
        ),
        (
            "a generic key of 26 lower-case letters and digits",
            format!("api_token = \"{}\"", generic_key(26, LOWER)),
        ),
        ("a GitLab trigger token with a hex tail", gitlab),
        ("a Shippo key with a hex tail", shippo),
        ("an Intra 42 secret with a hex tail", intra),
        ("a Slack app token with a hex tail", slack),
    ]
}

/// A GitLab trigger token with a hex tail, with its prefix split so no file
/// holds it whole.
pub fn gitlab_trigger() -> String {
    above(3.0, || {
        format!("{}{}", ["glp", "tt-"].concat(), drawn(HEX, 40))
    })
}

/// A GitLab trigger token, a Shippo key, an Intra 42 secret and a Slack
/// app token, each with a hex tail and the entropy threshold of its
/// gitleaks rule, with each prefix split so no file holds it whole.
fn hex_tails() -> [(f64, String); 4] {
    let draws: [(f64, fn() -> String); 4] = [
        (3.0, gitlab_trigger),
        (2.0, || {
            format!("{}{}", ["shippo_", "live_"].concat(), drawn(HEX, 40))
        }),
        (3.0, || {
            format!("{}{}", ["s-s4t", "2ud-"].concat(), drawn(HEX, 64))
        }),
        (2.0, || {
            format!(
                "{}{}-{}-{}",
                ["xa", "pp-1-A"].concat(),
                drawn(DIGITS, 10),
                drawn(DIGITS, 13),
                drawn(HEX, 64)
            )
        }),
    ];
    draws.map(|(threshold, draw)| (threshold, above(threshold, draw)))
}

/// The shapes the shared masker does not yet find once a schema message
/// quotes them, escaping their backslashes and quotes again, in a refusal
/// or a warning alike; the masker's hardening for escapes covers them.
pub const ESCAPED_AGAIN: [&str; 2] = [
    "a doubled \\u-escaped GitHub token",
    "a generic key of 26 lower-case letters and digits",
];

#[cfg(test)]
mod tests;
