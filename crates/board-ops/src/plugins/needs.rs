//! `board::plugin::needs_missing`: the warning that a plugin's manifest
//! `needs` a plugin the board does not enable (docs/plugins/starlark.md,
//! Shipped folders). Nothing is refused.

use board_model::{Code, PluginName};

use super::{PluginEntry, PluginListReport, PluginState};

/// Whether `plugin` is the plugin `name` names, by its name or a former one.
fn reached(plugin: &PluginEntry, name: &PluginName) -> bool {
    plugin.name == name.as_str()
        || matches!(&plugin.state, PluginState::Installed(manifest) if manifest.former_names.contains(name))
}

impl PluginListReport {
    /// One warning line for each enabled plugin, or for `enabling` alone
    /// when given, whose manifest needs a plugin the board does not enable,
    /// naming each one and the command that enables it. `enabling` counts
    /// as enabled, since `plugin enable` has just enabled it.
    pub fn needs_missing(&self, enabling: Option<&PluginName>) -> Vec<String> {
        let enabled = |name: &PluginName| {
            enabling == Some(name)
                || (self.plugins.iter()).any(|plugin| plugin.enabled && reached(plugin, name))
        };
        let checked = (self.plugins.iter()).filter(|plugin| match enabling {
            Some(name) => reached(plugin, name),
            None => plugin.enabled,
        });
        let mut lines = Vec::new();
        for plugin in checked {
            let PluginState::Installed(manifest) = &plugin.state else {
                continue;
            };
            let missing: Vec<&PluginName> = (manifest.needs.iter())
                .filter(|need| !enabled(need))
                .collect();
            if missing.is_empty() {
                continue;
            }
            let names: Vec<&str> = missing.iter().map(|name| name.as_str()).collect();
            let commands: Vec<String> = (names.iter())
                .map(|name| format!("`board plugin enable {name}`"))
                .collect();
            lines.push(format!(
                "{}: {} needs {}, which this board does not enable, so its code may fail; run {}",
                Code::PluginNeedsMissing.as_str(),
                manifest.name,
                names.join(", "),
                commands.join(" and "),
            ));
        }
        lines
    }
}
