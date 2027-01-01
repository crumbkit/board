//! Plugin commands: the words that run a plugin's capabilities as
//! `board <plugin> <capability>` (docs/plugins.md, Plugin commands).

use board_model::PluginName;
use board_plugin::{Installed, Manifest};

use crate::Board;
use crate::plugins::offered_of;

impl Board {
    /// The manifest of each plugin this board enables (including board-local
    /// folder plugins), whose name and alias run its capabilities, in name order.
    pub fn aliases(&self) -> Vec<Manifest> {
        let resolved = self.resolved_plugins();
        let enabled = self.effective_enabled(&resolved);
        Self::aliased(offered_of(&resolved), &enabled)
    }

    /// The manifests among `offered` enabled by `enabled` that [`Board::aliases`] keeps.
    pub(crate) fn aliased(offered: Vec<Installed>, enabled: &[PluginName]) -> Vec<Manifest> {
        (offered.into_iter())
            .map(|installed| installed.manifest)
            .filter(|manifest| manifest.enabling(enabled).is_some())
            .collect()
    }
}
