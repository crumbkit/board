//! `board.run` on the host's side: the declared program, its arguments
//! filled from the code's placeholders, started through `Host::run` with no
//! shell, and its exit and output as the `(out, err)` pair the code gets
//! (docs/plugins/starlark.md, Programs). `board.run_each` runs one program
//! per map of placeholders, together.

use std::ffi::OsString;
use std::fmt::Display;
use std::path::Path;
use std::time::{Duration, Instant};

use board_model::{CapabilityName, Code, Fields, Refusal as BoardRefusal};
use board_plugin::process::{Exited, ProcessError};
use board_plugin::{Declaration, Filled, Programs, Runs};
use board_plugin_runtime::{MAX_DEADLINE, Refusal, ceiling};
use serde_json::{Map, Value, json};

use super::served::refusal;
use crate::Host;
use crate::agent::Agent;
use crate::gitleaks::HIDDEN;
use crate::host::Run;

/// The program that runs the running Board, which `BOARD_BIN` names.
const BOARD: &str = "board";
/// The secret scanner, which runs from its trusted path and never from `PATH`.
const GITLEAKS: &str = "gitleaks";

/// Board's refusal with `code` as the code sees it.
fn refused(code: Code, message: String) -> Refusal {
    refusal(&BoardRefusal::new(code, message, &Fields::default()))
}

/// `(None, error)`: the program did not give an exit, for the reason `code`
/// and `message` say.
fn failed(code: &str, message: &str, hint: Option<&str>) -> Value {
    json!([null, {"code": code, "message": message, "hint": hint}])
}

/// `(None, error)` with Board's `code` and its hint.
fn board_failed(code: Code, message: &str) -> Value {
    failed(code.as_str(), message, Some(&code.hint(&Fields::default())))
}

/// Which limit stops a program that runs too long.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limit {
    /// The program's own declared `timeout`, which the code is told of as
    /// `program_timeout`.
    Declared,
    /// The time left before the call's ceiling, past which the call ends
    /// with `run_deadline`.
    Call,
}

/// How long the program may run, and which limit that is: its `declared`
/// timeout when that ends before the time `left` before the call's
/// ceiling, else the time left, else Board's default ceiling.
fn limit(declared: Option<Duration>, left: Option<Duration>) -> (Duration, Limit) {
    match (declared, left) {
        (Some(timeout), Some(left)) if timeout < left => (timeout, Limit::Declared),
        (Some(_) | None, Some(left)) => (left, Limit::Call),
        (Some(timeout), None) => (timeout, Limit::Declared),
        (None, None) => (MAX_DEADLINE, Limit::Call),
    }
}

/// [`limit`] for `declared` in the run that asked.
fn deadline(declared: &Declaration) -> (Duration, Limit) {
    let left = ceiling().map(|at| at.saturating_duration_since(Instant::now()));
    limit(declared.timeout, left)
}

/// What a program `shown`, which `name` runs, gives the code when it ran
/// past `deadline`: `program_timeout` when its own timeout stopped it, or
/// the refusal that ends the call, writing nothing, when the call's
/// ceiling did.
fn timed_out(
    shown: &str,
    name: impl Display,
    (deadline, limit): (Duration, Limit),
) -> Result<Value, Refusal> {
    match limit {
        Limit::Declared => Ok(board_failed(
            Code::PluginProgramTimeout,
            &format!(
                "{shown}, which {name} runs, ran past {} seconds and was stopped",
                deadline.as_secs_f64()
            ),
        )),
        Limit::Call => Err(refused(
            Code::PluginRunDeadline,
            format!(
                "the plugin's call ran past its ceiling, counting the time the host took to answer: \
                 {shown}, which {name} runs, was stopped after {} ms",
                deadline.as_millis()
            ),
        )),
    }
}

/// The program `programs` declares as `attribute`, with its declared name,
/// or the refusal that ends the run.
fn declared<'a>(
    plugin: &str,
    programs: Option<&'a Programs>,
    attribute: &str,
) -> Result<(&'a CapabilityName, &'a Declaration), Refusal> {
    programs
        .and_then(|programs| programs.attribute(attribute))
        .ok_or_else(|| {
            refused(
                Code::PluginUndeclaredProgram,
                format!("{plugin} declares no program {attribute}"),
            )
        })
}

/// `declared`'s arguments and directory filled from `given`, or the refusal
/// that ends the run.
fn filled(
    name: &CapabilityName,
    declared: &Declaration,
    given: &Map<String, Value>,
) -> Result<Filled, Refusal> {
    declared.fill(given).map_err(|error| {
        let mut refusal = refused(
            Code::PluginProgramInput,
            format!("board.run of the program {name}: {error}"),
        );
        let placeholder = json!(error.placeholder());
        refusal.fields.insert("placeholder".to_owned(), placeholder);
        refusal
    })
}

/// The path `program` runs from: the running Board for `board`, the trusted
/// gitleaks for `gitleaks`, else the name, found on `PATH`. None when Board
/// knows no trusted path for it.
fn path_of(host: &dyn Host, program: &str) -> Option<String> {
    match program {
        BOARD => (host.settings().environment.get("BOARD_BIN"))
            .map(|path| path.to_string_lossy().into_owned()),
        GITLEAKS => host.gitleaks(),
        other => Some(other.to_owned()),
    }
}

/// The refusal-free answer for a program that never started because Board
/// knows no trusted path for `program`.
fn untrusted(program: &str, name: &CapabilityName) -> Value {
    let message = format!("Board knows no trusted path for {program}, so {name} cannot start");
    board_failed(Code::PluginProgramFailed, &message)
}

/// The directory a declared program runs in: the one its declaration
/// names, else for `board` the calling board's root, so it reads that
/// board, else none.
fn directory_of<'a>(host: &'a dyn Host, program: &str, filled: &'a Filled) -> Option<&'a Path> {
    let root = match program {
        BOARD => host.board_root(),
        _ => None,
    };
    filled.directory.as_deref().or(root)
}

/// The answer to `board.run(programs.<attribute>, ...)` for the plugin
/// `plugin` declaring `programs`. Every program runs without gitleaks'
/// config variables, as the trusted gitleaks must, and `board` runs in the
/// calling board's root unless its declaration names a directory, so it
/// reads that board. The answer is `[out, null]` with the exit and output,
/// `[null, error]` when the program could not start or passed its own
/// timeout, or the refusal that ends the run, when the attribute is no
/// declared program, the placeholders do not fill it, or the call's
/// ceiling stopped the program.
pub(super) fn ran(
    host: &dyn Host,
    (plugin, programs): (&str, Option<&Programs>),
    (attribute, given, stdin): (&str, &Map<String, Value>, Option<&str>),
) -> Result<Value, Refusal> {
    let (name, declared) = declared(plugin, programs, attribute)?;
    let filled = filled(name, declared, given)?;
    let input = stdin.unwrap_or_default().as_bytes();
    let (deadline, limit) = deadline(declared);
    let (shown, exited) = match &declared.runs {
        Runs::Program(program) => {
            let Some(path) = path_of(host, program.as_str()) else {
                return Ok(untrusted(program.as_str(), name));
            };
            let run = Run {
                program: &path,
                arguments: &filled.arguments,
                directory: directory_of(host, program.as_str(), &filled),
                input,
                deadline,
                added: &[],
            };
            (program.to_string(), host.run_hiding(&run, &HIDDEN))
        }
        Runs::Agent(variable) => {
            let value = (host.settings().environment.get(variable.as_str())).map(OsString::from);
            let agent = match Agent::named(plugin, variable.as_str(), value.as_ref()) {
                Ok(agent) => agent,
                Err(error) => {
                    return Ok(failed(&error.code, &error.message, error.hint.as_deref()));
                }
            };
            // Only the variable is named: the argv may hold a credential.
            let shown = format!("the agent {} names", variable.as_str());
            (shown, agent.run_hiding(host, input, deadline, &HIDDEN))
        }
    };
    answer(&shown, name, (deadline, limit), exited)
}

/// The answer to `board.run_each(programs.<attribute>, inputs)`: one
/// `[out, err]` per map of placeholders in `inputs`, in their order, each
/// as [`ran`] answers it with no stdin. Every input is filled first, so a
/// refusal ends the run before any program starts. A program runs through
/// [`Host::run_each_hiding`], which Board's host runs together; an agent
/// runs once per input in turn. When the call's ceiling stops any of the
/// programs, the call ends with `run_deadline`, writing nothing.
pub(super) fn ran_each(
    host: &dyn Host,
    (plugin, programs): (&str, Option<&Programs>),
    attribute: &str,
    inputs: &[Map<String, Value>],
) -> Result<Value, Refusal> {
    let (name, declared) = declared(plugin, programs, attribute)?;
    let each = (inputs.iter())
        .map(|given| filled(name, declared, given))
        .collect::<Result<Vec<_>, _>>()?;
    let Runs::Program(program) = &declared.runs else {
        let answers = (inputs.iter())
            .map(|given| ran(host, (plugin, programs), (attribute, given, None)))
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(Value::Array(answers));
    };
    let Some(path) = path_of(host, program.as_str()) else {
        return Ok(Value::Array(vec![
            untrusted(program.as_str(), name);
            each.len()
        ]));
    };
    let (deadline, limit) = deadline(declared);
    let runs: Vec<Run<'_>> = (each.iter())
        .map(|filled| Run {
            program: &path,
            arguments: &filled.arguments,
            directory: directory_of(host, program.as_str(), filled),
            input: &[],
            deadline,
            added: &[],
        })
        .collect();
    let shown = program.to_string();
    let answers = (host.run_each_hiding(&runs, &HIDDEN).into_iter())
        .map(|exited| answer(&shown, name, (deadline, limit), exited))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Array(answers))
}

/// `[out, null]` for a program `shown` that exited, `[null, error]` for
/// one that could not start, wrote too much or ran past its own timeout,
/// or the refusal that ends the call when the call's ceiling stopped it.
fn answer(
    shown: &str,
    name: &CapabilityName,
    deadline: (Duration, Limit),
    exited: Result<Exited, ProcessError>,
) -> Result<Value, Refusal> {
    match exited {
        Ok(Exited {
            code,
            stdout,
            stderr,
        }) => Ok(json!([{
            "exit": code,
            "stdout": String::from_utf8_lossy(&stdout),
            "stderr": String::from_utf8_lossy(&stderr),
        }, null])),
        Err(ProcessError::NotStarted { source }) => Ok(board_failed(
            Code::PluginProgramFailed,
            &format!("{shown}, which {name} runs, cannot start: {source}"),
        )),
        Err(ProcessError::TooLarge { limit, .. }) => Ok(board_failed(
            Code::PluginProgramFailed,
            &format!("{shown}, which {name} runs, wrote more than {limit} bytes and was stopped"),
        )),
        Err(ProcessError::Timeout { .. }) => timed_out(shown, name, deadline),
    }
}

#[cfg(test)]
mod tests;
