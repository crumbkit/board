//! A board's `min_board`, the oldest Board that may write it, as this
//! Board reads it (docs/architecture/writes/minimum.md).

use board_model::{BOARD_ID_KEY, BoardId};
use board_tree::WriteGate;
use serde::{Deserialize, Deserializer};

use super::{BREW_STEP, Running, Version};

/// A board's `min_board`: an object with `version`, the oldest Board that may
/// write the board, `board_id`, the board's own id, written once
/// (docs/architecture/records/board-id.md), or both. Any other value, such as
/// a string, an unknown key or a malformed `board_id`, is one this Board
/// cannot read, so it refuses to write the board and still reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinBoard(Reading);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Reading {
    Named {
        version: Option<Version>,
        board_id: Option<BoardId>,
    },
    Unreadable(String),
}

impl MinBoard {
    /// The board's id this `min_board` holds, if it holds one.
    pub(crate) fn board_id(&self) -> Option<&BoardId> {
        match &self.0 {
            Reading::Named { board_id, .. } => board_id.as_ref(),
            Reading::Unreadable(_) => None,
        }
    }

    /// Why this Board cannot read this `min_board`, when it cannot.
    pub(crate) fn unreadable(&self) -> Option<&str> {
        match &self.0 {
            Reading::Named { .. } => None,
            Reading::Unreadable(detail) => Some(detail),
        }
    }

    /// What this `min_board` makes of writes by `running`, if anything.
    pub(crate) fn gate(&self, running: &Running) -> Option<WriteGate> {
        match &self.0 {
            Reading::Unreadable(detail) => Some(WriteGate::Unreadable {
                detail: detail.clone(),
            }),
            Reading::Named { version, .. } => version
                .filter(|floor| running.version < *floor)
                .map(|floor| WriteGate::TooOld {
                    min_board: format!("version {floor} or newer"),
                    running: running.to_string(),
                    install: format!(
                        "install a release of version {floor} or newer (README.md, \"Installing a release\"): `{BREW_STEP}`"
                    ),
                }),
        }
    }
}

impl<'de> Deserialize<'de> for MinBoard {
    /// Never fails on a value: one this Board cannot read, a malformed
    /// `board_id` included, is kept as such, so the board still opens for
    /// reads.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(Self(read(&value).unwrap_or_else(Reading::Unreadable)))
    }
}

/// The version and the board id `value` names, or why this Board cannot read
/// it.
fn read(value: &serde_json::Value) -> Result<Reading, String> {
    use serde_json::Value;
    let Value::Object(pair) = value else {
        return Err(format!("{value} is not an object"));
    };
    if let Some(key) = (pair.keys()).find(|key| !matches!(key.as_str(), "version" | BOARD_ID_KEY)) {
        return Err(format!(
            "the key {key:?} is not one of `version` and `board_id`"
        ));
    }
    let version = match pair.get("version") {
        None => None,
        Some(Value::String(text)) => Some(text.parse()?),
        Some(_) => return Err("`version` is not a string".to_owned()),
    };
    let malformed = |error: board_model::BoardIdError| error.to_string();
    let board_id = match pair.get(BOARD_ID_KEY) {
        None => None,
        Some(Value::String(text)) => Some(text.parse().map_err(malformed)?),
        Some(other) => {
            let found = other.to_string();
            return Err(malformed(board_model::BoardIdError { found }));
        }
    };
    if version.is_none() && board_id.is_none() {
        return Err("it names neither a version nor a board id".to_owned());
    }
    Ok(Reading::Named { version, board_id })
}
