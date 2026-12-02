//! A board's `min_board`, the oldest Board that may write it, as this
//! Board reads it (docs/architecture/writes/minimum.md).

use std::fmt;

use board_model::{BOARD_ID_KEY, BoardId};
use board_tree::WriteGate;
use serde::{Deserialize, Deserializer};

use super::{Built, Running, STAMPS_FROM, Version, install};

/// A board's `min_board`: the oldest Board that may write it. It is a
/// version string (`"0.4.0"`), a UTC timestamp (`"2026-11-13T10:00:00Z"`),
/// or an object with `version`, `built` and `board_id`, any one or more,
/// and `ids`, a boolean that turns the board's record ids on when it is
/// true. `board_id` is the board's own id, written once
/// (docs/architecture/records/ids/board.md); a malformed one is read as a
/// value this Board cannot read. A Board older on a count that is named is
/// refused; a build with no date is judged by the version alone. Any other
/// value, such as a key or a string form a newer Board introduced, is one
/// this Board cannot read, so it refuses to write the board and still reads
/// it. A Board from before `ids` or `board_id` reads every `min_board` that
/// names it so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MinBoard(Reading);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Reading {
    Named {
        version: Option<Version>,
        built: Option<Built>,
        ids: bool,
        board_id: Option<BoardId>,
    },
    Unreadable(String),
}

/// The counts a readable `min_board` names.
type Named = (Option<Version>, Option<Built>, bool, Option<BoardId>);

impl MinBoard {
    /// The version this `min_board` names, if it names one.
    pub(crate) fn version(&self) -> Option<Version> {
        match &self.0 {
            Reading::Named { version, .. } => *version,
            Reading::Unreadable(_) => None,
        }
    }

    /// Whether this Board can read this `min_board`.
    pub(crate) fn readable(&self) -> bool {
        matches!(self.0, Reading::Named { .. })
    }

    /// Whether every Board this `min_board` admits as a writer tolerates a
    /// schema stamped by a newer release.
    pub(crate) fn admits_stamps(&self) -> bool {
        self.version().is_some_and(|floor| floor >= STAMPS_FROM)
    }

    /// Whether this `min_board` holds `"ids": true`, which turns the
    /// board's record ids on whatever date it names.
    pub(crate) fn ids(&self) -> bool {
        matches!(&self.0, Reading::Named { ids: true, .. })
    }

    /// The board's id this `min_board` holds, if it holds one.
    pub(crate) fn board_id(&self) -> Option<&BoardId> {
        match &self.0 {
            Reading::Named { board_id, .. } => board_id.as_ref(),
            Reading::Unreadable(_) => None,
        }
    }

    /// This `min_board` as `board upgrade check` names it: the floor, or
    /// that it names none, and the board's id when it holds one.
    pub(crate) fn described(&self) -> String {
        let floor = self.to_string();
        let floor = if floor.is_empty() {
            "no version or build date".to_owned()
        } else {
            floor
        };
        match self.board_id() {
            Some(id) => format!("{floor}; board id {id}"),
            None => floor,
        }
    }

    /// What this `min_board` makes of writes by `running`, if anything.
    pub(crate) fn gate(&self, running: &Running) -> Option<WriteGate> {
        let (version, built) = match &self.0 {
            Reading::Unreadable(detail) => {
                return Some(WriteGate::Unreadable {
                    detail: detail.clone(),
                });
            }
            Reading::Named { version, built, .. } => (version, built),
        };
        let old_version = version.filter(|min| running.version < *min);
        let old_build = match (built, running.built) {
            (Some(min), Some(built)) if built < *min => Some(*min),
            _ => None,
        };
        if old_version.is_some() || old_build.is_some() {
            return Some(WriteGate::TooOld {
                min_board: self.to_string(),
                running: running.to_string(),
                install: install(running, old_version, old_build),
            });
        }
        match (built, running.built) {
            (Some(min), None) => Some(WriteGate::Unchecked {
                note: format!(
                    "this Board has no build date, so it cannot check the build date {min} that this board's `min_board` names, and it wrote the board anyway; build it from a git checkout, or set SOURCE_DATE_EPOCH or BOARD_BUILD_COMMIT, so that it embeds one"
                ),
            }),
            _ => None,
        }
    }
}

impl fmt::Display for MinBoard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Reading::Named { version, built, .. } = &self.0 else {
            return write!(f, "a `min_board` this Board cannot read");
        };
        let mut parts = Vec::new();
        if let Some(version) = version {
            parts.push(format!("version {version} or newer"));
        }
        if let Some(built) = built {
            parts.push(format!("a build dated {built} or later"));
        }
        write!(f, "{}", parts.join(" and "))
    }
}

impl<'de> Deserialize<'de> for MinBoard {
    /// Never fails on a value: one this Board cannot read, a malformed
    /// `board_id` included, is kept as such, so the board still opens for
    /// reads.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        Ok(Self(match read(&value) {
            Ok((version, built, ids, board_id)) => Reading::Named {
                version,
                built,
                ids,
                board_id,
            },
            Err(detail) => Reading::Unreadable(detail),
        }))
    }
}

/// The version, the build date and the board id `value` names, and whether
/// it turns ids on, or why it names none of the three.
fn read(value: &serde_json::Value) -> Result<Named, String> {
    use serde_json::Value;
    match value {
        Value::String(text) => match (text.parse::<Version>(), text.parse::<Built>()) {
            (Ok(version), _) => Ok((Some(version), None, false, None)),
            (_, Ok(built)) => Ok((None, Some(built), false, None)),
            _ => Err(format!(
                "{text:?} is neither a version (major.minor.patch, such as 0.4.0) nor an RFC 3339 UTC timestamp (such as 2026-11-13T00:00:00Z)"
            )),
        },
        Value::Object(pair) => {
            if let Some(key) = pair
                .keys()
                .find(|key| !matches!(key.as_str(), "version" | "built" | "ids" | BOARD_ID_KEY))
            {
                return Err(format!(
                    "the key {key:?} is not one of `version`, `built`, `ids` and `board_id`"
                ));
            }
            let text = |key: &str| match pair.get(key) {
                None => Ok(None),
                Some(Value::String(text)) => Ok(Some(text)),
                Some(_) => Err(format!("`{key}` is not a string")),
            };
            let version = text("version")?.map(|text| text.parse()).transpose()?;
            let built = text("built")?.map(|text| text.parse()).transpose()?;
            let ids = match pair.get("ids") {
                None => false,
                Some(Value::Bool(ids)) => *ids,
                Some(_) => return Err("`ids` is not true or false".to_owned()),
            };
            let board_id = match pair.get(BOARD_ID_KEY) {
                None => None,
                Some(Value::String(text)) => Some(
                    text.parse()
                        .map_err(|error: board_model::BoardIdError| error.to_string())?,
                ),
                Some(other) => {
                    return Err(board_model::BoardIdError {
                        found: other.to_string(),
                    }
                    .to_string());
                }
            };
            if version.is_none() && built.is_none() && board_id.is_none() {
                return Err("it names neither a version, a build date nor a board id".to_owned());
            }
            Ok((version, built, ids, board_id))
        }
        _ => Err("it is neither a string nor an object".to_owned()),
    }
}
