//! `ran`: records one run of a schedule, named by when it started. The
//! slot it ran for defaults to the schedule's latest slot at or before now,
//! so whatever fires a schedule needs no cadence code of its own.

use board_ops::{Host, PluginError, printed_by};
use board_plugin::shape::{BoardPath, Person, Prose, Record, SessionId, Slug, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::add::actor;
use crate::records::{Outcome, RunRecord, SCHEDULES};
use crate::slots::{instant, second, utc};
use crate::stored::{existing, schedule};
use crate::{PLUGIN, refusal};

/// The run to record.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RanInput")]
pub(crate) struct Input {
    /// The schedule's path, such as /schedules/weekly-sweep.
    #[schemars(with = "BoardPath")]
    schedule: String,
    /// How the run ended: ok, failed or skipped.
    outcome: Outcome,
    /// The slot it ran for, in UTC; the schedule's latest slot at or before now when left out.
    #[schemars(with = "Option<Timestamp>")]
    due: Option<String>,
    /// When it started, in UTC; when it finished when left out.
    #[schemars(with = "Option<Timestamp>")]
    started: Option<String>,
    /// When it finished, in UTC; now when left out.
    #[schemars(with = "Option<Timestamp>")]
    finished: Option<String>,
    /// Why it failed or was skipped.
    #[schemars(with = "Option<Prose>")]
    note: Option<String>,
    /// The harness it ran in, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    harness: Option<String>,
    /// The machine it ran on; this machine's label when left out.
    #[schemars(with = "Option<Slug>")]
    machine: Option<String>,
    /// The session that ran it, by its local_ id.
    #[schemars(with = "Option<SessionId>")]
    session: Option<String>,
    /// The program that ran it, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    program: Option<String>,
    /// The person who ran it, such as ana.
    #[schemars(with = "Option<Person>")]
    person: Option<String>,
    /// The name the agent that ran it was given.
    #[schemars(with = "Option<Prose>")]
    agent: Option<String>,
}

/// The run written and the slot it ran for.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "RanOutput", deny_unknown_fields)]
pub(crate) struct Output {
    path: String,
    due: String,
}

pub(crate) fn ran(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input(PLUGIN, "ran", input)?;
    let read = schedule(host, &given.schedule)?;
    let name = (given.schedule.strip_prefix(SCHEDULES)).unwrap_or(&given.schedule);
    let now = board_model::utc_seconds(host.settings().now);
    let finished = given.finished.clone().unwrap_or(now);
    let started = given.started.clone().unwrap_or_else(|| finished.clone());
    let due = if let Some(due) = given.due.clone() {
        due
    } else {
        let at = second(host.settings().now);
        let slot = read.slots.latest(at).ok_or_else(|| {
            refusal(
                "schedules::run::no_slot",
                format!(
                    "{} has no slot at or before now, so the slot this run is for is not known; \
                     nothing was written",
                    given.schedule
                ),
                &[("schedule", json!(given.schedule))],
                "name the slot with --due, such as --due 2026-12-01T09:00:00Z",
            )
        })?;
        utc(slot)
    };
    let stamp = instant(&started).map_or_else(|| started.clone(), utc);
    let stamp: String = stamp.chars().filter(|c| !matches!(c, '-' | ':')).collect();
    let path = format!("{SCHEDULES}{name}/runs/{stamp}");
    let machine = given.machine.clone().or_else(|| machine(host));
    let by = actor(
        host,
        given.session.clone(),
        given.program.clone(),
        given.person.clone(),
        given.agent.clone(),
    );
    let record = json!({
        "$type": RunRecord::TYPE,
        "schedule": given.schedule,
        "due": due,
        "started": started,
        "finished": finished,
        "outcome": given.outcome,
        "note": given.note,
        "harness": given.harness,
        "machine": machine,
        "by": by,
    });
    let record: Map<String, Value> = (record.as_object().into_iter().flatten())
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let taken = || taken(&path, &started);
    if existing(host, &path)?.is_some() {
        return Err(taken());
    }
    let line = json!({"path": path, "expect": "none", "record": record});
    host.put(&[line]).map_err(|error| {
        let refused = error.refusal();
        if refused.code.as_str() == board_model::Code::PutStale.as_str() {
            taken()
        } else {
            PluginError::board_refused(PLUGIN, "put --batch", &refused)
        }
    })?;
    Ok(json!(Output { path, due }))
}

/// `schedules::run::exists`: a run that started in the same second as
/// `started` is already at `path`, which names a run by its start to the
/// second. The hint names the next second.
fn taken(path: &str, started: &str) -> PluginError {
    let next = instant(started).map_or_else(|| "a later second".to_owned(), |at| utc(at + 1));
    refusal(
        "schedules::run::exists",
        format!(
            "a run that started in the same second is already at {path}, which names a run by \
             when it started, so nothing was written"
        ),
        &[("run", json!(path))],
        &format!(
            "record this run with a later start, such as --started {next}, or run the command \
             again a second from now"
        ),
    )
}

/// This machine's label, as `board_ops::machine` reads it through `host`,
/// or none.
fn machine(host: &dyn Host) -> Option<String> {
    let environment = &host.settings().environment.0;
    let variable = |name: &str| {
        (environment.iter())
            .find(|(each, _)| each == name)
            .map(|(_, value)| value.to_string_lossy().into_owned())
    };
    let printed = |program: &str, arguments: &[&str], succeeded: bool| {
        printed_by(&|run| host.run(run).ok(), program, arguments, succeeded)
    };
    board_ops::machine(&variable, &printed)
}
