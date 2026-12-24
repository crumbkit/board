//! Each double-quoted JSON string of a text, decoded once, and each line
//! of a text with its escapes decoded up to four times, for the scan and
//! the masker (docs/architecture/writes/credentials/scan.md).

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

/// How many times [`decoded_layers`] decodes a line. Each layer of
/// escaping doubles a line's backslashes: canonical JSON is one layer, a
/// JSON text kept in a record two, and a transcript that holds a tool's
/// JSON result three or four.
pub(crate) const DECODE_LIMIT: usize = 4;

/// What [`decoded_layers`] gives: each layer, and the index of each line
/// that is still escaped after the last one.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Layers {
    /// The first layer holds each line of the text that holds a backslash
    /// with each escape decoded once, wherever it sits, and every other
    /// line empty. Each later layer holds each line the decode before it
    /// changed, decoded once more, and every other line empty; a layer is
    /// kept only when its decode changed a line. Each line of a layer
    /// comes from the same line of the text, so a span found in a layer
    /// names the lines of the text it covers. Nothing is padded, so a key
    /// that an escape splits is whole in the layer.
    pub(crate) layers: Vec<String>,
    /// Each line, from 0, that one more decode after the last layer would
    /// still change.
    pub(crate) unsettled: Vec<usize>,
}

/// `text` decoded line by line up to [`DECODE_LIMIT`] times, as
/// [`Layers`] says, each decode as [`decoded_strings`] decodes a string's
/// escapes; `None` when no line holds a backslash. A line a decode leaves
/// unchanged is settled, since every later decode leaves it unchanged too,
/// so it is empty in every later layer.
pub(crate) fn decoded_layers(text: &str) -> Option<Layers> {
    if !text.contains('\\') {
        return None;
    }
    // Each line still being decoded, by its index; a settled line is `None`.
    let mut active: Vec<Option<String>> = (text.split('\n'))
        .map(|line| line.contains('\\').then(|| line.to_owned()))
        .collect();
    let mut layers = Vec::new();
    for depth in 0..DECODE_LIMIT {
        let mut layer = String::new();
        let mut changed = false;
        for (at, line) in active.iter_mut().enumerate() {
            if at > 0 {
                layer.push('\n');
            }
            let Some(before) = line.take() else {
                continue;
            };
            let after = decoded(&before);
            let moved = after != before;
            if moved || depth == 0 {
                layer.push_str(&after);
            }
            changed |= moved;
            // A line without a backslash is settled.
            if moved && after.contains('\\') {
                *line = Some(after);
            }
        }
        if depth == 0 || changed {
            layers.push(layer);
        }
        if active.iter().all(Option::is_none) {
            break;
        }
    }
    let unsettled = (active.iter().enumerate())
        .filter(|(_, line)| line.as_ref().is_some_and(|line| decoded(line) != *line))
        .map(|(at, _)| at)
        .collect();
    Some(Layers { layers, unsettled })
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
