//! The machine label, the second segment of every join's path, which
//! board-ops reads (`board_ops::machine`) so that the notes `board upgrade`
//! writes name the same machine.

use board_ops::{Host, MACHINE_FILE, PluginError, printed_by};

use crate::board::refusal;

/// The variable that names the machine, the first source.
pub(crate) const VARIABLE: &str = board_ops::MACHINE_VARIABLE;

#[cfg(test)]
pub(crate) use board_ops::machine_label as label;

/// This machine's label, as `board_ops::machine` reads it through `host`:
/// its variables, and the programs it runs. With no label, it is
/// `places::machine::unnamed`.
pub(crate) fn read(host: &dyn Host) -> Result<String, PluginError> {
    let environment = &host.settings().environment.0;
    let variable = |name: &str| {
        (environment.iter())
            .find(|(each, _)| each == name)
            .map(|(_, value)| value.to_string_lossy().into_owned())
    };
    let printed = |program: &str, arguments: &[&str], succeeded: bool| {
        printed_by(&|run| host.run(run).ok(), program, arguments, succeeded)
    };
    board_ops::machine(&variable, &printed).ok_or_else(|| {
        refusal(
            "places::machine::unnamed",
            format!(
                "no source names this machine with a label of a to z, 0 to 9 and -: \
                 {VARIABLE} is unset or blank, ~/{MACHINE_FILE} holds no name, and scutil and \
                 hostname gave none"
            ),
            &[],
        )
    })
}
