//! `add`'s input and output, whose schemas the manifest lists. The
//! shipped starlark code, main.star, writes the schedule.

use board_plugin::shape::{
    CallName, Cron, Duration, Person, Prose, SessionId, Slug, Summary, TimeZone, Timestamp,
};
use schemars::JsonSchema;
use serde_json::{Map, Value};

/// The schedule to write.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AddInput")]
pub struct Input {
    /// The schedule's name, the last segment of its path under /schedules/.
    #[schemars(with = "Slug")]
    pub name: String,
    /// What the schedule is for, in one line.
    #[schemars(with = "Summary")]
    pub summary: String,
    /// A cron expression of five fields, such as `0 9 * * 1-5`.
    #[schemars(with = "Option<Cron>")]
    pub cron: Option<String>,
    /// The IANA zone the cron is read in, such as Europe/London; a cron needs one.
    #[schemars(with = "Option<TimeZone>")]
    pub tz: Option<String>,
    /// The interval between slots, such as `1h` or `1d`.
    #[schemars(with = "Option<Duration>")]
    pub every: Option<String>,
    /// The first slot of --every, in UTC; now when left out.
    #[schemars(with = "Option<Timestamp>")]
    pub from: Option<String>,
    /// The one slot of a one-shot schedule, in UTC.
    #[schemars(with = "Option<Timestamp>")]
    pub at: Option<String>,
    /// How late a slot may run before it counts as missed, such as `30m`.
    #[schemars(with = "Duration")]
    pub grace: String,
    /// The prompt to run at each slot.
    #[schemars(with = "Option<Prose>")]
    pub prompt: Option<String>,
    /// The title of the task to file at each slot.
    #[serde(rename = "task-title")]
    #[schemars(with = "Option<Summary>")]
    pub task_title: Option<String>,
    /// The body of that task.
    #[serde(rename = "task-text")]
    #[schemars(with = "Option<Prose>")]
    pub task_text: Option<String>,
    /// The plugin call to make at each slot, such as `plans.stale`.
    #[schemars(with = "Option<CallName>")]
    pub call: Option<String>,
    /// The call's input object, given on stdin.
    #[serde(rename = "input")]
    pub arguments: Option<Map<String, Value>>,
    /// The harness it is meant for, such as claude-code; any when left out.
    #[schemars(with = "Option<Slug>")]
    pub harness: Option<String>,
    /// The machine it is meant for; any when left out.
    #[schemars(with = "Option<Slug>")]
    pub machine: Option<String>,
    /// Replace a schedule of the same name.
    #[serde(default)]
    pub replace: bool,
    /// The session that writes it, by its local_ id.
    #[schemars(with = "Option<SessionId>")]
    pub session: Option<String>,
    /// The program that writes it, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    pub program: Option<String>,
    /// The person who writes it, such as ana.
    #[schemars(with = "Option<Person>")]
    pub person: Option<String>,
    /// The name the agent that writes it was given.
    #[schemars(with = "Option<Prose>")]
    pub agent: Option<String>,
}

/// The schedule written, and whether it replaced one.
#[derive(Debug, JsonSchema)]
#[schemars(rename = "AddOutput", deny_unknown_fields)]
pub struct Output {
    pub path: String,
    pub replaced: bool,
}
