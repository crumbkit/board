//! `due --apply true`: one open task for each missed schedule, found by its
//! exact title, filed with `tasks.add` in the default notes repository and
//! closed with `tasks.done` once a later run is recorded, as autosync keeps
//! a task for a failing board. A task write that is refused is reported in
//! `failures`, and the next apply tries again.

use board_ops::{Host, Limit, literal};
use board_plugin::Target;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::state::State;

/// A schedule as `due` judged it, with what its task says.
#[derive(Debug)]
pub(crate) struct Judgement {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) state: State,
    pub(crate) slot: Option<String>,
    pub(crate) summary: String,
    pub(crate) grace: String,
}

/// The tasks this apply opened and closed, and each task write that was
/// refused.
#[derive(Debug, Default, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Applied {
    opened: Vec<Kept>,
    closed: Vec<Kept>,
    failures: Vec<Failure>,
}

/// A schedule and its task.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Kept {
    schedule: String,
    task: String,
}

/// A schedule whose task could not be read or written, with Board's or
/// the tasks plugin's code and message.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Failure {
    schedule: String,
    code: String,
    message: String,
}

/// Opens a task for each missed schedule that has none open, and closes
/// the open task of each schedule whose latest slot has a run.
pub(crate) fn apply(host: &dyn Host, judged: &[Judgement]) -> Applied {
    let mut applied = Applied::default();
    for schedule in judged {
        let failed = |code: &str, message: String| Failure {
            schedule: schedule.path.clone(),
            code: code.to_owned(),
            message,
        };
        let open = match open_task(host, &schedule.name) {
            Ok(open) => open,
            Err((code, message)) => {
                applied.failures.push(failed(&code, message));
                continue;
            }
        };
        let (capability, input) = match (schedule.state, &open) {
            (State::Missed, None) => (
                "add",
                json!({"title": title(&schedule.name), "text": body(schedule)}),
            ),
            (State::Ok | State::Done, Some(task)) => ("done", json!({"path": task, "push": false})),
            _ => continue,
        };
        match call(host, capability, &input) {
            Ok(output) => {
                let task = (output.get("path").and_then(Value::as_str))
                    .map(str::to_owned)
                    .or(open)
                    .unwrap_or_default();
                let kept = Kept {
                    schedule: schedule.path.clone(),
                    task,
                };
                if capability == "add" {
                    applied.opened.push(kept);
                } else {
                    applied.closed.push(kept);
                }
            }
            Err((code, message)) => applied.failures.push(failed(&code, message)),
        }
    }
    applied
}

/// The output of `tasks.<capability>` with `input`, or the refusal's code
/// and message.
fn call(host: &dyn Host, capability: &str, input: &Value) -> Result<Value, (String, String)> {
    let target: Target = (format!("tasks.{capability}").parse())
        .expect("tasks.add and tasks.done are targets a test calls");
    (host.call(&target, input))
        .map(|report| report.output)
        .map_err(|refusal| (refusal.code.as_str().to_owned(), refusal.message))
}

/// The title of a missed schedule's task, by which it is found again.
pub(crate) fn title(name: &str) -> String {
    format!("The {name} schedule missed a run")
}

/// The body of a missed schedule's task.
fn body(schedule: &Judgement) -> String {
    let slot = schedule.slot.as_deref().unwrap_or("its slot");
    format!(
        "{} ({}) had no run recorded for its slot at {slot} within its grace of {}.\n\nRun the \
         work it names, then record the run with `board schedules ran --schedule {} --outcome \
         ok`. This task closes itself the next time `board schedules due --apply true` finds the \
         run.",
        schedule.path, schedule.summary, schedule.grace, schedule.path
    )
}

/// The path of the open task titled for `name`'s schedule, if there is
/// one, in the board's own tasks or a mounted notes repository's.
fn open_task(host: &dyn Host, name: &str) -> Result<Option<String>, (String, String)> {
    let sql = format!(
        "SELECT logical FROM records WHERE type IN ('tasks/task/v2', 'tasks/task/v3') \
         AND (logical GLOB '/tasks/*' OR logical GLOB '/repos/*/tasks/*') \
         AND json_extract(body, '$.title') = {} AND json_extract(body, '$.status') = 'open' \
         ORDER BY logical LIMIT 1",
        literal(&title(name))
    );
    let report = host.query(&sql, Limit::ALL).map_err(|error| {
        let refusal = error.refusal();
        (refusal.code.as_str().to_owned(), refusal.message)
    })?;
    Ok((report.rows.first())
        .and_then(|row| row.first())
        .and_then(Value::as_str)
        .map(str::to_owned))
}
