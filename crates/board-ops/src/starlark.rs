//! A plugin's starlark code (docs/plugins/starlark.md): shipped in the
//! binary by a built-in plugin, or held in a board as a `board/plugin/v1`
//! record at `/plugins/<name>/plugin` beside its source at
//! `/plugins/<name>/main.star`. board-plugin-code runs it in the owner tier
//! or the lower one; this module finds it, gives it a host, and commits
//! what it queued.

mod commands;
mod hosting;
mod load;
mod record;
mod run;
mod served;

pub use board_plugin_code::Tier;
pub use commands::{CodeChecked, CodeRan, Coded, Copied};
pub use hosting::Hosting;
pub use load::{
    Loaded, Origin as CodeOrigin, Shipped, in_board, record_path, shipped_code, shown, source_path,
    tier, writes,
};
pub use record::{Capability as CodeCapability, PluginRecord};
pub use run::{Offered, Ran, run, run_shipped};

#[cfg(test)]
mod tests;
