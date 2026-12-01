//! `changes/signed-rounds/v1`, whether a board's owner checks need signed
//! approval rounds.

use board_plugin::shape::{Record, Tag, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a board keeps its `changes/signed-rounds/v1`.
pub(crate) const SIGNED_ROUNDS_PATH: &str = "/settings/signed-rounds";

/// Whether a board's owner checks need signed rounds: `on`, so they count
/// an answer or a decision only when a round the owner signed names it or a
/// signed `changes.approve` followed it, or `off`, so they also count an
/// answer whose `written_by` or `by.person` is set and a decision whose
/// `by.person` is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Switch {
    On,
    Off,
}

impl Switch {
    /// The word the record and the command's output give.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// `changes/signed-rounds/v1`: whether the board's owner checks need signed
/// approval rounds.
///
/// It lives at `/settings/signed-rounds`, and `changes signed-rounds
/// --state` writes it once the owner approves with Touch ID. Without it,
/// and without an approval of the owner's that says on, the board is off.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SignedRoundsRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub(crate) tag: Tag<Self>,
    /// Whether owner checks need signed rounds.
    pub(crate) state: Switch,
    /// When the owner was asked; the newest approval by this time decides.
    #[schemars(with = "Timestamp")]
    pub(crate) set: String,
}

impl Record for SignedRoundsRecord {
    const TYPE: &'static str = "changes/signed-rounds/v1";
}
