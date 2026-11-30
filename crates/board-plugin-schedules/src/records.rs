//! The record types the plugin ships. Their schemas are generated from
//! these structs; the files under `types/` are those schemas, committed.
//! The plugin reads records through the reading structs in `stored`, and
//! `Cadence`, `Action` and `Outcome` are shared by both.

use std::borrow::Cow;

use board_plugin::shape::{
    Actor, CallName, Cron, Duration, Prose, Record, Ref, Slug, Summary, Tag, TimeZone, Timestamp,
};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Where the schedules live: `/schedules/<name>`, and each one's runs
/// under `/schedules/<name>/runs/`.
pub(crate) const SCHEDULES: &str = "/schedules/";

/// `schedules/schedule/v1`: work meant to run on a cadence, at
/// `/schedules/<name>`. Board stores it and says when it is due; whatever
/// fires it records each run with `schedules.ran`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-board-folder" = "/schedules/"))]
pub struct ScheduleRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// What the schedule is for.
    #[schemars(with = "Summary")]
    pub summary: String,
    /// When its slots fall.
    pub cadence: Cadence,
    /// How late a slot may run before it counts as missed.
    #[schemars(with = "Duration")]
    pub grace: String,
    /// What to do at each slot.
    pub action: Action,
    /// The harness it is meant for, such as `claude-code`; any when left
    /// out.
    #[schemars(with = "Option<Slug>")]
    pub harness: Option<String>,
    /// The machine it is meant for; any when left out.
    #[schemars(with = "Option<Slug>")]
    pub machine: Option<String>,
    /// Who wrote it.
    pub by: Option<Actor>,
}

impl Record for ScheduleRecord {
    const TYPE: &'static str = "schedules/schedule/v1";
}

/// When a schedule's slots fall: at each match of `cron` in `tz`, every
/// `every` from `from`, or once `at`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(transform = one_cadence)]
pub struct Cadence {
    /// A cron expression of five fields, read in `tz`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Cron>")]
    pub cron: Option<String>,
    /// The IANA zone `cron` is read in, such as `Europe/London`, which a
    /// cron needs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<TimeZone>")]
    pub tz: Option<String>,
    /// The interval between slots, counted from `from`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Duration>")]
    pub every: Option<String>,
    /// The first slot of `every`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Timestamp>")]
    pub from: Option<String>,
    /// The one slot of a one-shot schedule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Timestamp>")]
    pub at: Option<String>,
}

/// Exactly one of `cron`, `every` and `at`; `cron` and `tz` together, and
/// `every` and `from` together.
fn one_cadence(schema: &mut Schema) {
    schema.insert(
        "oneOf".to_owned(),
        json!([{"required": ["cron"]}, {"required": ["every"]}, {"required": ["at"]}]),
    );
    schema.insert(
        "dependentRequired".to_owned(),
        json!({"cron": ["tz"], "tz": ["cron"], "every": ["from"], "from": ["every"]}),
    );
}

/// What to do at each slot: run a prompt, file a task, or call a plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Prompt {
        prompt: String,
    },
    Task {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    Call {
        call: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<Map<String, Value>>,
    },
}

/// An action's schema: `kind` names it, and each kind's `$defs` entry holds
/// its fields, which it requires when `kind` names it and refuses
/// otherwise, applied through `allOf`. `unevaluatedProperties` refuses a
/// field no kind names.
impl JsonSchema for Action {
    fn schema_name() -> Cow<'static, str> {
        "Action".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let shape = |schema: Schema, description: &str| -> Value {
            let mut schema = schema;
            schema.insert("description".to_owned(), json!(description));
            schema.into()
        };
        let prose = generator.subschema_for::<Prose>();
        let kinds = [
            (
                "prompt",
                "PromptAction",
                vec![("prompt", shape(prose.clone(), "The prompt to run."), true)],
            ),
            (
                "task",
                "TaskAction",
                vec![
                    (
                        "title",
                        shape(generator.subschema_for::<Summary>(), "The task's title."),
                        true,
                    ),
                    ("text", shape(prose, "The task's body."), false),
                ],
            ),
            (
                "call",
                "CallAction",
                vec![
                    (
                        "call",
                        shape(
                            generator.subschema_for::<CallName>(),
                            "The plugin call, such as `plans.stale`.",
                        ),
                        true,
                    ),
                    (
                        "input",
                        json!({
                            "type": "object",
                            "additionalProperties": {},
                            "description": "The call's input object.",
                        }),
                        false,
                    ),
                ],
            ),
        ];
        let mut references = Vec::new();
        for (kind, name, fields) in kinds {
            let properties: Map<String, Value> = (fields.iter())
                .map(|(field, schema, _)| ((*field).to_owned(), schema.clone()))
                .collect();
            let required: Vec<&str> = (fields.iter())
                .filter(|(_, _, required)| *required)
                .map(|(field, _, _)| *field)
                .collect();
            let refused: Vec<Value> = (fields.iter())
                .map(|(field, _, _)| json!({"required": [field]}))
                .collect();
            let entry = json!({
                "properties": properties,
                "if": {"properties": {"kind": {"const": kind}}, "required": ["kind"]},
                "then": {"required": required},
                "else": {"not": {"anyOf": refused}},
            });
            generator.definitions_mut().insert(name.to_owned(), entry);
            references.push(json!({"$ref": format!("#/$defs/{name}")}));
        }
        json_schema!({
            "type": "object",
            "description": "What to do at each slot, named by `kind`: run a prompt, file a task, or call a plugin.",
            "properties": {
                "kind": {
                    "type": "string",
                    "enum": ["prompt", "task", "call"],
                    "description": "The kind of action, which decides its other fields.",
                },
            },
            "required": ["kind"],
            "allOf": references,
            "unevaluatedProperties": false,
        })
    }
}

/// `schedules/run/v1`: one run of a schedule, at
/// `/schedules/<name>/runs/<yyyymmddThhmmssZ>`, named by when it started.
/// It holds who ran it and how it ended, never the work's output.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("x-board-folder" = "/schedules/{schedule}/runs/"))]
pub struct RunRecord {
    /// The record's type.
    #[serde(rename = "$type")]
    pub tag: Tag<Self>,
    /// The schedule it fulfils.
    pub schedule: Ref<ScheduleRecord>,
    /// The slot it ran for.
    #[schemars(with = "Timestamp")]
    pub due: String,
    /// When it started.
    #[schemars(with = "Timestamp")]
    pub started: String,
    /// When it finished.
    #[schemars(with = "Option<Timestamp>")]
    pub finished: Option<String>,
    /// How it ended.
    pub outcome: Outcome,
    /// Why it failed or was skipped.
    #[schemars(with = "Option<Prose>")]
    pub note: Option<String>,
    /// The harness it ran in, such as `claude-code`.
    #[schemars(with = "Option<Slug>")]
    pub harness: Option<String>,
    /// The machine it ran on.
    #[schemars(with = "Option<Slug>")]
    pub machine: Option<String>,
    /// Who ran it.
    pub by: Option<Actor>,
}

impl Record for RunRecord {
    const TYPE: &'static str = "schedules/run/v1";
}

// How a run ended. No doc comment, which would describe the inlined enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Outcome {
    Ok,
    Failed,
    Skipped,
}
