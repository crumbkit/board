//! Who writes in this run: the plugin `BOARD_PLUGIN` names, if any, which
//! may not write where only a person does.

use board_model::{Code, Fields, PluginName, Refusal};
use board_ops::{Asker, EffectError};

use crate::config::Context;

/// Refuses, under `BOARD_PLUGIN`, `board <command>`: a write the put check
/// does not cover, which only a person runs. `None` without a plugin.
pub(crate) fn from_plugin(context: &Context, command: &str) -> Option<Box<Refusal>> {
    let plugin = match plugin(context) {
        Ok(plugin) => plugin?,
        Err(refusal) => return Some(refusal),
    };
    let error = EffectError::FromPlugin {
        plugin,
        path: None,
        what: format!("run board {command}"),
    };
    Some(Box::new(error.refusal()))
}

/// Who writes in this run, and how the writes are scanned for credentials.
/// A `BOARD_PLUGIN` that is not a plugin's name refuses.
pub(crate) fn asker(context: &Context) -> Result<Asker, Box<Refusal>> {
    Ok(Asker {
        plugin: plugin(context)?,
        credentials: crate::run::credentials(context),
    })
}

/// The plugin `BOARD_PLUGIN` names, refused unless it is a plugin's name.
fn plugin(context: &Context) -> Result<Option<PluginName>, Box<Refusal>> {
    let Some(name) = &context.environment.plugin else {
        return Ok(None);
    };
    let variable = board_plugin::PLUGIN_VARIABLE;
    let Some(named) = name.to_str().and_then(|name| name.parse().ok()) else {
        let message = format!(
            "{variable} is {:?}, which is not a plugin's name",
            name.to_string_lossy()
        );
        let hint = format!(
            "set {variable} to the plugin's name, lowercase ASCII letters, digits and hyphens such as tasks, or unset it to run as the owner"
        );
        let refusal = Refusal::new(Code::ConfigInvalid, message, &Fields::default());
        return Err(Box::new(refusal.with_hint(hint)));
    };
    Ok(Some(named))
}
