//! A board's own id, written once in the `min_board` of its settings
//! (docs/architecture/records/board-id.md).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// The key a board's id is held under in `min_board`.
pub const BOARD_ID_KEY: &str = "board_id";

/// How many characters an id has: 26 of Crockford's base32, 130 bits, of
/// which the first two are zero.
const ID_CHARS: usize = 26;

/// Crockford's base32 alphabet in lower case: the digits and the letters
/// other than i, l, o and u.
const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// A board's id: 128 random bits spelled as 26 lowercase Crockford base32
/// characters. It holds no name, path or time, and every clone of the board
/// holds the same one. Only the canonical spelling reads, so two ids are
/// equal exactly when their text is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BoardId(String);

impl BoardId {
    /// The id that spells the 16 bytes `bytes`, read big-endian.
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        let bits = u128::from_be_bytes(bytes);
        let text = (0..ID_CHARS)
            .rev()
            .map(|at| {
                let digit = (bits >> (at * 5)) & 0x1f;
                char::from(ALPHABET[usize::try_from(digit).unwrap_or_default()])
            })
            .collect();
        Self(text)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Text that is not a board id.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "`board_id` {found:?} is not a board id: a board id is 26 lowercase Crockford base32 characters, the first 0 to 7"
)]
pub struct BoardIdError {
    pub found: String,
}

impl TryFrom<String> for BoardId {
    type Error = BoardIdError;

    fn try_from(text: String) -> Result<Self, BoardIdError> {
        let canonical = text.len() == ID_CHARS
            && text.bytes().all(|byte| ALPHABET.contains(&byte))
            // 130 bits hold 128 only when the first character is under 8.
            && text.as_bytes()[0] <= b'7';
        if canonical {
            Ok(Self(text))
        } else {
            Err(BoardIdError { found: text })
        }
    }
}

impl FromStr for BoardId {
    type Err = BoardIdError;

    fn from_str(text: &str) -> Result<Self, BoardIdError> {
        Self::try_from(text.to_owned())
    }
}

impl From<BoardId> for String {
    fn from(id: BoardId) -> Self {
        id.0
    }
}

impl fmt::Display for BoardId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests;
