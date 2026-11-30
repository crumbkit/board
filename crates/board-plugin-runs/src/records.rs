//! The record types the plugin ships. Their schemas are generated from
//! these structs; the files under `types/` are those schemas, committed.
//! They keep the bytes the Python plugin's pydantic models generated, so a
//! board that enabled runs before the port needs no `plugin enable`: every
//! property has a title, and field meanings live in each type's description.
//! The plugin reads a run through `board_types::Run`, which ignores the
//! fields a board's looser schema may add, so these structs only describe;
//! a test checks that the two name the same fields.

use std::collections::BTreeMap;

use board_plugin::shape::{Accepts, Actor, Record, Ref, Subject, Tag};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// `runs/suite/v1`: what gets run, how, and what a run of it measures.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "SuiteRecord",
    description = "`runs/suite/v1`: what gets run, how, and what a run of it measures.\n\nA suite's name is its path: the suite at `/suites/<name>.json` is\n`<name>`, and its runs sit in `/suites/<name>/runs/`. `subjects`, when\npresent, name what is tested: a repository as `owner/name`, or a board path. `cases` lists the cases inline, or `cases_file`\nreferences a file that does; a suite whose cases are found when it runs,\nsuch as a test suite, has neither. `kind` says what the suite is: a\ncompliance check, a benchmark, an eval or a test; a suite that tests\nnothing has none. `runner` says how a program such as the weekly loop\nruns the suite: `command` runs `command` in the checkout, and\n`apply-standard` audits the checkout with the apply-standard skill against\n`standard`, the standard file in the board.",
    extend(
        "not" = {"required": ["cases", "cases_file"]},
        // A suite with no runner, or one with the field its runner needs.
        "anyOf" = [
            {"not": {"required": ["runner"]}},
            {"properties": {"runner": {"const": "command"}}, "required": ["command"]},
            {"properties": {"runner": {"const": "apply-standard"}}, "required": ["standard"]},
        ],
    )
)]
pub struct SuiteRecord {
    #[serde(rename = "$type")]
    #[schemars(title = "$Type")]
    pub tag: Tag<Self>,
    // A suite may test no named subject, such as one named only for itself.
    #[schemars(
        title = "Subjects",
        with = "Option<Vec<Subject>>",
        length(min = 1),
        extend("type" = "array")
    )]
    pub subjects: Option<Vec<String>>,
    #[schemars(title = "Method")]
    pub method: String,
    // A field left out admits no null: `type` replaces Option's `["string", "null"]`.
    #[schemars(title = "Command", extend("type" = "string"))]
    pub command: Option<String>,
    #[schemars(title = "Cases", extend("type" = "array"))]
    pub cases: Option<Vec<Case>>,
    #[schemars(title = "Cases File", extend("type" = "string"))]
    pub cases_file: Option<Ref>,
    #[schemars(title = "Measures", extend("type" = "array"))]
    pub measures: Option<Vec<Measure>>,
    // A suite that tests nothing has no kind.
    #[schemars(title = "Kind", extend("type" = "string"))]
    pub kind: Option<SuiteKind>,
    #[schemars(title = "Runner", extend("type" = "string"))]
    pub runner: Option<Runner>,
    #[schemars(title = "Standard", extend("type" = "string"))]
    pub standard: Option<Ref>,
}

impl Record for SuiteRecord {
    const TYPE: &'static str = "runs/suite/v1";
}

// What a suite is. No doc comment, which would describe the inlined enum
// in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum SuiteKind {
    Compliance,
    Benchmark,
    Eval,
    Test,
}

// How a program runs a suite. No doc comment, which would describe the
// inlined enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(inline)]
pub enum Runner {
    Command,
    ApplyStandard,
}

/// One case of a suite. A run's result names it by `id`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Case")]
pub struct Case {
    #[schemars(title = "Id")]
    pub id: String,
    #[schemars(title = "Input")]
    pub input: Option<Value>,
    #[schemars(title = "Expected")]
    pub expected: Option<Value>,
}

/// A quantity a run takes, in `unit`. A result or a run gives its value under `name`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Measure")]
pub struct Measure {
    #[schemars(title = "Name")]
    pub name: String,
    #[schemars(title = "Unit")]
    pub unit: String,
    #[schemars(title = "Description", extend("type" = "string"))]
    pub description: Option<String>,
}

/// `runs/run/v1`: one run of a suite, by whom, when, on what, and what it gave.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "RunRecord",
    description = "`runs/run/v1`: one run of a suite, by whom, when, on what, and what it gave.\n\n`by` names who ran it, when known. `scope` is `full` when the run ran every case and `targeted` when it ran\nsome. `dirty` says whether the working tree under test had uncommitted\nchanges; a run that does not say is never counted as clean. `versions`\nmaps what was used, such as a commit, a model or a library, to its\nversion. `setup` says how this run was prepared, and `summary` what it\nshowed. `measures` holds the run's own measures, such as `tests` and\n`failures`. A test suite's run lists only the cases that did not pass and\nthe cases that measured something; an eval's run may list every case.\n`written_by` names the plugin and hook that wrote a run without an agent.",
    extend("x-board-folder" = "/suites/{suite}/runs/")
)]
pub struct RunRecord {
    #[serde(rename = "$type")]
    #[schemars(title = "$Type")]
    pub tag: Tag<Self>,
    #[schemars(title = "Suite")]
    pub suite: Ref<SuiteRecord>,
    #[schemars(title = "By")]
    pub by: Option<Actor>,
    #[schemars(title = "Started", extend("format" = "date-time"))]
    pub started: String,
    #[schemars(title = "Scope")]
    pub scope: Scope,
    #[schemars(title = "Results")]
    pub results: Vec<CaseResult>,
    #[schemars(title = "Dirty", extend("type" = "boolean"))]
    pub dirty: Option<bool>,
    #[schemars(title = "Finished", extend("type" = "string", "format" = "date-time"))]
    pub finished: Option<String>,
    #[schemars(title = "Versions", extend("type" = "object"))]
    pub versions: Option<BTreeMap<String, String>>,
    #[serde(default)]
    #[schemars(with = "Host")]
    pub host: Option<Host>,
    #[schemars(title = "Measures", with = "Option<BTreeMap<String, MeasureValue>>", extend("type" = "object"))]
    pub measures: Option<Map<String, Value>>,
    #[schemars(title = "Setup", extend("type" = "string"))]
    pub setup: Option<String>,
    #[schemars(title = "Summary", extend("type" = "string"))]
    pub summary: Option<String>,
    #[schemars(
        title = "Written By",
        description = "The plugin and hook that wrote this record, such as runs/subagent-stop; absent when an agent or a person wrote it.",
        regex(pattern = r"^[a-z0-9-]+/[a-z0-9-]+$"),
        extend("type" = "string")
    )]
    pub written_by: Option<String>,
}

impl Record for RunRecord {
    const TYPE: &'static str = "runs/run/v1";
}

// Whether a run ran every case. No doc comment, which would describe the
// inlined enum in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Scope {
    Full,
    Targeted,
}

/// The machine a run ran on.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Host")]
pub struct Host {
    #[schemars(title = "Os")]
    pub os: String,
    #[schemars(title = "Arch")]
    pub arch: String,
    #[schemars(title = "Logical Cpus", range(min = 1))]
    pub logical_cpus: u32,
}

/// What one case gave in a run. A case that did not pass has a `note`.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    rename = "Result",
    title = "Result",
    description = "What one case gave in a run. A case that did not pass has a `note`.\n\n`trial` numbers repeated trials of one case, from 1. `evidence` references files in the board that back the\nresult, such as a log an eval kept. `task` names the task that tracks\nthe case, such as the one the weekly loop opened when the case failed.",
    extend(
        "anyOf" = [{"required": ["outcome"]}, {"required": ["measures"]}],
        "if" = {"properties": {"outcome": {"enum": ["fail", "error", "skipped"]}}, "required": ["outcome"]},
        "then" = {"required": ["note"]},
    )
)]
pub struct CaseResult {
    #[schemars(title = "Case")]
    pub case: String,
    #[serde(default)]
    #[schemars(title = "Outcome", with = "Outcome")]
    pub outcome: Option<Outcome>,
    #[schemars(title = "Measures", with = "Option<BTreeMap<String, MeasureValue>>", extend("type" = "object"))]
    pub measures: Option<Map<String, Value>>,
    #[schemars(title = "Note", extend("type" = "string"))]
    pub note: Option<String>,
    #[schemars(title = "Trial", range(min = 1), extend("type" = "integer"))]
    pub trial: Option<u32>,
    #[schemars(title = "Evidence", extend("type" = "array"))]
    pub evidence: Option<Vec<Ref>>,
    #[schemars(title = "Task", extend("type" = "string"))]
    pub task: Option<Ref<Task>>,
}

/// A task of either type the tasks plugin ships, which a result's `task`
/// names.
#[derive(Debug)]
pub enum Task {}

impl Accepts for Task {
    const TYPES: &'static [&'static str] = &["tasks/task/v2", "tasks/task/v3"];
}

// What a case gave. No doc comment, which would describe the inlined enum
// in the committed schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum Outcome {
    Pass,
    Fail,
    Error,
    Skipped,
}

/// What a case or a run measures: a number, a label or a flag.
#[derive(Debug)]
pub enum MeasureValue {}

impl JsonSchema for MeasureValue {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        "MeasureValue".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"anyOf": [
            {"type": "integer"},
            {"type": "number"},
            {"type": "string"},
            {"type": "boolean"},
        ]})
    }
}
