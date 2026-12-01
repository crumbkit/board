//! A record's stable opaque id, assigned at its first write and kept across
//! renames and moves (docs/architecture/records/ids.md).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::code::Code;
use crate::record::{CONFIG_TYPE, RecordType};

mod board;
pub use board::{BOARD_ID_KEY, BoardId, BoardIdError};

/// The key a record holds its id under: beside `$type` at the top of a JSON
/// record, and in a Markdown record's frontmatter.
pub const ID_KEY: &str = "$id";

/// How many characters an id has: 26 of Crockford's base32, 130 bits, of
/// which the first two are zero.
pub const ID_CHARS: usize = 26;

/// Crockford's base32 alphabet in lower case: the digits and the letters
/// other than i, l, o and u.
const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// A record's id: 128 bits, drawn at random when Board first writes the
/// record, spelled as 26 lowercase Crockford base32 characters. It holds no
/// title, path or time. Only the canonical spelling reads, so two ids are
/// equal exactly when their text is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RecordId(String);

impl RecordId {
    /// The id that spells `bits`.
    pub fn from_bits(bits: u128) -> Self {
        let text = (0..ID_CHARS)
            .rev()
            .map(|at| {
                let digit = (bits >> (at * 5)) & 0x1f;
                char::from(ALPHABET[usize::try_from(digit).unwrap_or_default()])
            })
            .collect();
        Self(text)
    }

    /// The id that spells the 16 bytes `bytes`, read big-endian.
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self::from_bits(u128::from_be_bytes(bytes))
    }

    /// The 128 bits this id spells.
    pub fn bits(&self) -> u128 {
        (self.0.bytes()).fold(0, |bits, byte| {
            (bits << 5) | u128::from(digit(byte).unwrap_or(0))
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The value of one character of the alphabet.
fn digit(byte: u8) -> Option<u8> {
    let at = ALPHABET.iter().position(|letter| *letter == byte)?;
    u8::try_from(at).ok()
}

impl TryFrom<String> for RecordId {
    type Error = IdError;

    fn try_from(text: String) -> Result<Self, IdError> {
        let canonical = text.len() == ID_CHARS
            && text.bytes().all(|byte| digit(byte).is_some())
            // 130 bits hold 128 only when the first character is under 8.
            && text.as_bytes()[0] <= b'7';
        if canonical {
            Ok(Self(text))
        } else {
            Err(IdError::Malformed {
                found: Value::String(text),
            })
        }
    }
}

impl FromStr for RecordId {
    type Err = IdError;

    fn from_str(text: &str) -> Result<Self, IdError> {
        Self::try_from(text.to_owned())
    }
}

impl From<RecordId> for String {
    fn from(id: RecordId) -> Self {
        id.0
    }
}

impl fmt::Display for RecordId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// An `$id` that is not an id.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error(
        "`$id` {found} is not a record id: an id is 26 lowercase Crockford base32 characters, the first 0 to 7"
    )]
    Malformed { found: Value },
}

impl IdError {
    pub fn code(&self) -> Code {
        match self {
            Self::Malformed { .. } => Code::IdMalformed,
        }
    }
}

/// Whether a record of `record_type` carries an id. Every record does
/// except a board's configuration, `.board/board.json`.
pub fn takes_id(record_type: &RecordType) -> bool {
    record_type.as_str() != CONFIG_TYPE
}

/// The JSON record `bytes` hold, read as [`crate::parse_json`] reads it, with its
/// `$id` left out, as `classify` leaves it out of a record's value. A
/// reader that parses a stored record's blob into a type that denies
/// unknown fields, such as a repo record or an effect, reads it through
/// this, so that a record a board whose ids are on gave an id still reads
/// as its type. A malformed `$id` is left out too; `check` reports it.
pub fn record_without_id(bytes: &[u8]) -> Result<Value, crate::JsonError> {
    let mut value = crate::parse_json(bytes)?;
    if let Some(object) = value.as_object_mut() {
        object.remove(ID_KEY);
    }
    Ok(value)
}

/// Takes `$id` out of `value`, a record's top level, and reads it: `None`
/// when there is none.
pub fn take_id(value: &mut Value) -> Result<Option<RecordId>, IdError> {
    let Some(found) = value
        .as_object_mut()
        .and_then(|object| object.remove(ID_KEY))
    else {
        return Ok(None);
    };
    match found {
        Value::String(text) => RecordId::try_from(text).map(Some),
        found => Err(IdError::Malformed { found }),
    }
}

/// `value`, a record's top level without `$id`, with `id` put back.
pub fn with_id(mut value: Value, id: Option<&RecordId>) -> Value {
    if let (Some(id), Some(object)) = (id, value.as_object_mut()) {
        object.insert(ID_KEY.to_owned(), Value::String(id.to_string()));
    }
    value
}

#[cfg(test)]
mod tests;
