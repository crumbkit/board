//! The `Board-Plugin:` trailer that traces a commit to the plugin
//! whose writes it holds (docs/plugins/starlark.md, Writes).

use board_model::{ObjectId, PluginName};

use crate::board::Board;

/// The plugin whose starlark code caused a commit: its name and the blob of its
/// source. The commit gives it as `Board-Plugin: <name>@<blob>` in its
/// trailer block, so a reader of history can tell which version of which
/// plugin's code wrote a record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginTrailer {
    pub name: PluginName,
    pub blob: ObjectId,
}

impl PluginTrailer {
    /// The trailer's key.
    pub const TRAILER: &'static str = "Board-Plugin";

    /// The trailer's line.
    pub fn line(&self) -> String {
        format!("{}: {}@{}", Self::TRAILER, self.name, self.blob)
    }

    /// `message` with this trailer as its last line: in the trailer block
    /// that ends the message when there is one, such as a `Board-Bulk:`
    /// line, else after a blank line. A message that already ends with it
    /// is kept.
    pub fn mark(&self, message: &str) -> String {
        let line = self.line();
        let last = message.lines().last().unwrap_or_default();
        if last == line {
            return message.to_owned();
        }
        let in_block = message.contains("\n\n") && last.starts_with("Board-");
        let gap = if in_block { "\n" } else { "\n\n" };
        format!("{message}{gap}{line}")
    }
}

impl Board {
    /// `message` with this board's `Board-Bulk:` trailer, then its
    /// `Board-Plugin:` trailer, for each it has.
    pub(crate) fn marked(&self, message: &str) -> String {
        let message = match &self.writing.bulk {
            Some(bulk) => bulk.mark(message),
            None => message.to_owned(),
        };
        match &self.writing.traced {
            Some(code) => code.mark(&message),
            None => message,
        }
    }
}
