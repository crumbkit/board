//! Bytes serialization (`{"text": ...}` / `{"base64": ...}`) and headed text
//! rendering (`==> <key> <==\n<bytes>`) for `board get` and `board refs`.

use std::borrow::Cow;
use std::fmt;

use crumbkit::{Batch, Document, Lines, Row, Sink};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};

use super::kit::{Note, Printer, Refused};
use crate::report::Output;

/// File or answer bytes: serializes as `{"text": "..."}` when valid UTF-8,
/// and `{"base64": "..."}` in standard base64 with padding otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Bytes(Vec<u8>);

impl Bytes {
    pub(super) const fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub(super) fn as_slice(&self) -> &[u8] {
        &self.0
    }
}

impl From<String> for Bytes {
    fn from(text: String) -> Self {
        Self(text.into_bytes())
    }
}

impl Serialize for Bytes {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(1))?;
        match std::str::from_utf8(&self.0) {
            Ok(text) => map.serialize_entry("text", text)?,
            Err(_) => map.serialize_entry("base64", &format_args!("{}", Base64(&self.0)))?,
        }
        map.end()
    }
}

impl JsonSchema for Bytes {
    fn schema_name() -> Cow<'static, str> {
        "Bytes".into()
    }

    fn schema_id() -> Cow<'static, str> {
        "board_cli::Bytes".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Bytes, such as a file's contents: text when they are valid UTF-8, and base64 otherwise.",
            "type": "object",
            "properties": {
                "text": {
                    "description": "The bytes, which are valid UTF-8, as text.",
                    "type": "string",
                },
                "base64": {
                    "description": "The bytes, which are not valid UTF-8, in standard base64 with padding (RFC 4648).",
                    "type": "string",
                    "contentEncoding": "base64",
                },
            },
            "oneOf": [
                { "required": ["text"] },
                { "required": ["base64"] },
            ],
            "additionalProperties": false,
        })
    }
}

/// The standard base64 alphabet of RFC 4648.
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding, written in chunks without allocating a string.
struct Base64<'a>(&'a [u8]);

impl fmt::Display for Base64<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const PIECE: usize = 1024;
        let mut piece = [0_u8; PIECE];
        for bytes in self.0.chunks(PIECE / 4 * 3) {
            let mut written = 0;
            for group in bytes.chunks(3) {
                let first = group[0];
                let second = group.get(1).copied().unwrap_or(0);
                let third = group.get(2).copied().unwrap_or(0);
                let joined = (u32::from(first) << 16) | (u32::from(second) << 8) | u32::from(third);
                piece[written] = ALPHABET[((joined >> 18) & 0x3f) as usize];
                piece[written + 1] = ALPHABET[((joined >> 12) & 0x3f) as usize];
                piece[written + 2] = if group.len() > 1 {
                    ALPHABET[((joined >> 6) & 0x3f) as usize]
                } else {
                    b'='
                };
                piece[written + 3] = if group.len() > 2 {
                    ALPHABET[(joined & 0x3f) as usize]
                } else {
                    b'='
                };
                written += 4;
            }
            if let Ok(chunk) = std::str::from_utf8(&piece[..written]) {
                f.write_str(chunk)?;
            }
        }
        Ok(())
    }
}

/// Renders a batch whose text form prints raw bytes per answered item, under a
/// `==> <key> <==` header when more than one key was asked for, while JSON mode
/// delegates directly to crumbkit.
pub(super) fn render_batch<R: Row, K: fmt::Display>(
    printer: Printer,
    document: Document<Batch<R, Refused>>,
    keys: &[K],
    items: Vec<Result<R, Refused>>,
    bytes_of: impl Fn(&R) -> &[u8],
    notes: Vec<Note>,
) -> Output {
    if printer.json() {
        let mut batch = Batch::new(keys);
        for item in items {
            batch.push(item);
        }
        return printer.noted(document, batch, notes);
    }

    let headers = keys.len() > 1;
    let mut stdout = Vec::new();
    let mut written = 0_usize;
    let mut batch = Batch::new(keys);
    let mut first_error = None;
    for (index, item) in items.into_iter().enumerate() {
        match item {
            Ok(row) => {
                if written > 0 {
                    stdout.push(b'\n');
                }
                if headers {
                    let header = match keys.get(index) {
                        Some(key) => {
                            format!("==> {} <==\n", board_model::escaped(&key.to_string()))
                        }
                        None => format!("==> (index {index}) <==\n"),
                    };
                    stdout.extend_from_slice(header.as_bytes());
                }
                stdout.extend_from_slice(bytes_of(&row));
                written += 1;
                batch.push(Ok(row));
            }
            Err(refused) => {
                if first_error.is_none() {
                    first_error = Some(refused.0.code.as_str().to_owned());
                }
                batch.push(Err(refused));
            }
        }
    }

    let lines: Vec<String> = notes
        .into_iter()
        .map(|(Note::Text(line) | Note::Always(line))| line)
        .collect();
    let batch = if lines.is_empty() {
        batch
    } else {
        batch.note(Lines::new(lines))
    };

    // Let crumbkit format all batch failures (with key/index, recovery, code)
    // and notes onto stderr, while discarding its tabular stdout.
    let mut stderr = Vec::new();
    let code = crumbkit::finish_to(
        &mut Sink::new(std::io::sink(), &mut stderr),
        printer.view,
        document,
        Ok::<_, Refused>(batch),
    );
    Output {
        stdout,
        stderr,
        code,
        error: first_error,
    }
}
