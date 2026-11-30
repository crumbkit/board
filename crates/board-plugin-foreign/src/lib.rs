//! The foreign plugin built into Board (plugins/foreign/README.md): local
//! records at `/foreign/<slug>` that stand for something outside the board,
//! a record in another board, a page, or a thing that is only named, so
//! local tasks and priorities can name it with a typed reference. `add`
//! writes one, `resolve` reads what each stands for live, and `list` lists
//! them with how many local records name each.

mod add;
mod list;
pub mod records;
pub mod resolve;

use board_model::{CapabilityName, Code, LogicalPath, Object, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::generate::SchemaSettings;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use records::ForeignRef;

const PLUGIN: &str = "foreign";

#[derive(Clone, Copy, Debug)]
pub struct Foreign;

impl Plugin for Foreign {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let name = (ForeignRef::TYPE.parse())
            .expect("ForeignRef's TYPE is a record type; a test parses it");
        vec![(
            name,
            schema_of::<ForeignRef>(SchemaSettings::draft2020_12()),
        )]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        match capability.as_str() {
            "add" => add::add(host, &input),
            "resolve" => resolve::resolve(host, &input),
            "list" => list::list(host, &input),
            other => Err(refusal(
                "foreign::call::unknown_capability",
                format!("foreign offers no capability {other}; it offers add, resolve and list"),
                &[],
            )),
        }
    }
}

fn manifest() -> Value {
    let settings = SchemaSettings::draft2020_12;
    let read_only = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false,
    });
    let capability = |name: &str, description: &str, input: Value, output: Value, hints| {
        json!({
            "name": name,
            "description": description,
            "inputSchema": input,
            "outputSchema": output,
            "annotations": hints,
            "_meta": {},
        })
    };
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": PLUGIN,
        "version": "0.1.0",
        // SKILL.md's description, the callout an agent sees first.
        "description": "Local records at /foreign/<slug> that stand for a record in another \
            board, a page or a named thing. Use it when local tasks or priorities belong to work \
            outside the board.",
        "metadata": {"area": "planning"},
        "types": [ForeignRef::TYPE],
        "capabilities": [
            capability(
                "add",
                "Write a foreign reference at /foreign/<slug> after the boundary checks its \
                 title and slug. A target in a mounted board is named by its repository and id.",
                schema_of::<add::Input>(settings()),
                schema_of::<add::Output>(settings().for_serialize()),
                json!({
                    "readOnlyHint": false,
                    "destructiveHint": false,
                    "idempotentHint": true,
                    "openWorldHint": false,
                }),
            ),
            capability(
                "resolve",
                "What each foreign reference stands for, read live through the mount of its \
                 board: its state, the path read, and the far record's title and status.",
                schema_of::<resolve::Input>(settings()),
                schema_of::<resolve::Output>(settings().for_serialize()),
                read_only.clone(),
            ),
            capability(
                "list",
                "Each foreign reference with its target, its resolved row and how many local \
                 records name it.",
                schema_of::<list::Input>(settings()),
                schema_of::<list::Output>(settings().for_serialize()),
                read_only,
            ),
        ],
    })
}

/// A refusal of the plugin's own, with `fields`.
fn refusal(code: &str, message: String, fields: &[(&str, &str)]) -> PluginError {
    PluginError {
        code: code.to_owned(),
        message,
        fields: (fields.iter())
            .map(|(name, value)| ((*name).to_owned(), Value::from(*value)))
            .collect::<Map<_, _>>(),
        hint: None,
    }
}

/// `refused` with `hint` as its next step.
fn hinted(mut refused: PluginError, hint: String) -> PluginError {
    refused.hint = Some(hint);
    refused
}

/// `foreign::board::refused`, for Board's refusal of `board <command>`.
fn refused(command: &str, refusal: &board_model::Refusal) -> PluginError {
    PluginError::board_refused(PLUGIN, command, refusal)
}

/// The foreign reference at each of `paths`, in order. A path that names
/// nothing is `foreign::ref::not_found`, and one that holds anything but a
/// whole foreign/ref/v1 is `foreign::ref::wrong_type`.
fn read_references(
    host: &dyn Host,
    paths: &[String],
) -> Result<Vec<(String, ForeignRef)>, PluginError> {
    let parsed: Vec<LogicalPath> = (paths.iter())
        .map(|path| {
            path.parse().map_err(|_| {
                refusal(
                    "foreign::ref::not_found",
                    format!("{path} is not a board path"),
                    &[("path", path)],
                )
            })
        })
        .collect::<Result<_, _>>()?;
    let answers =
        (host.get_each(&parsed)).map_err(|error| refused("get", &error.refusal("get")))?;
    (paths.iter().zip(answers))
        .map(|(path, answer)| {
            let report = match answer {
                Ok(report) => report,
                Err(error) if error.code() == Code::PathNotFound => {
                    return Err(hinted(
                        refusal(
                            "foreign::ref::not_found",
                            format!("nothing is at {path}"),
                            &[("path", path)],
                        ),
                        "run `board foreign list` for the foreign references there are".to_owned(),
                    ));
                }
                Err(error) => return Err(refused("get", &error.refusal("get"))),
            };
            let record = match (&report.location.object, report.record) {
                (Object::Blob(_), Ok(record)) => ForeignRef::deserialize(&record).ok(),
                _ => None,
            };
            record.map(|record| (path.clone(), record)).ok_or_else(|| {
                hinted(
                    refusal(
                        "foreign::ref::wrong_type",
                        format!("{path} is not a whole {}", ForeignRef::TYPE),
                        &[("path", path)],
                    ),
                    format!("run `board check {path}` to see what it is"),
                )
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
