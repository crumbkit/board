//! How a built-in plugin's host opens the board again to ask the owner, or
//! to read the owner's answer, as `board decide` does.

use std::path::Path;

use board_model::{Code, Fields, Refusal};
use board_plugin::Target;

use super::{Hosted, opened};
use crate::Board;
use crate::known::{self, KnownBoards};

impl Hosted<'_> {
    /// Opens the board again asking as the plugin, or with `named` as the
    /// plugin `capability` names, with the personal board and signing
    /// `board decide` reads.
    pub(super) fn asking(&self, capability: &str, named: bool) -> Result<Board, Box<Refusal>> {
        let Ok(Target::Named { plugin: owner, .. }) = capability.parse() else {
            let message = format!(
                "the capability {capability:?} to decide must be `<plugin>.<capability>`, such as review.comment"
            );
            let refusal = Refusal::new(Code::CliUsage, message, &Fields::default());
            return Err(Box::new(refusal.with_hint(
                "name the capability as the plugin's name, a dot and the capability, as `board decide --capability` takes it",
            )));
        };
        let plugin = if named { Ok(owner) } else { self.plugin() };
        let plugin = plugin.map_err(|error| Box::new(error.refusal()))?;
        let default = KnownBoards::default();
        let known = self.plugins.known.unwrap_or(&default);
        let home = self.board.repositories().home().map(Path::to_path_buf);
        let asker = known::asker(
            Some(plugin),
            Some(known),
            home,
            self.plugins.signing.clone(),
        )?;
        let mut board = self.again().map_err(|error| Box::new(opened(&error)))?;
        board.ask_as(asker);
        Ok(board)
    }
}
