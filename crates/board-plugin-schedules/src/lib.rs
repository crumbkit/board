//! The schedules plugin built into Board (plugins/schedules/README.md). It
//! stores schedules and their runs, and says which schedules are due or
//! missed when asked. It never starts work: whatever fires a schedule reads
//! `due` and records each run with `ran`. Each capability is listed once
//! in `CAPABILITIES`, with the schemas of its input and output; its code is
//! the shipped starlark in main.star, which Board runs, or the board's copy
//! of it when the board holds one (docs/plugins/starlark.md).

pub mod add;
pub mod due;
pub mod ran;
pub mod records;

use std::time::Duration;

use board_model::{CapabilityName, RecordType};
use board_ops::{Host, Offered, Plugin, PluginError, Shipped, run_shipped};
use board_plugin::Manifest;
use board_plugin::shape::{Record, schema_of};
use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use records::{RunRecord, ScheduleRecord};

#[derive(Clone, Copy, Debug)]
pub struct Schedules;

/// The plugin's name, the first part of each of its codes.
const PLUGIN: &str = "schedules";

/// The variables each capability may read: those that name the calling
/// session, which `add` and `ran` record in `by` when no flag names who
/// acted, and the one that names this machine, which `ran` records.
const ENV: [&str; 3] = [
    "BOARD_SESSION",
    "CLAUDE_CODE_HOST_SESSION_ID",
    board_ops::MACHINE_VARIABLE,
];

/// The plugin's shipped starlark code, which `board plugin copy --name
/// schedules` copies into a board to customise.
static SHIPPED: Shipped = Shipped {
    plugin: PLUGIN,
    source: include_str!("../main.star"),
    summary: "Schedules stored in the board, with their runs, and which are due or missed now",
    capabilities: &["add", "ran", "due"],
    types: &[ScheduleRecord::TYPE, RunRecord::TYPE],
};

impl Plugin for Schedules {
    fn manifest(&self) -> Manifest {
        Manifest::built_in(manifest()).expect(
            "the manifest is built from constants and its inputs' schemas; a test parses it",
        )
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        let settings = SchemaSettings::draft2020_12;
        let schedule = (ScheduleRecord::TYPE.parse())
            .expect("ScheduleRecord's TYPE is a record type; a test parses it");
        let run =
            (RunRecord::TYPE.parse()).expect("RunRecord's TYPE is a record type; a test parses it");
        vec![
            (schedule, schema_of::<ScheduleRecord>(settings())),
            (run, schema_of::<RunRecord>(settings())),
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
                code: "schedules::call::unknown_capability".to_owned(),
                message: format!(
                    "schedules offers no capability {capability}; it offers {}",
                    names.join(", ")
                ),
                fields: Map::new(),
                hint: None,
            });
        };
        let output = (offered.output)();
        let checks = Offered {
            timeout: offered
                .timeout
                .map(|seconds| Duration::from_secs(seconds.into())),
            output: Some(&output),
        };
        run_shipped(host, &SHIPPED, (offered.name, &input), checks)
    }

    fn starlark(&self) -> Option<&'static Shipped> {
        Some(&SHIPPED)
    }
}

/// One capability: its name, what it does, its input and output schemas,
/// its MCP hints, the record type it writes, and the `timeout` in seconds
/// that raises its evaluation deadline past the default 2 s.
struct Capability {
    name: &'static str,
    description: &'static str,
    input: fn() -> Value,
    output: fn() -> Value,
    /// `readOnlyHint`, `destructiveHint` and `idempotentHint`.
    hints: [bool; 3],
    writes: Option<&'static str>,
    timeout: Option<u16>,
}

fn input<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12())
}

fn output<T: JsonSchema>() -> Value {
    schema_of::<T>(SchemaSettings::draft2020_12().for_serialize())
}

/// Every capability, in the order the manifest lists them.
const CAPABILITIES: [Capability; 3] = [
    Capability {
        name: "add",
        description: "Write a schedule at /schedules/<name>: one cadence (--cron with --tz, \
            --every with --from, or --at), a --grace after which a slot without a run is missed, \
            and one action (--prompt, --task-title or --call). An agent that must wait for a time \
            writes a one-shot with --at and ends its turn.",
        input: input::<add::Input>,
        output: output::<add::Output>,
        hints: [false, false, false],
        writes: Some(ScheduleRecord::TYPE),
        timeout: None,
    },
    Capability {
        name: "ran",
        description: "Record one run of a schedule under /schedules/<name>/runs/: its outcome, \
            ok, failed or skipped, and the slot it ran for, the latest slot at or before now \
            unless --due names one.",
        input: input::<ran::Input>,
        output: output::<ran::Output>,
        hints: [false, false, false],
        writes: Some(RunRecord::TYPE),
        timeout: None,
    },
    Capability {
        name: "due",
        description: "Each schedule's state at --at, now when left out: missed, due, ok or done, \
            with its latest slot and its latest run. Missed rows come first, then due rows; \
            --all true adds the ok and done ones. --apply true keeps one open task for each \
            missed schedule and closes it once a later run is recorded.",
        input: input::<due::Input>,
        output: output::<due::Output>,
        hints: [false, false, true],
        writes: None,
        timeout: None,
    },
];

fn manifest() -> Value {
    let capabilities: Vec<Value> = (CAPABILITIES.iter())
        .map(|offered| {
            let [read_only, destructive, idempotent] = offered.hints;
            let mut tool = json!({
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
                "env": ENV,
                "_meta": {},
            });
            if let Some(writes) = offered.writes {
                tool["_meta"][board_plugin::WRITES] = json!([writes]);
            }
            if let Some(timeout) = offered.timeout {
                tool["timeout"] = json!(timeout);
            }
            tool
        })
        .collect();
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": PLUGIN,
        "version": "0.1.0",
        // SKILL.md's description, the callout an agent sees first.
        "description": "Schedules stored in the board, with their runs, and which are due or \
            missed now. Use it to make work happen at a time or on a cadence, to wait for a \
            time, or to record that a scheduled run happened.",
        "metadata": {"area": "delivery"},
        "types": [ScheduleRecord::TYPE, RunRecord::TYPE],
        "capabilities": capabilities,
    })
}

#[cfg(test)]
mod tests;
