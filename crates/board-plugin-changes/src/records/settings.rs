//! `changes/settings/v1`, the changes plugin's settings for one board.

use std::num::NonZeroU32;

use board_plugin::shape::{Record, Tag};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a board keeps its `changes/settings/v1`.
pub(crate) const SETTINGS_PATH: &str = "/settings/changes";

/// `changes/settings/v1`: how the changes plugin behaves in one board.
///
/// It lives at `/settings/changes`. Without it, the plugin uses its
/// defaults.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct SettingsRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub(crate) tag: Tag<Self>,
    /// The most active changes of a kind in build per repository before a
    /// move into build needs a reason.
    pub(crate) wip_limit: NonZeroU32,
}

impl Record for SettingsRecord {
    const TYPE: &'static str = "changes/settings/v1";
}
