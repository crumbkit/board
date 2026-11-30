//! What mxv says about each checkout's declarations, read from
//! `mxv needs --repo <dir>... --json`, whose document is `mxv/needs/v1`.
//!
//! Each row is read into the fields this plugin stores and no others, so a
//! field a later mxv adds never reaches a record.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use board_ops::{Host, PluginError, Run};
use board_plugin::child::{Exited, ProcessError};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::board::refusal;
use crate::records::Kind;

/// How long one `mxv needs` may take. It reads one manifest, the starmap
/// files and the origin remote of each checkout, so a board that mounts
/// many repositories still answers well inside this.
const SECONDS: u64 = 60;

/// The document `mxv needs --json` prints.
const SCHEMA: &str = "mxv/needs/v1";

/// The first mxv release that has `mxv needs`.
pub(crate) const RELEASE: &str = "0.10.0";

/// The hint of `service-map::mxv::missing` and `service-map::mxv::too_old`.
fn upgrade() -> String {
    format!("install mxv {RELEASE} or later, which has `mxv needs`")
}

/// Everything mxv printed for one run: a row for each checkout it read
/// and a failure for each directory it could not.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Document {
    pub(crate) data: Vec<Row>,
    #[serde(default)]
    pub(crate) failures: Vec<Failure>,
}

/// One checkout.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Row {
    pub(crate) dir: String,
    pub(crate) origin: String,
    pub(crate) needs: Vec<NeedRow>,
    pub(crate) provides: Vec<ProvideRow>,
    pub(crate) warnings: Vec<WarningRow>,
}

/// One need of a checkout.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct NeedRow {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) repo: Option<String>,
    #[serde(default)]
    pub(crate) contract: Option<String>,
    pub(crate) from: String,
    pub(crate) file: String,
    pub(crate) line: u32,
    pub(crate) variables: Vec<VariableRow>,
}

/// A provided variable whose bind names a need.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct VariableRow {
    pub(crate) name: String,
    pub(crate) unit: String,
    pub(crate) file: String,
    pub(crate) required: bool,
}

/// One thing a need's `from` can name in a checkout.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ProvideRow {
    pub(crate) name: String,
    pub(crate) kind: Kind,
    #[serde(default)]
    pub(crate) unit: Option<String>,
    #[serde(default)]
    pub(crate) path: Option<String>,
    #[serde(default)]
    pub(crate) file: Option<String>,
    #[serde(default)]
    pub(crate) line: Option<u32>,
}

/// A table that mxv's parser refused or that mxv ignores.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct WarningRow {
    pub(crate) code: String,
    pub(crate) file: String,
    #[serde(default)]
    pub(crate) line: Option<u32>,
    pub(crate) message: String,
}

/// A directory mxv could not read: its key is the directory made absolute.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Failure {
    #[serde(default)]
    pub(crate) key: Option<String>,
    pub(crate) code: String,
    #[serde(default)]
    pub(crate) message: String,
}

/// The arguments of `mxv needs` for `directories`.
pub(crate) fn arguments(directories: &[PathBuf]) -> Vec<String> {
    let mut arguments = vec!["needs".to_owned()];
    for directory in directories {
        arguments.push("--repo".to_owned());
        arguments.push(directory.display().to_string());
    }
    arguments.push("--json".to_owned());
    arguments
}

/// What mxv on the PATH a process plugin would see prints for
/// `directories`.
pub(crate) fn needs(host: &dyn Host, directories: &[PathBuf]) -> Result<Document, PluginError> {
    let arguments = arguments(directories);
    let ran = host.run(&Run {
        program: "mxv",
        arguments: &arguments,
        directory: None,
        input: b"",
        deadline: Duration::from_secs(SECONDS),
        added: &[],
    });
    document(&ran)
}

/// The document of mxv's run, or why there is none. mxv exits 1 and still
/// prints the document when a directory fails, so the document is read
/// whatever the exit code.
pub(crate) fn document(ran: &Result<Exited, ProcessError>) -> Result<Document, PluginError> {
    let exited = match ran {
        Err(ProcessError::NotStarted { source }) if source.kind() == io::ErrorKind::NotFound => {
            return Err(PluginError {
                hint: Some(upgrade()),
                ..refusal(
                    "service-map::mxv::missing",
                    format!("mxv is not on PATH; {}", upgrade()),
                    &[],
                )
            });
        }
        Err(ProcessError::NotStarted { source }) => {
            return Err(failed(format!("mxv did not start ({source})")));
        }
        Err(ProcessError::Timeout { .. }) => {
            return Err(failed(format!("mxv ran past {SECONDS} s")));
        }
        Err(ProcessError::TooLarge { limit, .. }) => {
            return Err(failed(format!("mxv printed more than {limit} bytes")));
        }
        Ok(exited) => exited,
    };
    let printed = [&exited.stdout, &exited.stderr]
        .into_iter()
        .find_map(|bytes| serde_json::from_slice::<Value>(bytes).ok());
    let Some(printed) = printed else {
        return Err(unexpected(
            "mxv printed no JSON document",
            &Value::Null,
            exited,
        ));
    };
    match printed["schema"].as_str() {
        Some(SCHEMA) => Document::deserialize(&printed).map_err(|error| {
            unexpected(
                &format!("mxv printed an {SCHEMA} document this plugin cannot read ({error})"),
                &printed["schema"],
                exited,
            )
        }),
        Some("mxv/failure/v1") if is_unknown_command(&printed) => Err(PluginError {
            hint: Some(upgrade()),
            ..refusal(
                "service-map::mxv::too_old",
                format!("the installed mxv has no `needs` command; {}", upgrade()),
                &[("release", json!(RELEASE))],
            )
        }),
        Some("mxv/failure/v1") => {
            let code = printed["code"].as_str().unwrap_or("no code");
            let message = printed["message"].as_str().unwrap_or("no message");
            Err(PluginError {
                fields: [("mxv_code".to_owned(), json!(code))].into_iter().collect(),
                ..failed(format!("mxv refused `mxv needs` with {code}: {message}"))
            })
        }
        _ => Err(unexpected(
            &format!(
                "mxv printed a document whose schema is {}, not {SCHEMA}",
                printed["schema"]
            ),
            &printed["schema"],
            exited,
        )),
    }
}

/// Whether mxv's failure says it has no `needs` command, as mxv 0.9.0 and
/// older say it.
fn is_unknown_command(failure: &Value) -> bool {
    failure["code"] == "mxv::cli::usage"
        && (failure["fields"]["subcommand"] == "needs"
            || (failure["message"].as_str())
                .is_some_and(|message| message.contains("subcommand 'needs'")))
}

fn failed(message: String) -> PluginError {
    PluginError {
        hint: Some(
            "run `mxv needs --json` in one of the directories to see mxv's answer".to_owned(),
        ),
        ..refusal("service-map::mxv::failed", message, &[])
    }
}

/// `service-map::mxv::unexpected`, naming the schema mxv printed.
fn unexpected(message: &str, schema: &Value, exited: &Exited) -> PluginError {
    let code = (exited.code).map_or_else(|| "on a signal".to_owned(), |code| code.to_string());
    PluginError {
        hint: Some(format!(
            "this plugin reads {SCHEMA}, which mxv {RELEASE} and later print; run `mxv --version`"
        )),
        ..refusal(
            "service-map::mxv::unexpected",
            format!("{message}; mxv exited {code}, and nothing was written"),
            &[("schema", schema.clone())],
        )
    }
}
