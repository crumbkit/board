//! `board.run` on the host's side: the declared program, its arguments
//! filled from the code's placeholders, started through `Host::run` with no
//! shell, and its exit and output as the `(out, err)` pair the code gets
//! (docs/plugins/starlark.md, Programs).

use std::ffi::OsString;
use std::time::{Duration, Instant};

use board_model::{Code, Fields, Refusal as BoardRefusal};
use board_plugin::child::{Exited, ProcessError};
use board_plugin::{Declaration, Programs, Runs};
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

/// How long the program may run: its declared timeout, and no later than
/// the ceiling of the run that asked, else Board's default ceiling.
fn deadline(declared: &Declaration) -> Duration {
    let left = ceiling().map(|at| at.saturating_duration_since(Instant::now()));
    match (declared.timeout, left) {
        (Some(timeout), Some(left)) => timeout.min(left),
        (Some(timeout), None) => timeout,
        (None, Some(left)) => left,
        (None, None) => MAX_DEADLINE,
    }
}

/// The answer to `board.run(programs.<attribute>, ...)` for the plugin
/// `plugin` declaring `programs`. Every program runs without gitleaks'
/// config variables, as the trusted gitleaks must, and `board` runs in the
/// calling board's root unless its declaration names a directory, so it
/// reads that board. The answer is `[out, null]` with the exit and output,
/// `[null, error]` when the program could not start or passed its timeout,
/// or the refusal that ends the run, when the attribute is no declared
/// program or the placeholders do not fill it.
pub(super) fn ran(
    host: &dyn Host,
    (plugin, programs): (&str, Option<&Programs>),
    (attribute, given, stdin): (&str, &Map<String, Value>, Option<&str>),
) -> Result<Value, Refusal> {
    let Some((name, declared)) = programs.and_then(|programs| programs.attribute(attribute)) else {
        return Err(refused(
            Code::PluginUndeclaredProgram,
            format!("{plugin} declares no program {attribute}"),
        ));
    };
    let filled = declared.fill(given).map_err(|error| {
        let mut refusal = refused(
            Code::PluginProgramInput,
            format!("board.run of the program {name}: {error}"),
        );
        let placeholder = json!(error.placeholder());
        refusal.fields.insert("placeholder".to_owned(), placeholder);
        refusal
    })?;
    let input = stdin.unwrap_or_default().as_bytes();
    let deadline = deadline(declared);
    let settings = host.settings();
    let (shown, exited) = match &declared.runs {
        Runs::Program(program) => {
            let path = match program.as_str() {
                BOARD => (settings.environment.get("BOARD_BIN"))
                    .map(|path| path.to_string_lossy().into_owned()),
                GITLEAKS => host.gitleaks(),
                other => Some(other.to_owned()),
            };
            let Some(path) = path else {
                let message =
                    format!("Board knows no trusted path for {program}, so {name} cannot start");
                return Ok(board_failed(Code::PluginProgramFailed, &message));
            };
            let root = match program.as_str() {
                BOARD => host.board_root(),
                _ => None,
            };
            let run = Run {
                program: &path,
                arguments: &filled.arguments,
                directory: filled.directory.as_deref().or(root),
                input,
                deadline,
                added: &[],
            };
            (program.to_string(), host.run_hiding(&run, &HIDDEN))
        }
        Runs::Agent(variable) => {
            let value = (settings.environment.get(variable.as_str())).map(OsString::from);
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
    Ok(match exited {
        Ok(Exited {
            code,
            stdout,
            stderr,
        }) => json!([{
            "exit": code,
            "stdout": String::from_utf8_lossy(&stdout),
            "stderr": String::from_utf8_lossy(&stderr),
        }, null]),
        Err(ProcessError::NotStarted { source }) => board_failed(
            Code::PluginProgramFailed,
            &format!("{shown}, which {name} runs, cannot start: {source}"),
        ),
        Err(ProcessError::TooLarge { limit, .. }) => board_failed(
            Code::PluginProgramFailed,
            &format!("{shown}, which {name} runs, wrote more than {limit} bytes and was stopped"),
        ),
        Err(ProcessError::Timeout { .. }) => board_failed(
            Code::PluginProgramTimeout,
            &format!(
                "{shown}, which {name} runs, ran past {} seconds and was stopped",
                deadline.as_secs_f64()
            ),
        ),
    })
}
