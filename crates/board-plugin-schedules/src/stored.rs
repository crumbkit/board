//! The schedules and runs in this board's own `/schedules/`, read through
//! one query each. A record Board marks degraded for anything but the tree,
//! or that the plugin cannot read, is kept with the code that says why, so
//! `due` can list it.

use std::collections::BTreeMap;

use board_model::parse_json;
use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::{Record, TREE_CODES};
use serde::Deserialize;
use serde_json::Value;

use crate::records::{Cadence, Outcome, RunRecord, SCHEDULES, ScheduleRecord};
use crate::slots::{Slots, instant, seconds};
use crate::state::Run;
use crate::{PLUGIN, refusal};

/// Every record directly in `/schedules/` that claims to be a schedule.
const SCHEDULE_ROWS: &str = "SELECT logical, code, body FROM records \
     WHERE type = 'schedules/schedule/v1' AND logical GLOB '/schedules/*' \
     AND logical NOT GLOB '/schedules/*/*' ORDER BY logical";

/// Every entry in a schedule's `runs/` folder, whatever its type.
const RUN_ROWS: &str = "SELECT logical, type, code, body FROM records \
     WHERE logical GLOB '/schedules/*/runs/*' ORDER BY logical";

/// A schedule as `due` reads it; any other field is ignored.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Schedule {
    pub(crate) summary: String,
    pub(crate) cadence: Cadence,
    pub(crate) grace: String,
    pub(crate) harness: Option<String>,
    pub(crate) machine: Option<String>,
}

/// A run as `due` reads it; any other field is ignored.
#[derive(Clone, Debug, Deserialize)]
struct Ran {
    due: String,
    started: String,
    finished: Option<String>,
    outcome: Outcome,
}

/// A schedule read and checked: its slots and grace in seconds.
#[derive(Debug)]
pub(crate) struct Readable {
    pub(crate) schedule: Schedule,
    pub(crate) slots: Slots,
    pub(crate) grace: i64,
}

/// One schedule in the board, by name: readable, or the code that says why
/// not.
#[derive(Debug)]
pub(crate) struct Held {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) read: Result<Readable, String>,
}

/// A run that cannot be read: its path and the code that says why.
#[derive(Clone, Debug)]
pub(crate) struct Unread {
    pub(crate) run: String,
    pub(crate) code: String,
}

/// Each schedule's runs, by schedule name: those read, and those that
/// cannot be.
#[derive(Debug, Default)]
pub(crate) struct Runs {
    pub(crate) read: Vec<Run>,
    pub(crate) unread: Vec<Unread>,
}

/// The zone a cron with no `tz` is read in: this machine's, else UTC.
pub(crate) fn default_zone() -> String {
    board_model::Zone::system_name().unwrap_or_else(|| "UTC".to_owned())
}

fn rows(host: &dyn Host, sql: &str) -> Result<Vec<Vec<Value>>, PluginError> {
    let report = (host.query(sql, Limit::ALL))
        .map_err(|error| PluginError::board_refused(PLUGIN, "query", &error.refusal()))?;
    Ok(report.rows)
}

/// A record's body as JSON, or the code that says why it cannot be read:
/// Board's own code, unless that code is about the tree only.
fn body(code: &Value, body: &Value, unreadable: &str) -> Result<Value, String> {
    if let Some(code) = code.as_str()
        && !TREE_CODES.contains(&code)
    {
        return Err(code.to_owned());
    }
    (body.as_str())
        .and_then(|text| parse_json(text.as_bytes()).ok())
        .ok_or_else(|| unreadable.to_owned())
}

/// A schedule's body read and its cadence and grace checked.
pub(crate) fn readable(record: &Value, zone: &str) -> Result<Readable, String> {
    let schedule =
        Schedule::deserialize(record).map_err(|_| "schedules::schedule::unreadable".to_owned())?;
    let slots =
        Slots::of(&schedule.cadence, zone).map_err(|_| "schedules::cadence::invalid".to_owned())?;
    let grace = seconds(&schedule.grace).ok_or_else(|| "schedules::grace::invalid".to_owned())?;
    Ok(Readable {
        schedule,
        slots,
        grace,
    })
}

/// Every schedule in `/schedules/`, by path.
pub(crate) fn schedules(host: &dyn Host) -> Result<Vec<Held>, PluginError> {
    let zone = default_zone();
    let mut held = Vec::new();
    for row in rows(host, SCHEDULE_ROWS)? {
        let [Value::String(path), code, text, ..] = &row[..] else {
            continue;
        };
        let Some(name) = path.strip_prefix(SCHEDULES) else {
            continue;
        };
        let read = body(code, text, "schedules::schedule::unreadable")
            .and_then(|record| readable(&record, &zone));
        held.push(Held {
            name: name.to_owned(),
            path: path.clone(),
            read,
        });
    }
    Ok(held)
}

/// Every run in `/schedules/<name>/runs/`, by schedule name. An entry there
/// that is no run, or a run that cannot be read, is kept unread with the
/// code that says why.
pub(crate) fn runs(host: &dyn Host) -> Result<BTreeMap<String, Runs>, PluginError> {
    let mut found: BTreeMap<String, Runs> = BTreeMap::new();
    for row in rows(host, RUN_ROWS)? {
        let [Value::String(path), kind, code, text, ..] = &row[..] else {
            continue;
        };
        let Some((name, _)) = (path.strip_prefix(SCHEDULES)).and_then(|rest| rest.split_once('/'))
        else {
            continue;
        };
        let runs = found.entry(name.to_owned()).or_default();
        let unreadable = "schedules::run::unreadable";
        let read = if kind.as_str() == Some(RunRecord::TYPE) {
            body(code, text, unreadable).and_then(|record| run(path, &record))
        } else {
            Err(unreadable.to_owned())
        };
        match read {
            Ok(read) => runs.read.push(read),
            Err(code) => runs.unread.push(Unread {
                run: path.clone(),
                code,
            }),
        }
    }
    Ok(found)
}

/// A run's body read, with its times checked.
fn run(path: &str, record: &Value) -> Result<Run, String> {
    let unreadable = || "schedules::run::unreadable".to_owned();
    let ran = Ran::deserialize(record).map_err(|_| unreadable())?;
    let when = ran.finished.unwrap_or(ran.started);
    Ok(Run {
        path: path.to_owned(),
        due: instant(&ran.due).ok_or_else(unreadable)?,
        at: instant(&when).ok_or_else(unreadable)?,
        when,
        outcome: ran.outcome,
    })
}

/// The schedule at `path`, or `schedules::schedule::not_found`.
pub(crate) fn schedule(host: &dyn Host, path: &str) -> Result<Readable, PluginError> {
    let sql = format!(
        "SELECT logical, code, body FROM records WHERE type = {} AND logical = {}",
        literal(ScheduleRecord::TYPE),
        literal(path)
    );
    let found = rows(host, &sql)?;
    let Some([_, code, text, ..]) = found.first().map(Vec::as_slice) else {
        return Err(refusal(
            "schedules::schedule::not_found",
            format!("no schedule is at {path}"),
            &[("schedule", Value::from(path))],
            "run `board schedules due --all true` to list every schedule, then name one of their \
             paths with --schedule; `board call schedules.due --all true` lists them too",
        ));
    };
    body(code, text, "schedules::schedule::unreadable")
        .and_then(|record| readable(&record, &default_zone()))
        .map_err(|code| {
            refusal(
                "schedules::schedule::unreadable",
                format!("the schedule at {path} cannot be read ({code}), so no run was recorded"),
                &[("schedule", Value::from(path)), ("code", Value::from(code))],
                "run `board check` on the schedule's path to see what is wrong, fix it with \
                 `board schedules add --replace true`, then record the run again",
            )
        })
}

/// The blob of the record at `path`, when one is there.
pub(crate) fn existing(host: &dyn Host, path: &str) -> Result<Option<String>, PluginError> {
    let sql = format!("SELECT blob FROM records WHERE logical = {}", literal(path));
    Ok(rows(host, &sql)?
        .first()
        .and_then(|row| row.first())
        .and_then(Value::as_str)
        .map(str::to_owned))
}
