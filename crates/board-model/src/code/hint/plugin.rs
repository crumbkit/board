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
            "Board replaces a built-in plugin's schemas itself on the plugin's next call unless a record needs the board's copy; for a plugin installed in a plugins directory, run `board plugin enable {plugin}`, which replaces the board's copy"
        ),
        Code::PluginSchemaNewer => format!(
            "a newer Board wrote the board's copy of the {plugin} plugin's schema; install that Board or a later one"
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
            "the runs plugin reads suite runs and does not write them. Write the run as a `runs/run/v1` on stdin to `board put --new --var suite=<name>`, which prints its path, then link it from its change with `board workflow next --change /changes/<name> --stay --link run=<path>`".to_owned()
        }
        Code::CheckPluginNotRun => format!(
            "run `board plugin findings`, which runs the {plugin} plugin's check and keeps what it reports, so that `board check` shows it until the board or the plugin changes"
        ),
        Code::PluginBadInput => format!(
            "give the input as the flags that `board call {plugin}.{0} -h` lists, or as JSON on stdin that matches the capability's `inputSchema`; `board plugin find --capability {0} --json` shows the schema",
            capability()?
        ),
        _ => return None,
    })
}

/// The hint for a plugin that ran past one of its limits.
pub(super) fn limit(code: Code) -> &'static str {
    match code {
        Code::PluginTimeout => {
            "the plugin ran past its time limit, 30 seconds unless its capability's `timeout` in plugin.json sets another; narrow its input or report it to the plugin's author"
        }
        Code::PluginTooLarge => {
            "the plugin wrote more than 16 MiB; narrow its input or report it to the plugin's author"
        }
        _ => "plugins called each other too deeply; look for a plugin that calls itself",
    }
}

/// The hint for an installed plugin's check that `board check` did not run,
/// when the plugin is not named.
pub(super) const fn not_run() -> &'static str {
    "run `board plugin findings`, which runs each installed plugin's check and keeps what it reports, so that `board check` shows it until the board or the plugin changes"
}
