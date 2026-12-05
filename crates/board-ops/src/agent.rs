//! A clean-context model agent: the argv a person names in a variable, given
//! a prompt on stdin. A built-in plugin starts one through this module,
//! which starts it with `Host::run`.

use std::ffi::OsString;
use std::time::Duration;

use board_plugin::child::{Exited, ProcessError};
use serde_json::{Map, Value};

use crate::host::{Host, PluginError, Run};

/// The variable that holds the argv of the agent that runs a change, as a
/// JSON array of strings. `agent` in the known boards file gives it a
/// default, which the variable overrides.
pub const AGENT_VARIABLE: &str = "BOARD_AGENT";
/// How much of the agent's stdout or stderr an error carries.
pub const TAIL: usize = 4096;

/// The agent `variable` names for `plugin`, as its argv.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub plugin: String,
    pub variable: String,
    pub argv: Vec<String>,
}

impl Agent {
    /// The agent whose argv `value`, the value of `variable`, holds as a
    /// JSON array of strings, or `<plugin>::agent::not_set` or `invalid`.
    pub fn named(
        plugin: &str,
        variable: &str,
        value: Option<&OsString>,
    ) -> Result<Self, PluginError> {
        let Some(value) = value else {
            return Err(refused(
                plugin,
                "not_set",
                format!(
                    "{variable} is not set; set it to the agent's argv as a JSON array of strings, \
                     as README.md shows"
                ),
                [("variable", Value::from(variable))],
            ));
        };
        let text = value.to_string_lossy();
        let parsed: Option<Vec<String>> = serde_json::from_str(&text).ok();
        // An argument may be empty, as in `--tools ""`; the program may not.
        match parsed {
            Some(argv) if argv.first().is_some_and(|program| !program.is_empty()) => Ok(Self {
                plugin: plugin.to_owned(),
                variable: variable.to_owned(),
                argv,
            }),
            // The value is not quoted, since a person may have put a
            // credential in it.
            _ => Err(refused(
                plugin,
                "invalid",
                format!(
                    "{variable} is not a JSON array of strings whose first names a program; set it \
                     to one, such as [\"claude\", \"-p\"]"
                ),
                [("variable", Value::from(variable))],
            )),
        }
    }

    /// The agent's exit and output, given `prompt` on stdin in a new empty
    /// directory with the host's variables, through `Host::run`, stopped
    /// after `timeout` as [`Agent::ask`] says.
    pub fn run(
        &self,
        host: &dyn Host,
        prompt: &[u8],
        timeout: Duration,
    ) -> Result<Exited, ProcessError> {
        self.run_hiding(host, prompt, timeout, &[])
    }

    /// [`Agent::run`] without the variables `hidden` names, as
    /// [`Host::run_hiding`] drops them.
    pub fn run_hiding(
        &self,
        host: &dyn Host,
        prompt: &[u8],
        timeout: Duration,
        hidden: &[&str],
    ) -> Result<Exited, ProcessError> {
        let run = Run {
            program: &self.argv[0],
            arguments: &self.argv[1..],
            directory: None,
            input: prompt,
            deadline: timeout,
            added: &[],
        };
        host.run_hiding(&run, hidden)
    }

    /// What the agent printed on stdout, given `prompt` on stdin in a new
    /// empty directory with the host's variables, through `Host::run`.
    ///
    /// `hint` is what to try first when the agent runs past `timeout`, such
    /// as "shorten the part or the rubric". The empty directory holds no
    /// project settings or MCP servers. The agent leads its own process
    /// group, which is killed when the agent exits, after `timeout`, or when
    /// Board gets SIGINT, SIGTERM or SIGHUP, so neither the agent nor a
    /// process it started outlives the call.
    pub fn ask(
        &self,
        host: &dyn Host,
        prompt: &str,
        timeout: Duration,
        hint: &str,
    ) -> Result<String, PluginError> {
        let program = &self.argv[0];
        let Exited {
            code,
            stdout,
            stderr,
        } = match self.run(host, prompt.as_bytes(), timeout) {
            Ok(exited) => exited,
            // Only the program is named: the arguments may hold a credential.
            Err(ProcessError::NotStarted { source }) => {
                return Err(refused(
                    &self.plugin,
                    "not_started",
                    format!(
                        "the agent {program:?} cannot be started: {source}; change {}",
                        self.variable
                    ),
                    [("program", Value::from(program.as_str()))],
                ));
            }
            // Board keeps no stdout of a stopped process, so unlike the
            // Python runner this refusal carries no stdout tail.
            Err(ProcessError::Timeout { .. }) => {
                let seconds = timeout.as_secs_f64();
                return Err(refused(
                    &self.plugin,
                    "timeout",
                    format!(
                        "the agent {program:?} ran past {seconds} seconds and was stopped; {hint}, \
                         or make the agent {} names answer sooner",
                        self.variable
                    ),
                    [("seconds", Value::from(seconds))],
                ));
            }
            Err(ProcessError::TooLarge { limit, stderr }) => {
                return Err(refused(
                    &self.plugin,
                    "failed",
                    format!(
                        "the agent {program:?} printed more than {limit} bytes and was stopped; \
                         change {}",
                        self.variable
                    ),
                    [
                        ("exit", Value::Null),
                        ("stderr", Value::from(tail_of(&stderr))),
                    ],
                ));
            }
        };
        let stdout = String::from_utf8_lossy(&stdout).into_owned();
        if code != Some(0) {
            let stderr = tail_of(&stderr);
            let short = |text: &str| tail(text.trim(), 200).to_owned();
            let exit = code.map_or_else(|| "on a signal".to_owned(), |code| code.to_string());
            return Err(refused(
                &self.plugin,
                "failed",
                format!(
                    "the agent {program:?} exited {exit}; its stdout ends: {}; its stderr ends: {}",
                    short(&stdout),
                    short(&stderr)
                ),
                [
                    ("exit", Value::from(code)),
                    ("stderr", Value::from(stderr)),
                    ("stdout", Value::from(tail(&stdout, TAIL))),
                ],
            ));
        }
        Ok(stdout)
    }
}

/// The file name of `program`, an agent's `argv[0]`, when it is a slug
/// such as `claude`, so a record can name the program without its path or
/// arguments; else none.
pub fn program_name(program: &str) -> Option<String> {
    let name = std::path::Path::new(program).file_name()?.to_str()?;
    let slug = !name.is_empty()
        && (name.split('-')).all(|word| {
            !word.is_empty()
                && word
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        });
    slug.then(|| name.to_owned())
}

/// The agent's answer, from `claude -p --output-format json`'s envelope when
/// stdout is one, else stdout itself. An envelope that marks an error gives
/// stdout itself, which holds no answer the caller accepts.
pub fn answer(stdout: &str) -> String {
    match serde_json::from_str::<Value>(stdout) {
        Ok(Value::Object(envelope)) if envelope.get("is_error") != Some(&Value::Bool(true)) => {
            match envelope.get("result") {
                Some(Value::String(result)) => result.clone(),
                _ => stdout.to_owned(),
            }
        }
        _ => stdout.to_owned(),
    }
}

/// The last JSON object in `answer` that holds `key`.
pub fn last_object(answer: &str, key: &str) -> Option<Map<String, Value>> {
    let starts = answer.match_indices('{').map(|(at, _)| at).rev();
    starts.into_iter().find_map(|start| {
        let mut objects = serde_json::Deserializer::from_str(&answer[start..]).into_iter::<Value>();
        match objects.next() {
            Some(Ok(Value::Object(found))) if found.contains_key(key) => Some(found),
            _ => None,
        }
    })
}

/// At most the last `length` bytes of `text`, starting on a character.
pub fn tail(text: &str, length: usize) -> &str {
    &text[floor(text, text.len().saturating_sub(length))..]
}

/// The last `TAIL` bytes of `bytes` as text.
fn tail_of(bytes: &[u8]) -> String {
    tail(&String::from_utf8_lossy(bytes), TAIL).to_owned()
}

/// The first character boundary of `text` at or after `at`.
fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

fn refused<const N: usize>(
    plugin: &str,
    reason: &str,
    message: String,
    fields: [(&str, Value); N],
) -> PluginError {
    PluginError {
        code: format!("{plugin}::agent::{reason}"),
        message,
        fields: (fields.into_iter())
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
        hint: None,
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests;
