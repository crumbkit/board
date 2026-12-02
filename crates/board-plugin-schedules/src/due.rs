//! `due`'s input and output, whose schemas the manifest lists. The shipped
//! starlark code, main.star, judges each schedule and, with `--apply true`,
//! keeps one open task for each missed one.

use board_plugin::shape::{Ref, Slug, Timestamp};
use schemars::JsonSchema;

use crate::records::{Outcome, RunRecord, ScheduleRecord};

/// The moment to judge at and the schedules to list.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DueInput")]
pub struct Input {
    /// The moment to judge each schedule at, in UTC; now when left out.
    #[schemars(with = "Option<Timestamp>")]
    pub at: Option<String>,
    /// Only schedules meant for this harness, or for any.
    #[schemars(with = "Option<Slug>")]
    pub harness: Option<String>,
    /// Only schedules meant for this machine, or for any.
    #[schemars(with = "Option<Slug>")]
    pub machine: Option<String>,
    /// Also list the schedules that are ok or done.
    #[serde(default)]
    pub all: bool,
    /// Keep one open task for each missed schedule, and close it once a later run is recorded.
    #[serde(default)]
    pub apply: bool,
}

/// The moment judged at, the rows listed, how many ok or done rows were
/// left out, and, with `--apply true`, the tasks opened and closed.
#[derive(Debug, JsonSchema)]
#[schemars(rename = "DueOutput", deny_unknown_fields)]
pub struct Output {
    pub at: String,
    pub rows: Vec<Row>,
    pub hidden: usize,
    pub applied: Option<Applied>,
}

/// One schedule: its state, null when the schedule cannot be read and
/// `code` says why; its latest slot at or before `at`; its latest run then,
/// left out when it has none; and each run that cannot be read.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub name: String,
    #[schemars(with = "Ref<ScheduleRecord>")]
    pub schedule: String,
    pub summary: Option<String>,
    pub state: Option<State>,
    #[schemars(with = "Option<Timestamp>")]
    pub slot: Option<String>,
    pub harness: Option<String>,
    pub machine: Option<String>,
    // Left out, not null, when there is no run: a reference inside a
    // nullable `anyOf` is one Board's reference search refuses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_run: Option<LastRun>,
    pub code: Option<String>,
    pub warnings: Vec<Warning>,
}

/// The schedule's latest run at or before `at`: the run record, how it
/// ended, and when it ran (its `finished`, else its `started`).
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LastRun {
    #[schemars(with = "Ref<RunRecord>")]
    pub run: String,
    pub outcome: Outcome,
    #[schemars(with = "Timestamp")]
    pub at: String,
}

/// A run that cannot be read, and the code that says why. Fixing or
/// removing the run clears it.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Warning {
    pub run: String,
    pub code: String,
}

// A schedule's state: missed (its latest slot has no run and its grace has
// passed), due (no run yet, grace not passed), ok, or done (a one-shot that
// ran). No doc comment, which would describe the inlined enum.
#[derive(Clone, Copy, Debug, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub enum State {
    Missed,
    Due,
    Ok,
    Done,
}

/// The tasks this apply opened and closed, and each task write that was
/// refused.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Applied {
    pub opened: Vec<Kept>,
    pub closed: Vec<Kept>,
    pub failures: Vec<Failure>,
}

/// A schedule and its task.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Kept {
    pub schedule: String,
    pub task: String,
}

/// A schedule whose task could not be read or written, with Board's or
/// the tasks plugin's code and message.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Failure {
    pub schedule: String,
    pub code: String,
    pub message: String,
}
