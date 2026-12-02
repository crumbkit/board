//! `ran`'s input and output, whose schemas the manifest lists. The shipped
//! starlark code, main.star, records the run.

use board_plugin::shape::{BoardPath, Person, Prose, SessionId, Slug, Timestamp};
use schemars::JsonSchema;

use crate::records::Outcome;

/// The run to record.
#[derive(Debug, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "RanInput")]
pub struct Input {
    /// The schedule's path, such as /schedules/weekly-sweep.
    #[schemars(with = "BoardPath")]
    pub schedule: String,
    /// How the run ended: ok, failed or skipped.
    pub outcome: Outcome,
    /// The slot it ran for, in UTC; the schedule's latest slot at or before now when left out.
    #[schemars(with = "Option<Timestamp>")]
    pub due: Option<String>,
    /// When it started, in UTC; when it finished when left out.
    #[schemars(with = "Option<Timestamp>")]
    pub started: Option<String>,
    /// When it finished, in UTC; now when left out.
    #[schemars(with = "Option<Timestamp>")]
    pub finished: Option<String>,
    /// Why it failed or was skipped.
    #[schemars(with = "Option<Prose>")]
    pub note: Option<String>,
    /// The harness it ran in, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    pub harness: Option<String>,
    /// The machine it ran on; this machine's label when left out.
    #[schemars(with = "Option<Slug>")]
    pub machine: Option<String>,
    /// The session that ran it, by its local_ id.
    #[schemars(with = "Option<SessionId>")]
    pub session: Option<String>,
    /// The program that ran it, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    pub program: Option<String>,
    /// The person who ran it, such as ana.
    #[schemars(with = "Option<Person>")]
    pub person: Option<String>,
    /// The name the agent that ran it was given.
    #[schemars(with = "Option<Prose>")]
    pub agent: Option<String>,
}

/// The run written and the slot it ran for.
#[derive(Debug, JsonSchema)]
#[schemars(rename = "RanOutput", deny_unknown_fields)]
pub struct Output {
    pub path: String,
    pub due: String,
}
