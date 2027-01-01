//! A clean-context model agent: the argv a person names in a variable, given
//! a prompt on stdin. A shipped plugin's starlark code starts one with
//! `board.run` (docs/plugins/starlark.md, Programs).

use std::ffi::OsString;
use std::time::Duration;

use board_plugin::process::{Exited, ProcessError};
use serde_json::Value;

use crate::host::{Host, PluginError, Run};

/// The variable that holds the argv of a model agent for a plugin to start,
/// as a JSON array of strings. `agent` in the known boards file gives it a
/// default, which the variable overrides. No shipped plugin reads it.
pub const AGENT_VARIABLE: &str = "BOARD_AGENT";

/// The agent a variable names, as its argv.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    argv: Vec<String>,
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
            Some(argv) if argv.first().is_some_and(|program| !program.is_empty()) => {
                Ok(Self { argv })
            }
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
    /// directory with the host's variables except the ones `hidden` names,
    /// as [`Host::run_hiding`] drops them, and stopped after `timeout`. The
    /// empty directory holds no project settings or MCP servers.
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
mod tests;
