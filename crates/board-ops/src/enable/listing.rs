//! The `plugins` list in `.board/board.json` after `plugin enable`
//! (docs/plugins/calling/commands.md, Renamed plugins).

use board_model::PluginName;
use board_plugin::Manifest;

/// The `plugins` that `.board/board.json` lists once `name` enables the
/// plugin of `manifest`, or `None` when the list stays as it is. A board
/// that lists the plugin under no name gets `name` appended. Given the
/// plugin's own name, on a board that lists only former names, the first
/// former-name entry is replaced in place and the others are dropped, so
/// the board lists the plugin once and stops reaching it by a former name.
/// Given a former name, or on a board that lists the plugin's own name, the
/// list stays.
pub(crate) fn listing(
    manifest: &Manifest,
    name: &PluginName,
    listed: &[PluginName],
) -> Option<Vec<PluginName>> {
    match manifest.enabling(listed) {
        None => Some(listed.iter().chain([name]).cloned().collect()),
        Some(entry) if entry != name && manifest.name == *name => {
            let former = |one: &PluginName| manifest.former_names.contains(one);
            let first = listed.iter().position(former)?;
            let kept = listed.iter().enumerate().filter_map(|(at, one)| {
                if at == first {
                    Some(name)
                } else {
                    (!former(one)).then_some(one)
                }
            });
            Some(kept.cloned().collect())
        }
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests;
