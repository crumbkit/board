//! A board's own id, written once in the `min_board` of its settings
//! (docs/architecture/records/ids/board.md).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::RecordId;

/// The key a board's id is held under in `min_board`.
pub const BOARD_ID_KEY: &str = "board_id";

/// A board's id: 128 random bits spelled as a [`RecordId`] is, 26
/// lowercase Crockford base32 characters. It holds no name, path or time,
/// and every clone of the board holds the same one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BoardId(RecordId);

impl BoardId {
    /// The id that spells the 16 bytes `bytes`, read big-endian.
    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(RecordId::from_bytes(bytes))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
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
        match RecordId::try_from(text.clone()) {
            Ok(id) => Ok(Self(id)),
            Err(_) => Err(BoardIdError { found: text }),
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
        id.0.into()
    }
}

impl fmt::Display for BoardId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}
