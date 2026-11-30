//! The in-process prefilter that picks what a refusal shows as `*` when
//! gitleaks cannot run (docs/architecture/writes/credentials/scan.md, What
//! a refusal shows). It never decides whether a write is scanned: every
//! write goes to gitleaks whole. It is a guess, so it passes more than
//! gitleaks finds and still misses shapes gitleaks finds.

/// The prefixes of tokens that gitleaks's rules name. A word that starts
/// with one passes, and so does one anywhere that [`TAIL`] or more letters
/// and digits follow, since rules such as github-pat need no word boundary.
const PREFIXES: [&str; 27] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "sk-",
    "sk_live_",
    "rk_live_",
    "AKIA",
    "ASIA",
    "ABIA",
    "ACCA",
    "A3T",
    "AIza",
    "npm_",
    "hf_",
    "eyJ",
    "dop_v1_",
    "doo_v1_",
    "dor_v1_",
];

/// The letters and digits after a prefix inside a word that pass a line.
const TAIL: usize = 16;

/// The shortest run of token characters that passes a line.
pub(crate) const RUN: usize = 20;

/// Words that gitleaks's generic-api-key rule looks for before a value,
/// lowercase. A line holding one and a 40- or 64-digit hex run passes,
/// though such a run alone is read as a git object id.
const KEYWORDS: [&str; 10] = [
    "access",
    "auth",
    "api",
    "credential",
    "creds",
    "key",
    "passwd",
    "password",
    "secret",
    "token",
];

/// Hosts whose URLs gitleaks flags whole, with secrets split by `/`.
const HOSTS: [&str; 1] = ["hooks.slack.com"];

/// How many times encoded text is decoded and read again: gitleaks's
/// default `--max-decode-depth`.
const DEPTH: usize = 5;

/// The shortest hex run gitleaks decodes.
const HEX_RUN: usize = 32;

/// The shortest base64 run decoded here.
const BASE64_RUN: usize = 16;

/// Whether `line` could hold a secret gitleaks would find: it holds
/// `-----BEGIN`, a known prefix, a URL with a password or of a host whose
/// URLs are secrets, a generic key with a hex value, or a run of [`RUN`]
/// or more of `A-Za-z0-9+=` that holds both a letter and a digit and is
/// not a hex object id, a record id or a timestamp; or, decoded from
/// percent escapes, `\u` escapes, hex or base64, it could. A run of
/// letters alone, such as `additionalProperties`, does not pass.
pub(crate) fn could_hold(line: &str) -> bool {
    holds(line, DEPTH)
}

fn holds(line: &str, depth: usize) -> bool {
    line.contains("-----BEGIN")
        || HOSTS.iter().any(|host| line.contains(host))
        || prefixed(line)
        || passworded(line)
        || mixed_run(line)
        || keyed_hex(line)
        || (depth > 0
            && decodings(line)
                .iter()
                .any(|decoded| holds(decoded, depth - 1)))
}

fn prefixed(line: &str) -> bool {
    PREFIXES.iter().any(|prefix| {
        line.match_indices(prefix).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            let after = (line[at + prefix.len()..].bytes())
                .take_while(u8::is_ascii_alphanumeric)
                .count();
            before.is_none_or(|before| !before.is_ascii_alphanumeric()) || after >= TAIL
        })
    })
}

/// A URL such as `scheme://user:pass@host`.
fn passworded(line: &str) -> bool {
    line.match_indices("://").any(|(at, scheme)| {
        let rest = &line[at + scheme.len()..];
        let authority = rest
            .split(|c: char| c.is_whitespace() || matches!(c, '/' | '"' | '\''))
            .next()
            .unwrap_or_default();
        authority.split_once('@').is_some_and(|(user, _)| {
            user.split_once(':')
                .is_some_and(|(name, password)| !name.is_empty() && !password.is_empty())
        })
    })
}

/// Each run of `A-Za-z0-9+=` in `line`.
fn runs(line: &str) -> impl Iterator<Item = &str> {
    let token = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '=');
    line.split(move |c: char| !token(c))
}

fn mixed_run(line: &str) -> bool {
    runs(line).filter(|run| run.len() >= RUN).any(|run| {
        run.bytes().any(|b| b.is_ascii_alphabetic())
            && run.bytes().any(|b| b.is_ascii_digit())
            && !object_id(run)
            && !record_id(run)
            && !timestamp(run)
    })
}

/// A generic key whose value is a hex run that [`mixed_run`] reads as an
/// object id, such as `api_key = <40 hex digits>`: a keyword, up to 20
/// name characters, an assignment and the value, as gitleaks's
/// generic-api-key rule reads one.
fn keyed_hex(line: &str) -> bool {
    if !runs(line).any(object_id) {
        return false;
    }
    let lower = line.to_ascii_lowercase();
    KEYWORDS.iter().any(|word| {
        (lower.match_indices(word)).any(|(at, _)| assigned_hex(&line[at + word.len()..]))
    })
}

/// Whether `rest`, the text after a keyword, assigns a hex object id.
fn assigned_hex(rest: &str) -> bool {
    let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | ' ' | '\t');
    let rest = skipped(rest, 20, name);
    let rest = skipped(rest, 3, |c| matches!(c, '\'' | '"' | ' ' | '\t'));
    let operators = ["::=", ":=", "=>", "?=", "||", "=", ":", ",", ">"];
    let Some(rest) = operators
        .iter()
        .find_map(|operator| rest.strip_prefix(operator))
    else {
        return false;
    };
    let rest = skipped(rest, 5, |c| {
        matches!(c, '`' | '\'' | '"' | ' ' | '\t' | '=')
    });
    let end = rest
        .find(|c: char| !c.is_ascii_hexdigit())
        .unwrap_or(rest.len());
    object_id(&rest[..end])
}

/// `text` after at most `most` leading characters that `skip` matches.
fn skipped(text: &str, most: usize, skip: impl Fn(char) -> bool) -> &str {
    let end = (text.char_indices())
        .take(most)
        .find(|(_, c)| !skip(*c))
        .map_or_else(
            || {
                text.char_indices()
                    .nth(most)
                    .map_or(text.len(), |(at, _)| at)
            },
            |(at, _)| at,
        );
    &text[end..]
}

/// A 40- or 64-digit lowercase hex object id.
fn object_id(run: &str) -> bool {
    matches!(run.len(), 40 | 64) && run.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A record's id: 26 lowercase Crockford base32 characters.
fn record_id(run: &str) -> bool {
    run.len() == 26
        && run
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// A time such as `20261129T031539323474Z`: eight digits, `T`, digits, and
/// an optional `Z`.
fn timestamp(run: &str) -> bool {
    let run = run.strip_suffix('Z').unwrap_or(run);
    let Some((date, time)) = run.split_once('T') else {
        return false;
    };
    date.len() == 8
        && !time.is_empty()
        && date.bytes().chain(time.bytes()).all(|b| b.is_ascii_digit())
}

/// `line` decoded each way gitleaks decodes it, where that changes it:
/// percent escapes, `\u` escapes, and hex and base64 runs whose bytes are
/// printable text.
fn decodings(line: &str) -> Vec<String> {
    [
        percent(line),
        unicode(line),
        hex_runs(line),
        base64_runs(line),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

/// `line` with each `%XX` escape decoded, when it holds one.
fn percent(line: &str) -> Option<String> {
    let bytes = line.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let (mut at, mut changed) = (0, false);
    while at < bytes.len() {
        let escape = (bytes[at] == b'%')
            .then(|| Some(hex_digit(*bytes.get(at + 1)?)? << 4 | hex_digit(*bytes.get(at + 2)?)?))
            .flatten();
        if let Some(byte) = escape {
            out.push(byte);
            at += 3;
            changed = true;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    changed.then(|| String::from_utf8_lossy(&out).into_owned())
}

/// `line` with each `\uXXXX` escape decoded, when it holds one.
fn unicode(line: &str) -> Option<String> {
    if !line.contains("\\u") {
        return None;
    }
    let mut out = String::with_capacity(line.len());
    let (mut rest, mut changed) = (line, false);
    while let Some(at) = rest.find("\\u") {
        out.push_str(&rest[..at]);
        let digits = rest.get(at + 2..at + 6);
        let decoded = (digits.filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit())))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .and_then(char::from_u32);
        if let Some(decoded) = decoded {
            out.push(decoded);
            rest = &rest[at + 6..];
            changed = true;
        } else {
            out.push_str("\\u");
            rest = &rest[at + 2..];
        }
    }
    out.push_str(rest);
    changed.then_some(out)
}

/// Whether `bytes` are printable ASCII text, as an encoded secret is.
fn printable(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|b| matches!(b, b' '..=b'~' | b'\t'))
}

/// `line` with each run of `alphabet` at least `shortest` long that
/// `decode` turns into printable text replaced by that text, when one is.
fn replaced(
    line: &str,
    alphabet: fn(u8) -> bool,
    shortest: usize,
    decode: fn(&str) -> Option<Vec<u8>>,
) -> Option<String> {
    let mut out = String::with_capacity(line.len());
    let (mut start, mut changed) = (0, false);
    let bytes = line.as_bytes();
    while start < bytes.len() {
        let end = start + bytes[start..].iter().take_while(|b| alphabet(**b)).count();
        if end == start {
            let next = start + line[start..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&line[start..next]);
            start = next;
            continue;
        }
        let run = &line[start..end];
        match (run.len() >= shortest).then(|| decode(run)).flatten() {
            Some(decoded) if printable(&decoded) => {
                out.push_str(&String::from_utf8_lossy(&decoded));
                changed = true;
            }
            _ => out.push_str(run),
        }
        start = end;
    }
    changed.then_some(out)
}

fn hex_runs(line: &str) -> Option<String> {
    replaced(
        line,
        |b| b.is_ascii_hexdigit(),
        HEX_RUN,
        |run| {
            (run.len() % 2 == 0).then(|| {
                (run.as_bytes().chunks(2))
                    .map(|pair| Some(hex_digit(pair[0])? << 4 | hex_digit(pair[1])?))
                    .collect::<Option<Vec<u8>>>()
            })?
        },
    )
}

fn base64_runs(line: &str) -> Option<String> {
    let alphabet =
        |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_' | b'=');
    replaced(line, alphabet, BASE64_RUN, base64)
}

/// The bytes `text` holds as base64, standard or URL-safe, padded or not.
/// This is a decoder of the one shape the prefilter needs, written here
/// because board-ops has no base64 crate: it reads whole runs and gives up
/// on any other character. A use that needs more, such as wrapped lines or
/// strict padding, should take a maintained crate.
fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |b: u8| -> Option<u32> {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        Some(u32::from(value))
    };
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut buffer, mut bits) = (0_u32, 0_u32);
    for byte in text.bytes() {
        buffer = (buffer << 6 | value(byte)?) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}
