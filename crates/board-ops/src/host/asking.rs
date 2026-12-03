//! How a built-in plugin's host opens the board again to ask the owner, or
//! to read the owner's answer, as `board decide` does.

use std::path::Path;

use board_model::{Code, Fields, LogicalPath, PluginName, Refusal};
use board_plugin::Target;

use super::{Hosted, opened};
use crate::Board;
use crate::effects::{DecideReport, Shown};
use crate::known::{self, KnownBoards};

impl Hosted<'_> {
    /// Opens the board again asking as `plugin`, else as the calling
    /// plugin, with the personal board and signing `board decide` reads.
    pub(super) fn asking(
        &self,
        capability: &str,
        plugin: Option<&PluginName>,
    ) -> Result<Board, Box<Refusal>> {
        if !matches!(capability.parse(), Ok(Target::Named { .. })) {
            let message = format!(
                "the capability {capability:?} to decide must be `<plugin>.<capability>`, such as review.comment"
            );
            let refusal = Refusal::new(Code::CliUsage, message, &Fields::default());
            return Err(Box::new(refusal.with_hint(
                "name the capability as the plugin's name, a dot and the capability, as `board decide --capability` takes it",
            )));
        }
        let plugin = match plugin {
            Some(plugin) => plugin.clone(),
            None => self.plugin().map_err(|error| Box::new(error.refusal()))?,
        };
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

    /// [`crate::Host::decided`]: the owner's answer to the effect the
    /// calling plugin asked and to the one the running built-in asked, when
    /// that is another plugin, as inside a call another plugin's call
    /// makes. Both are read before either counts, so a refusal of either
    /// refuses, and else the calling plugin's approval, then the running
    /// built-in's, is found. The calling plugin is the one `BOARD_PLUGIN`
    /// names when it is set, which the caller chooses, so the caller
    /// chooses whose answer is read, the plugin `capability` names
    /// included; every approval found is still the owner's signature over
    /// the same plugin, op, path, board and content.
    pub(super) fn answered(
        &self,
        capability: &str,
        path: &LogicalPath,
        shown: Option<&Shown>,
    ) -> Result<Option<DecideReport>, Box<Refusal>> {
        let answer = |plugin: Option<&PluginName>| {
            let asked = self.asking(capability, plugin)?;
            let found = asked.decided_capability(capability, path, shown);
            found.map_err(|error| Box::new(error.refusal()))
        };
        let calling = answer(None)?;
        let running = match &self.plugin {
            Ok(plugin) if *plugin == self.running => None,
            _ => answer(Some(&self.running))?,
        };
        Ok(calling.or(running))
    }
}
