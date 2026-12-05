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
        Code::PluginRunFailed => format!(
            "fix the plugin's starlark code at the line the message gives, then run `board plugin check --name {plugin}`"
        ),
        Code::PluginCodeExists => format!(
            "edit the board's copy, which `board get /plugins/{plugin}/plugin` shows, or remove /plugins/{plugin}/ and copy it again"
        ),
        Code::PluginUndeclaredWrite => format!(
            "declare the type in the `writes` of the plugin's record, which `board get /plugins/{plugin}/plugin` shows, or write under /plugins/{plugin}/data/"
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
            "the plugin's starlark code ran past its deadline, up to 30 seconds of evaluation, or its whole call past its ceiling, counting the host's answers and the programs it ran, which is 30 seconds unless its capability's timeout sets up to an hour; narrow its input or ask the host fewer times, or raise its capability's timeout"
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
        Code::PluginRunDepth => {
            "the plugin's starlark code wrote a value nested more than 128 levels deep, as its output, a record, a call's input or a refusal's fields; flatten it, such as into a list of rows"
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
        Code::PluginPrinted => {
            "the plugin's starlark code printed this line; read it as the plugin's note"
        }
        Code::PluginCustomised => {
            "the board holds its own copy of the plugin's starlark code; `board plugin list` shows its blob, and removing /plugins/<name>/ runs the shipped code again"
        }
        Code::PluginUndeclaredProgram => {
            "the plugin's starlark code passed board.run something other than programs.<name>; declare the program in the plugin's plugin.json under programs and pass programs.<name>"
        }
        Code::PluginProgramInput => {
            "the plugin's starlark code filled a program's placeholders wrongly; give each placeholder its declaration in plugin.json names, once, of its kind: an absolute path, a whole number, or a string its pattern matches whole"
        }
        Code::PluginProgramFailed => {
            "a program the plugin's starlark code runs could not start; install it where PATH finds it, or set the variable an agent declaration names to its argv"
        }
        Code::PluginProgramTimeout => {
            "a program the plugin's starlark code runs passed its timeout and was stopped; raise the declaration's timeout in plugin.json, or give the program less to do"
        }
        Code::PluginNeedsMissing => {
            "the plugin needs another plugin this board does not enable, so its starlark code may fail; run `board plugin enable` with each plugin the warning names"
        }
        _ => "run `board plugin list` to see each plugin's starlark code and its blob",
    }
}
