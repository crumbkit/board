//! Plugin commands: the words that run a plugin's capabilities as
//! `board <plugin> <capability>` (docs/plugins.md, Plugin commands).

use board_plugin::{Installed, Manifest};

use crate::Board;

impl Board {
    /// The manifest of each built-in plugin this board enables, whose name
    /// and alias run its capabilities, in name order.
    pub fn aliases(&self) -> Vec<Manifest> {
        self.aliased(self.offered())
    }

    /// The manifests among `offered` that [`Board::aliases`] keeps.
    pub(crate) fn aliased(&self, offered: Vec<Installed>) -> Vec<Manifest> {
        let enabled = &self.config().plugins;
        (offered.into_iter())
            .map(|installed| installed.manifest)
            .filter(|manifest| manifest.enabling(enabled).is_some())
            .collect()
    }
}
