//! Each double-quoted JSON string of a text, decoded once, for the scan
//! and the masker, and each line of a text with its escapes decoded once,
//! for the masker (docs/architecture/writes/credentials/scan.md).

/// `text` with the content of every double-quoted string that holds a
/// backslash decoded once and padded with spaces after the decoded text to
/// its escaped length, and the byte range of each such content; `None`
/// when no string holds a backslash. The first quote of each line opens a
/// string, as in JSON.
///
/// The decoded copy reads `\n`, `\t`, `\r`, `\b`, `\f` and a `\u` escape of
/// a control character as a space, `\\` as `\`, `\"` as `"` and `\/` as
/// `/`, and a `\u` escape of any other character, a surrogate pair
/// included, as that character. A backslash before anything else, and a
/// lone surrogate's escape, stay as they are.
///
/// A string starts at a `"` and ends at the next `"` that no backslash
/// escapes, at a line break or at the end of the text, so an unterminated
/// string is decoded too and every line keeps its place. Decoding never
/// lengthens a string, and the padding goes after the decoded text, so a
/// key that an escape splits is whole in the copy. A span found in the
/// copy may sit anywhere in its string, so the caller cuts the whole
/// string; every byte outside the strings keeps its place.
pub(crate) fn decoded_strings(text: &str) -> Option<(String, Vec<(usize, usize)>)> {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let Some(next) = (bytes[at..].iter()).position(|byte| matches!(byte, b'"' | b'\n')) else {
            out.push_str(&text[at..]);
            break;
        };
        let found = at + next;
        out.push_str(&text[at..=found]);
        at = found + 1;
        if bytes[found] == b'"' {
            at = decode_one(text, at, &mut out, &mut ranges);
        }
    }
    (!ranges.is_empty()).then_some((out, ranges))
}

/// `text` with each backslash escape of each line that holds a backslash
/// decoded once, as [`decoded_strings`] decodes a string's, wherever it
/// sits, and with each other line empty; `None` when no line holds a
/// backslash. Each line of the copy comes from the same line of `text`, so
/// a span found in the copy names the lines of `text` it covers. Nothing
/// is padded, so a key that an escape splits is whole in the copy.
pub(crate) fn decoded_lines(text: &str) -> Option<String> {
    if !text.contains('\\') {
        return None;
    }
    let lines: Vec<String> = (text.split('\n'))
        .map(|line| {
            if line.contains('\\') {
                decoded(line)
            } else {
                String::new()
            }
        })
        .collect();
    Some(lines.join("\n"))
}

/// Decodes the string whose content starts at `start` of `text` into
/// `out`, noting its range when it holds a backslash, and returns where
/// the text after it starts.
fn decode_one(
    text: &str,
    start: usize,
    out: &mut String,
    ranges: &mut Vec<(usize, usize)>,
) -> usize {
    let bytes = text.as_bytes();
    let end = start + content_length(&bytes[start..]);
    let content = &text[start..end];
    if content.contains('\\') {
        let decoded = decoded(content);
        out.push_str(&decoded);
        out.extend(std::iter::repeat_n(' ', content.len() - decoded.len()));
        ranges.push((start, end));
    } else {
        out.push_str(content);
    }
    // The closing quote, when there is one; a line break or the end of the
    // text is copied by the next round.
    if bytes.get(end) == Some(&b'"') {
        out.push('"');
        end + 1
    } else {
        end
    }
}

/// How many bytes of `bytes`, which follow a string's opening quote, the
/// string's content takes: up to its closing quote, a line break or the
/// end.
fn content_length(bytes: &[u8]) -> usize {
    let mut at = 0;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'"' | b'\n' => return at,
            b'\\' if bytes.get(at + 1).is_some_and(|next| *next != b'\n') => at += 2,
            _ => at += 1,
        }
    }
    at
}

/// `content`, a string's text between its quotes, decoded once as
/// [`decoded_strings`] says. It is never longer than `content`.
fn decoded(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(slash) = rest.find('\\') {
        out.push_str(&rest[..slash]);
        rest = &rest[slash..];
        let (shown, taken) = escape(rest);
        match shown {
            Some(shown) => out.push(shown),
            None => out.push_str(&rest[..taken]),
        }
        rest = &rest[taken..];
    }
    out.push_str(rest);
    out
}

/// The character the escape at the start of `rest` decodes to, or `None`
/// when it stays as it is, and how many bytes it takes.
fn escape(rest: &str) -> (Option<char>, usize) {
    let bytes = rest.as_bytes();
    match bytes.get(1) {
        Some(b'n' | b't' | b'r' | b'b' | b'f') => (Some(' '), 2),
        Some(b'\\') => (Some('\\'), 2),
        Some(b'"') => (Some('"'), 2),
        Some(b'/') => (Some('/'), 2),
        Some(b'u') => match unit(rest, 2) {
            Some(high @ 0xD800..=0xDBFF) => {
                let low = (rest.get(6..8) == Some("\\u"))
                    .then(|| unit(rest, 8))
                    .flatten()
                    .filter(|low| (0xDC00..=0xDFFF).contains(low));
                match low {
                    Some(low) => {
                        let code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                        (char::from_u32(code), 12)
                    }
                    None => (None, 6),
                }
            }
            Some(code) => match char::from_u32(code) {
                Some(shown) if shown.is_control() => (Some(' '), 6),
                shown => (shown, 6),
            },
            None => (None, 1),
        },
        _ => (None, 1),
    }
}

/// The four hex digits at `at` of `rest` as a number.
fn unit(rest: &str, at: usize) -> Option<u32> {
    let digits = rest.get(at..at + 4)?;
    (digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
}

#[cfg(test)]
mod tests;
