//! `add`: writes a schedule from flags. Every field is checked before the
//! put, so a refused schedule writes nothing.

use board_ops::{Host, PluginError};
use board_plugin::shape::{
    Actor, CallName, Cron, Duration, Person, Prose, Record, SessionId, Slug, Summary, TimeZone,
    Timestamp,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::records::{Action, Cadence, SCHEDULES, ScheduleRecord};
use crate::slots::{Slots, seconds};
use crate::stored::{default_zone, existing};
use crate::{PLUGIN, SESSION_VARIABLES, refusal};

/// The schedule to write.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AddInput")]
pub(crate) struct Input {
    /// The schedule's name, the last segment of its path under /schedules/.
    #[schemars(with = "Slug")]
    name: String,
    /// What the schedule is for, in one line.
    #[schemars(with = "Summary")]
    summary: String,
    /// A cron expression of five fields, such as `0 9 * * 1-5`.
    #[schemars(with = "Option<Cron>")]
    cron: Option<String>,
    /// The IANA zone the cron is read in, such as Europe/London; this machine's when left out.
    #[schemars(with = "Option<TimeZone>")]
    tz: Option<String>,
    /// The interval between slots, such as `1h` or `1d`.
    #[schemars(with = "Option<Duration>")]
    every: Option<String>,
    /// The first slot of --every, in UTC; now when left out.
    #[schemars(with = "Option<Timestamp>")]
    from: Option<String>,
    /// The one slot of a one-shot schedule, in UTC.
    #[schemars(with = "Option<Timestamp>")]
    at: Option<String>,
    /// How late a slot may run before it counts as missed, such as `30m`.
    #[schemars(with = "Duration")]
    grace: String,
    /// The prompt to run at each slot.
    #[schemars(with = "Option<Prose>")]
    prompt: Option<String>,
    /// The title of the task to file at each slot.
    #[serde(rename = "task-title")]
    #[schemars(with = "Option<Summary>")]
    task_title: Option<String>,
    /// The body of that task.
    #[serde(rename = "task-text")]
    #[schemars(with = "Option<Prose>")]
    task_text: Option<String>,
    /// The plugin call to make at each slot, such as `plans.stale`.
    #[schemars(with = "Option<CallName>")]
    call: Option<String>,
    /// The call's input object, given on stdin.
    #[serde(rename = "input")]
    arguments: Option<Map<String, Value>>,
    /// The harness it is meant for, such as claude-code; any when left out.
    #[schemars(with = "Option<Slug>")]
    harness: Option<String>,
    /// The machine it is meant for; any when left out.
    #[schemars(with = "Option<Slug>")]
    machine: Option<String>,
    /// Replace a schedule of the same name.
    #[serde(default)]
    replace: bool,
    /// The session that writes it, by its local_ id.
    #[schemars(with = "Option<SessionId>")]
    session: Option<String>,
    /// The program that writes it, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    program: Option<String>,
    /// The person who writes it, such as ana.
    #[schemars(with = "Option<Person>")]
    person: Option<String>,
    /// The name the agent that writes it was given.
    #[schemars(with = "Option<Prose>")]
    agent: Option<String>,
}

/// The schedule written, and whether it replaced one.
#[derive(Debug, Serialize, JsonSchema)]
#[schemars(rename = "AddOutput", deny_unknown_fields)]
pub(crate) struct Output {
    path: String,
    replaced: bool,
}

pub(crate) fn add(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input(PLUGIN, "add", input)?;
    let action = action(&given)?;
    let cadence = cadence(host, &given)?;
    if seconds(&given.grace).is_none() {
        return Err(refusal(
            "schedules::grace::invalid",
            format!("{:?} is no length of time", given.grace),
            &[("field", json!("grace"))],
            "give --grace as whole units, such as 30m or 1h30m",
        ));
    }
    let path = format!("{SCHEDULES}{}", given.name);
    let held = existing(host, &path)?;
    if held.is_some() && !given.replace {
        return Err(refusal(
            "schedules::schedule::exists",
            format!("a schedule is already at {path}, so nothing was written"),
            &[("path", json!(path))],
            "add --replace true to replace it, or choose another --name",
        ));
    }
    let record = json!({
        "$type": ScheduleRecord::TYPE,
        "summary": given.summary,
        "cadence": cadence,
        "grace": given.grace,
        "action": action,
        "harness": given.harness,
        "machine": given.machine,
        "by": by(host, &given),
    });
    let record: Map<String, Value> = (record.as_object().into_iter().flatten())
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let expect = held.clone().unwrap_or_else(|| "none".to_owned());
    let line = json!({"path": path, "expect": expect, "record": record});
    (host.put(&[line]))
        .map_err(|error| PluginError::board_refused(PLUGIN, "put --batch", &error.refusal()))?;
    Ok(json!(Output {
        path,
        replaced: held.is_some(),
    }))
}

/// The one action the flags name, or `schedules::action::invalid`.
fn action(given: &Input) -> Result<Action, PluginError> {
    let named = [
        given.prompt.is_some(),
        given.task_title.is_some(),
        given.call.is_some(),
    ];
    let stray = (given.task_text.is_some() && given.task_title.is_none())
        || (given.arguments.is_some() && given.call.is_none());
    let action = match (&given.prompt, &given.task_title, &given.call) {
        _ if stray || named.iter().filter(|named| **named).count() != 1 => None,
        (Some(prompt), _, _) => Some(Action::Prompt {
            prompt: prompt.clone(),
        }),
        (_, Some(title), _) => Some(Action::Task {
            title: title.clone(),
            text: given.task_text.clone(),
        }),
        (_, _, Some(call)) => Some(Action::Call {
            call: call.clone(),
            input: given.arguments.clone(),
        }),
        _ => None,
    };
    action.ok_or_else(|| {
        refusal(
            "schedules::action::invalid",
            "a schedule does exactly one thing: --prompt, --task-title (with --task-text), or \
             --call (with its input on stdin)"
                .to_owned(),
            &[("field", json!("action"))],
            "give one of --prompt, --task-title or --call, such as --prompt 'Run the weekly sweep.'",
        )
    })
}

/// The one cadence the flags name, checked, or `schedules::cadence::invalid`
/// naming the field. A cron with no --tz gets this machine's zone, and
/// --every with no --from starts now.
fn cadence(host: &dyn Host, given: &Input) -> Result<Cadence, PluginError> {
    let mut cadence = Cadence {
        cron: given.cron.clone(),
        tz: given.tz.clone(),
        every: given.every.clone(),
        from: given.from.clone(),
        at: given.at.clone(),
    };
    if cadence.cron.is_some() && cadence.tz.is_none() {
        cadence.tz = Some(default_zone());
    }
    if cadence.every.is_some() && cadence.from.is_none() {
        cadence.from = Some(board_model::utc_seconds(host.settings().now));
    }
    Slots::of(&cadence, "UTC").map_err(|bad| {
        let example = match bad.field {
            "cadence.cron" => "--cron '0 9 * * 1-5'",
            "cadence.tz" => "--tz Europe/London",
            "cadence.every" => "--every 1h",
            "cadence.from" | "cadence.at" => "--at 2026-12-01T09:00:00Z",
            _ => "one of --cron '0 9 * * 1-5', --every 1h or --at 2026-12-01T09:00:00Z",
        };
        refusal(
            "schedules::cadence::invalid",
            bad.why,
            &[("field", json!(bad.field))],
            &format!("give {example}"),
        )
    })?;
    Ok(cadence)
}

/// Who writes the schedule: the flags, or else the session the environment
/// names, or none.
pub(crate) fn actor(
    host: &dyn Host,
    session: Option<String>,
    program: Option<String>,
    person: Option<String>,
    agent: Option<String>,
) -> Option<Actor> {
    let session = session.or_else(|| {
        let environment = &host.settings().environment;
        (SESSION_VARIABLES.iter())
            .filter_map(|name| environment.get(name).and_then(|value| value.to_str()))
            .find(|id| board_plugin::shape::session_id(id))
            .map(str::to_owned)
    });
    Actor::of(session, program, person, agent)
}

fn by(host: &dyn Host, given: &Input) -> Option<Actor> {
    actor(
        host,
        given.session.clone(),
        given.program.clone(),
        given.person.clone(),
        given.agent.clone(),
    )
}
