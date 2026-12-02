//! The hints for the codes of a plugin's starlark code, its `board plugin`
//! commands and their warnings (docs/plugins/starlark.md).

use crate::Code;

/// The generic hint for `code`, one of the starlark codes.
pub(super) fn starlark(code: Code) -> &'static str {
    match code {
        Code::PluginCodeInvalid => {
            "fix the plugin's record or main.star at the line the message gives, then run `board plugin check --name <name>`"
        }
        Code::PluginCodeMissing => {
            "run `board plugin list` to see the plugins with starlark code, or `board plugin copy --name <name>` to copy the code a built-in plugin ships"
        }
        Code::PluginCodeExists => {
            "edit the board's copy, or remove /plugins/<name>/ and run `board plugin copy --name <name>` again"
        }
        Code::PluginRunMemory => {
            "the plugin's starlark code used more than its 64 MiB heap; narrow its input or read fewer records"
        }
        Code::PluginRunDeadline => {
            "the plugin's starlark code ran past its deadline; narrow its input, or raise its capability's timeout up to 30 seconds"
        }
        Code::PluginRunFailed => {
            "fix the plugin's starlark code at the line the message gives, then run `board plugin check --name <name>`"
        }
        Code::PluginRunOutput => {
            "the plugin's starlark code returned no dict, or one over 16 MiB; return a smaller dict"
        }
        Code::PluginRunHostData => {
            "the plugin's starlark code was handed more than 32 MiB; read fewer records, such as with `type` or `under`"
        }
        Code::PluginRunWrites => {
            "the plugin's starlark code queued more than 1,000 writes; write fewer records in one call"
        }
        Code::PluginRunCustomised => {
            "`board plugin run` runs only a board's own plugin, and this one customises a built-in plugin; run the built-in plugin's capability with `board call <plugin>.<capability>`, which runs the board's copy"
        }
        Code::PluginProtected => {
            "a plugin's starlark code never reads or writes under .board/, /effects/ or /orders/; read and write records elsewhere"
        }
        Code::PluginUndeclaredWrite => {
            "declare the type in the `writes` of the plugin's record at /plugins/<name>/plugin, or write under /plugins/<name>/data/"
        }
        Code::PluginWriteCall => {
            "the lower tier calls only read-only capabilities; ask the owner to approve the plugin with `board plugin review --name <name>`"
        }
        Code::PluginPrinted => {
            "the plugin's starlark code printed this line; read it as the plugin's note"
        }
        Code::PluginCustomised => {
            "the board holds its own copy of the plugin's starlark code; `board plugin list` shows its tier, and removing /plugins/<name>/ runs the shipped code again"
        }
        _ => "run `board plugin list` to see each plugin's starlark code and its tier",
    }
}
