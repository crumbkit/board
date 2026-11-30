//! The service-map plugin built into Board (plugins/service-map/README.md).
//! `publish` turns what `mxv needs` prints about each repository into need
//! and provide records, and `list` reads them back with each need's status.
//! Each capability is listed once in `CAPABILITIES`; mxv runs only through
//! `mxv`, and the record paths come only from `paths`.

mod board;
mod list;
mod mxv;
mod paths;
mod publish;
pub mod records;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Plugin, PluginError};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::{Need, Provide};

#[derive(Clone, Copy, Debug)]
pub struct ServiceMap;

impl Plugin for ServiceMap {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let settings = SchemaSettings::draft2020_12;
        vec![
            (
                Need::TYPE
                    .parse()
                    .expect("Need's TYPE is a record type; a test parses it"),
                schema_of::<Need>(settings()),
            ),
            (
                Provide::TYPE
                    .parse()
                    .expect("Provide's TYPE is a record type; a test parses it"),
                schema_of::<Provide>(settings()),
            ),
        ]
    }

    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError> {
        let found = (CAPABILITIES.iter()).find(|offered| offered.name == capability.as_str());
        let Some(offered) = found else {
            let names: Vec<&str> = CAPABILITIES.iter().map(|offered| offered.name).collect();
            return Err(PluginError {
                code: "service-map::call::unknown_capability".to_owned(),
                message: format!(
                    "service-map offers no capability {capability}; it offers {}",
                    names.join(", ")
                ),
                fields: Map::new(),
                hint: None,
            });
        };
        (offered.run)(host, &input)
    }
}

/// One capability: its name, what it does, the function that runs it, its
/// input and output schemas, and its MCP hints.
struct Capability {
    name: &'static str,
    description: &'static str,
    run: fn(&dyn Host, &Value) -> Result<Value, PluginError>,
    input: fn() -> Value,
    output: fn() -> Value,
    /// `readOnlyHint`, `destructiveHint` and `idempotentHint`.
    hints: [bool; 3],
}

fn input<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12())
}

fn output<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12().for_serialize())
}

/// Every capability, in the order the manifest lists them.
const CAPABILITIES: [Capability; 2] = [
    Capability {
        name: "publish",
        description: "Read each repository's needs and provides with `mxv needs` and write them \
            as records under /service-map/repos/<origin key>/, replacing what that repository \
            had, in one commit. It reads each --repo directory, the checkout of every repository \
            the board mounts under /repos with --mounted, or the caller's directory when neither \
            is given. mxv's warnings and each directory mxv cannot read are passed on as \
            warnings.",
        run: publish::publish,
        input: input::<publish::Input>,
        output: output::<publish::Output>,
        hints: [false, true, true],
    },
    Capability {
        name: "list",
        description: "List each published need with its consumer, provider, from and status: \
            met, unknown_from, unpublished or contract; and each published provide that no need \
            names. --repo narrows it to the needs and provides of one origin key. It writes \
            nothing and runs nothing.",
        run: list::list,
        input: input::<list::Input>,
        output: output::<list::Output>,
        hints: [true, false, true],
    },
];

fn manifest() -> Value {
    let capabilities: Vec<Value> = (CAPABILITIES.iter())
        .map(|offered| {
            let [read_only, destructive, idempotent] = offered.hints;
            json!({
                "name": offered.name,
                "description": offered.description,
                "inputSchema": (offered.input)(),
                "outputSchema": (offered.output)(),
                "annotations": {
                    "readOnlyHint": read_only,
                    "destructiveHint": destructive,
                    "idempotentHint": idempotent,
                    "openWorldHint": false,
                },
                "env": [],
                "_meta": {},
            })
        })
        .collect();
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": "service-map",
        "version": "0.1.0",
        // SKILL.md's description, the callout an agent sees first.
        "description": "Publishes each repository's needs and provides from mxv into the board \
            and lists who needs what from whom. Use it after an mxv.toml changes, or to see which \
            repositories depend on which.",
        "metadata": {"area": "delivery"},
        "types": [Need::TYPE, Provide::TYPE],
        "capabilities": capabilities,
    })
}

#[cfg(test)]
mod tests;
