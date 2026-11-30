//! `due`: each schedule's state at a moment, with its latest slot and its
//! latest run, read from the schedules and runs this board holds. With
//! `--apply true` it also keeps one open task for each missed schedule.

use board_ops::{Host, PluginError};
use board_plugin::shape::{Ref, Slug, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::apply::{self, Applied, Judgement};
use crate::records::{Outcome, RunRecord, ScheduleRecord};
use crate::slots::{instant, second, utc};
use crate::state::{Order, State, judge};
use crate::stored::{Held, Runs, Unread, runs, schedules};
use crate::{PLUGIN, refusal};

/// The moment to judge at and the schedules to list.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "DueInput")]
pub(crate) struct Input {
    /// The moment to judge each schedule at, in UTC; now when left out.
    #[schemars(with = "Option<Timestamp>")]
    at: Option<String>,
    /// Only schedules meant for this harness, or for any.
    #[schemars(with = "Option<Slug>")]
    harness: Option<String>,
    /// Only schedules meant for this machine, or for any.
    #[schemars(with = "Option<Slug>")]
    machine: Option<String>,
    /// Also list the schedules that are ok or done.
    #[serde(default)]
    all: bool,
    /// Keep one open task for each missed schedule, and close it once a later run is recorded.
    #[serde(default)]
    apply: bool,
}

/// The moment judged at, the rows listed, how many ok or done rows were
/// left out, and, with `--apply true`, the tasks opened and closed.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "DueOutput", deny_unknown_fields)]
pub(crate) struct Output {
    at: String,
    rows: Vec<Row>,
    hidden: usize,
    applied: Option<Applied>,
}

/// One schedule: its state, null when the schedule cannot be read and
/// `code` says why; its latest slot at or before `at`; its latest run then,
/// left out when it has none; and each run that cannot be read.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Row {
    name: String,
    #[schemars(with = "Ref<ScheduleRecord>")]
    schedule: String,
    summary: Option<String>,
    state: Option<State>,
    #[schemars(with = "Option<Timestamp>")]
    slot: Option<String>,
    harness: Option<String>,
    machine: Option<String>,
    // Left out, not null, when there is no run: a reference inside a
    // nullable `anyOf` is one Board's reference search refuses.
    #[serde(skip_serializing_if = "Option::is_none")]
    last_run: Option<LastRun>,
    code: Option<String>,
    warnings: Vec<Warning>,
}

/// The schedule's latest run at or before `at`: the run record, how it
/// ended, and when it ran (its `finished`, else its `started`).
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LastRun {
    #[schemars(with = "Ref<RunRecord>")]
    run: String,
    outcome: Outcome,
    #[schemars(with = "Timestamp")]
    at: String,
}

/// A run that cannot be read, and the code that says why. Fixing or
/// removing the run clears it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Warning {
    run: String,
    code: String,
}

pub(crate) fn due(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input(PLUGIN, "due", input)?;
    let now = match &given.at {
        Some(at) => instant(at).ok_or_else(|| {
            refusal(
                "schedules::call::bad_input",
                format!("{at:?} is no time"),
                &[("at", Value::from(at.clone()))],
                "give --at as a UTC time, such as 2026-12-01T09:00:00Z",
            )
        })?,
        None => second(host.settings().now),
    };
    let mut runs = runs(host)?;
    let mut rows = Vec::new();
    let mut judged = Vec::new();
    for held in schedules(host)? {
        let Held { name, path, read } = held;
        let Runs { read: done, unread } = runs.remove(&name).unwrap_or_default();
        let warnings = unread.into_iter().map(warning).collect();
        let row = match read {
            Err(code) => Row {
                name,
                schedule: path,
                summary: None,
                state: None,
                slot: None,
                harness: None,
                machine: None,
                last_run: None,
                code: Some(code),
                warnings,
            },
            Ok(readable) => {
                let schedule = &readable.schedule;
                let meant = |wanted: &Option<String>, meant: &Option<String>| {
                    wanted.is_none() || meant.is_none() || wanted == meant
                };
                if !meant(&given.harness, &schedule.harness)
                    || !meant(&given.machine, &schedule.machine)
                {
                    continue;
                }
                let found = judge(&readable.slots, readable.grace, &done, now);
                judged.push(Judgement {
                    name: name.clone(),
                    path: path.clone(),
                    state: found.state,
                    slot: found.slot.map(utc),
                    summary: schedule.summary.clone(),
                    grace: schedule.grace.clone(),
                });
                Row {
                    name,
                    schedule: path,
                    summary: Some(schedule.summary.clone()),
                    state: Some(found.state),
                    slot: found.slot.map(utc),
                    harness: schedule.harness.clone(),
                    machine: schedule.machine.clone(),
                    last_run: found.last.map(|run| LastRun {
                        run: run.path.clone(),
                        outcome: run.outcome,
                        at: run.when.clone(),
                    }),
                    code: None,
                    warnings,
                }
            }
        };
        rows.push(row);
    }
    let order = |row: &Row| Order {
        state: row.state,
        degraded: row.code.is_some(),
        warned: !row.warnings.is_empty(),
        name: row.name.clone(),
    };
    rows.sort_by_key(order);
    let total = rows.len();
    let listed: Vec<Row> = (rows.into_iter())
        .filter(|row| {
            given.all
                || row.code.is_some()
                || !row.warnings.is_empty()
                || matches!(row.state, Some(State::Missed | State::Due))
        })
        .collect();
    let applied = given.apply.then(|| apply::apply(host, &judged));
    let output = Output {
        at: utc(now),
        hidden: total - listed.len(),
        rows: listed,
        applied,
    };
    Ok(serde_json::to_value(output).expect("Output holds only strings, numbers and lists"))
}

fn warning(unread: Unread) -> Warning {
    Warning {
        run: unread.run,
        code: unread.code,
    }
}
