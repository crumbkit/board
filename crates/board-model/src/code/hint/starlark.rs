//! The hints for the codes of a plugin's starlark code, its `board plugin`
//! commands and their warnings (docs/plugins/starlark.md).

use crate::{Code, Fields};

/// The hint for `code`, one of the starlark codes, with the plugin in
/// `fields` filled in, when the hint names a command for that plugin.
pub(super) fn filled(code: Code, fields: &Fields) -> Option<String> {
    let plugin = fields.plugin.as_ref()?;
    Some(match code {
        Code::PluginCodeInvalid => format!(
            "fix the plugin's record or main.star at the line the message gives, then run `board plugin check --name {plugin}`"
        ),
        Code::PluginCodeDeep => format!(
            "split the deepest expression at the line the message gives into named steps, then run `board plugin check --name {plugin}`"
        ),
        Code::PluginRunFailed => format!(
            "fix the plugin's starlark code at the line the message gives, then run `board plugin check --name {plugin}`"
        ),
        Code::PluginCodeExists => format!(
            "edit the board's copy, which `board get /plugins/{plugin}/plugin` shows, or remove /plugins/{plugin}/ and copy it again"
        ),
        Code::PluginUndeclaredWrite => format!(
            "declare the type in the `writes` of the plugin's record, which `board get /plugins/{plugin}/plugin` shows, or write under /plugins/{plugin}/data/"
        ),
        Code::PluginWriteCall => format!(
            "the lower tier calls only read-only capabilities; the owner can approve the plugin with board plugin review --name {plugin}"
        ),
        _ => return None,
    })
}

/// The generic hint for `code`, one of the starlark codes.
pub(super) fn starlark(code: Code) -> &'static str {
    match code {
        Code::PluginCodeInvalid => {
            "fix the plugin's record or main.star at the line the message gives, then check it with board plugin check"
        }
        Code::PluginCodeMissing => {
            "run `board plugin list` to see the plugins with starlark code; board plugin copy copies the code a built-in plugin ships"
        }
        Code::PluginCodeExists => {
            "edit the board's copy, or remove /plugins/<name>/ and copy it again with board plugin copy"
        }
        Code::PluginRunMemory => {
            "the plugin's starlark code used more than its 64 MiB heap; narrow its input or read fewer records"
        }
        Code::PluginRunDeadline => {
            "the plugin's starlark code ran past its deadline, or its whole call past 30 seconds counting the host's answers; narrow its input or ask the host fewer times, or raise its capability's timeout up to 30 seconds"
        }
        Code::PluginRunFailed => {
            "fix the plugin's starlark code at the line the message gives, then check it with board plugin check"
        }
        Code::PluginRunOutput => {
            "the plugin's starlark code returned more than 16 MiB of JSON; return less, such as a count or a page of records"
        }
        Code::PluginRunHostData => {
            "the plugin's starlark code was handed more than 32 MiB; read fewer records, such as with `type` or `under`"
        }
        Code::PluginRunWrites => {
            "the plugin's starlark code queued more than 1,000 writes; write fewer records in one call"
        }
        Code::PluginCodeDeep => {
            "the plugin's starlark code nests more than 100 levels of brackets, operators and indented blocks; split the deepest expression at the line the message gives into named steps, then check it with board plugin check"
        }
        Code::PluginParserUnavailable => {
            "the machine could not start the thread that parses a plugin's starlark code, which reserves 256 MiB of address space; the code is not at fault, so run the command again once fewer board processes run, or raise the process's address-space limit"
        }
        Code::PluginRunDepth => {
            "the plugin's starlark code wrote or printed a value nested more than 128 levels deep; flatten it, such as into a list of rows"
        }
        Code::PluginRunCustomised => {
            "board plugin run runs only a board's own plugin, and this one customises a built-in plugin; run the built-in plugin's capability with board call, which runs the board's copy"
        }
        Code::PluginProtected => {
            "a plugin's starlark code never reads or writes under .board/, /effects/ or /orders/; read and write records elsewhere"
        }
        Code::PluginUndeclaredWrite => {
            "declare the type in the `writes` of the plugin's record at /plugins/<name>/plugin, or write under /plugins/<name>/data/"
        }
        Code::PluginWriteCall => {
            "the lower tier calls only read-only capabilities; the owner can approve the plugin with board plugin review"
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
