//! Credential shapes that gitleaks finds, each made for this run so no test
//! file holds a secret: tokens, key ids, a webhook URL, and the same tokens
//! percent-encoded, escaped, hex-encoded and base64-encoded. One table
//! serves every test of what put refuses and of what a refusal or a
//! warning shows.

use std::fmt::Write as _;

pub const ALPHANUMERIC: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
pub const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
pub const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
pub const HEX: &str = "0123456789abcdef";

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

pub fn github() -> String {
    format!("ghp_{}", drawn(ALPHANUMERIC, 36))
}

pub fn aws() -> String {
    format!("AKIA{}", drawn("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", 16))
}

pub fn stripe() -> String {
    format!("sk_live_{}", drawn(ALPHANUMERIC, 24))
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
/// storing, except the generic keys, whose draws gitleaks skips when their
/// entropy is low.
pub fn shapes() -> Vec<(&'static str, String)> {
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
            "a base64 GitHub prefix with a letters-only tail",
            base64(&format!("xghp_{}", drawn(LETTERS, 36))),
        ),
    ]
    .into_iter()
    .chain(missed())
    .collect()
}

/// The shapes the fourth review found put storing because the prefilter
/// did not pass them, each with a prefix split so no file holds it whole.
fn missed() -> Vec<(&'static str, String)> {
    let lower = "abcdefghijklmnopqrstuvwxyz0123456789";
    vec![
        ("a \\U-escaped GitHub token", upper_escaped(&github())),
        ("a doubled \\u-escaped GitHub token", doubled(&github())),
        ("U+ escapes of a GitHub token", code_points(&github())),
        (
            "key= and a base64 AWS key id",
            format!("key={}", base64(&aws())),
        ),
        (
            "a generic key of 26 lower-case letters and digits",
            format!("api_token = \"{}\"", drawn(lower, 26)),
        ),
        (
            "a GitLab trigger token with a hex tail",
            format!("{}{}", ["glp", "tt-"].concat(), drawn(HEX, 40)),
        ),
        (
            "a Shippo key with a hex tail",
            format!("{}{}", ["shippo_", "live_"].concat(), drawn(HEX, 40)),
        ),
        (
            "an Intra 42 secret with a hex tail",
            format!("{}{}", ["s-s4t", "2ud-"].concat(), drawn(HEX, 64)),
        ),
        (
            "a Slack app token with a hex tail",
            format!(
                "{}{}-{}-{}",
                ["xa", "pp-1-A"].concat(),
                drawn("0123456789", 10),
                drawn("0123456789", 13),
                drawn(HEX, 64)
            ),
        ),
    ]
}

/// The shapes the shared masker does not yet find once a schema message
/// quotes them, escaping their backslashes and quotes again, in a refusal
/// or a warning alike; the masker's hardening for escapes covers them.
pub const ESCAPED_AGAIN: [&str; 2] = [
    "a doubled \\u-escaped GitHub token",
    "a generic key of 26 lower-case letters and digits",
];
