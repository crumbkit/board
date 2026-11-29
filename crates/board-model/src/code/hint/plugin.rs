//! The hints for a plugin code that names the plugin.

use crate::{Code, Fields};

/// The hint for a `plugin` code that names the plugin.
pub(super) fn plugin(code: Code, fields: &Fields) -> Option<String> {
    let plugin = fields.plugin.as_ref()?;
    let capability = || fields.capability.as_ref();
    Some(match code {
        Code::PluginNotEnabled => format!(
            "run `board plugin enable {plugin}`, which writes the schemas the plugin ships and adds it to `plugins` in `.board/board.json`"
        ),
        Code::PluginSchemaDiffers => format!(
            "run `board upgrade apply`, which enables every plugin whose schemas the board holds older once each machine's Board allows it; `board plugin enable {plugin}` replaces this one plugin's copy"
        ),
        Code::PluginSchemaNewer => format!(
            "a newer Board wrote the board's copy of the {plugin} plugin's schema; run `board upgrade check`, which prints the step that installs it"
        ),
        Code::PluginAmbiguous => format!(
            "name the plugin as well, as in `board call {plugin}.{0}`; `board plugin find --capability {0}` lists the plugins that offer it",
            capability()?
        ),
        Code::PluginDuplicate => format!(
            "remove the installed copy, the directory `$XDG_DATA_HOME/board/plugins/{plugin}`; this Board has the plugin built in"
        ),
        // `runs run` and `runs record` are guesses at writing a suite run,
        // which is a record put like any other.
        Code::PluginNoCapability
            if plugin.as_str() == "runs"
                && matches!(capability()?.as_str(), "run" | "record") =>
        {
            "the runs plugin reads suite runs and does not write them. Write the run as a `runs/run/v1` on stdin to `board put --new --var suite=<name>`, which prints its path, then attach it to its change with `board changes attach --path /changes/<name> --ref <path>`".to_owned()
        }
        Code::PluginBadInput => format!(
            "give the input as the flags that `board call {plugin}.{0} -h` lists, or as JSON on stdin that matches the capability's `inputSchema`; `board plugin find --capability {0} --json` shows the schema",
            capability()?
        ),
        _ => return None,
    })
}
