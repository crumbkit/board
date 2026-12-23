//! The plugins built into a Board, and how a board takes them.

use std::cell::OnceCell;
use std::fmt;

use super::Plugin;
use crate::Board;

/// The plugins built into a Board.
#[derive(Clone, Copy, Default)]
pub struct BuiltIn(pub &'static [&'static dyn Plugin]);

impl fmt::Debug for BuiltIn {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.0.iter().map(|plugin| plugin.manifest().name))
            .finish()
    }
}

impl BuiltIn {
    /// The name of each plugin built in.
    pub(crate) fn names(&self) -> Vec<String> {
        (self.0.iter())
            .map(|plugin| plugin.manifest().name.to_string())
            .collect()
    }
}

impl Board {
    /// Builds `plugins` into this board's calls, ahead of installed ones.
    pub fn build_in(&mut self, plugins: &'static [&'static dyn Plugin]) {
        self.built_in = BuiltIn(plugins);
        self.built_in_names = OnceCell::new();
    }
}
