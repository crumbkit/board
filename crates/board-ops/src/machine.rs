//! The machine label: the name of the machine Board runs on, as a slug.
//! Places names each join's path with it, and `upgrade` names each note it
//! writes with it. It is read from the sources the personal board's runbook
//! script reads, in the same order, and made into a slug the same way, so
//! both print the same label.

use std::iter::once_with;
use std::path::Path;
use std::time::Duration;

use crate::host::{Run, Settings};

/// How long `scutil` or `hostname` may take to answer.
const SECONDS: u64 = 10;

/// The variable that names the machine, the first source.
pub const MACHINE_VARIABLE: &str = "BOARD_MACHINE";

/// The file whose first line names the machine, under `HOME`.
pub const MACHINE_FILE: &str = ".config/board/machine";

/// Runs a program with its arguments and gives what it printed on stdout,
/// or none when it did not run or, when the third argument asks for a zero
/// exit, exited otherwise.
pub(crate) type Printed<'a> = &'a dyn Fn(&str, &[&str], bool) -> Option<String>;

/// The label the first source that names anything gives, or none when no
/// source names anything or that name makes no valid label. Each source is
/// trimmed, and a blank one names nothing, so the next is read. The name is
/// lower-cased, each run of other characters than `a` to `z` and `0` to
/// `9` becomes `-`, and a `-` at either end is dropped. A label matches
/// `^[a-z0-9][a-z0-9-]*$`.
pub fn machine_label(sources: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let name = (sources.into_iter())
        .flatten()
        .map(|text| text.trim().to_owned())
        .find(|text| !text.is_empty())?;
    let mut slug = String::new();
    for character in name.to_lowercase().chars() {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    (!slug.is_empty()).then(|| slug.to_owned())
}

/// This machine's label: `BOARD_MACHINE`, else the first line of
/// `$HOME/.config/board/machine`, else `scutil --get LocalHostName`, else
/// `hostname -s`. `variable` reads a variable, and `printed` runs a program
/// with its arguments and gives what it printed on stdout, or none when it
/// did not run or, when its third argument asks for a zero exit, exited
/// otherwise. A later source is read only when every earlier one names
/// nothing. None when no source names a label.
pub fn machine(variable: &dyn Fn(&str) -> Option<String>, printed: Printed<'_>) -> Option<String> {
    // Each source is read only when `machine_label` asks for it.
    let sources = once_with(|| variable(MACHINE_VARIABLE))
        .chain(once_with(|| {
            variable("HOME").and_then(|home| first_line(&Path::new(&home).join(MACHINE_FILE)))
        }))
        .chain(once_with(|| {
            printed("scutil", &["--get", "LocalHostName"], true)
        }))
        .chain(once_with(|| printed("hostname", &["-s"], false)));
    machine_label(sources)
}

/// [`machine`] read from `settings`' variables, running each program with
/// them.
pub fn machine_in(settings: &Settings) -> Option<String> {
    let variable = |name: &str| {
        (settings.environment.get(name)).map(|value| value.to_string_lossy().into_owned())
    };
    let printed = |program: &str, arguments: &[&str], succeeded: bool| {
        printed_by(
            &|run| settings.run_hidden(run, &[]).ok(),
            program,
            arguments,
            succeeded,
        )
    };
    machine(&variable, &printed)
}

/// What `program` printed on stdout when `run` ran it, or none when it did
/// not run, or when `succeeded` asks for a zero exit and it exited otherwise.
pub fn printed_by(
    run: &dyn Fn(&Run<'_>) -> Option<board_plugin::child::Exited>,
    program: &str,
    arguments: &[&str],
    succeeded: bool,
) -> Option<String> {
    let arguments: Vec<String> = arguments.iter().map(|each| (*each).to_owned()).collect();
    let exited = run(&Run {
        program,
        arguments: &arguments,
        directory: None,
        input: b"",
        deadline: Duration::from_secs(SECONDS),
        added: &[],
    })?;
    if succeeded && exited.code != Some(0) {
        return None;
    }
    Some(String::from_utf8_lossy(&exited.stdout).into_owned())
}

/// The first line of the file at `path`, or none when it cannot be read.
fn first_line(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().next().map(str::to_owned)
}
