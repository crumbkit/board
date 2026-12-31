//! Native read-only host answers for `board.locate`, `board.query`,
//! `board.log`, `board.capabilities` and `board.context`.

use board_model::{Code, Location, LogicalPath};
use board_plugin_runtime::Refusal;
use serde_json::{Value, json};

use super::{Served, logical, refusal};
use crate::{Absent, Host, Limit};

/// The variables that may name the calling session by its `local_` id, in
/// the order read.
const SESSION_VARIABLES: [&str; 2] = ["BOARD_SESSION", "CLAUDE_CODE_HOST_SESSION_ID"];

/// The variable read after [`SESSION_VARIABLES`]: Claude Code's own session
/// id, set outside the desktop app too, without its `local_` prefix.
pub(crate) const BARE_SESSION_VARIABLE: &str = "CLAUDE_CODE_SESSION_ID";

fn located_value(display: &LogicalPath, path: &str, location: &Location, exists: bool) -> Value {
    json!({
        "display": display.to_string(),
        "path": path,
        "repository": location.board.repository.to_string_lossy(),
        "mounts": location.pointers.len(),
        "exists": exists,
    })
}

impl Served<'_> {
    /// Where `path` resolves through any link or mount, or where a file
    /// written there would be when `missing` is set.
    pub(super) fn locate(&self, path: &str, missing: bool) -> Result<Value, Refusal> {
        let at = logical(path)?;
        let mut read = (self.host.get_each(std::slice::from_ref(&at)))
            .map_err(|error| refusal(&error.refusal("get")))?;
        match read.pop() {
            Some(Ok(report)) => Ok(located_value(
                &report.display,
                &report.location.path,
                &report.location,
                true,
            )),
            Some(Err(error))
                if matches!(error, crate::ReadError::NotARecord { .. })
                    || error.code() == Code::PathNotFound
                    || (missing && error.code() == Code::JsonTooLarge) =>
            {
                if !missing {
                    return Ok(Value::Null);
                }
                let mut answered = (self.host.refs(&[at], Absent::Locate, &[]))
                    .map_err(|error| refusal(&error.refusal()))?;
                match answered.pop() {
                    Some(Ok(report)) => match &report.missing {
                        Some(absent) => Ok(located_value(
                            &absent.display,
                            &absent.path,
                            &report.location,
                            false,
                        )),
                        None => Ok(located_value(
                            &report.display,
                            &report.location.path,
                            &report.location,
                            true,
                        )),
                    },
                    Some(Err(error)) if error.code() == Code::PathNotFound => Ok(Value::Null),
                    Some(Err(error)) => Err(refusal(&error.refusal())),
                    None => Ok(Value::Null),
                }
            }
            Some(Err(error)) => Err(refusal(&error.refusal("get"))),
            None => Ok(Value::Null),
        }
    }

    /// Runs read-only SQL `sql` against the board index, returning its rows.
    pub(super) fn query(&self, sql: &str) -> Result<Value, Refusal> {
        let report =
            (self.host.query(sql, Limit::ALL)).map_err(|error| refusal(&error.refusal()))?;
        Ok(Value::Array(
            report.rows.into_iter().map(Value::Array).collect(),
        ))
    }

    /// The commits that changed `path`, newest first, walked from `HEAD`.
    pub(super) fn log(&self, path: &str) -> Result<Value, Refusal> {
        let at = logical(path)?;
        let report = (self.host.log(&at)).map_err(|error| refusal(&error.refusal("log")))?;
        let entries: Vec<Value> = (report.history.changes.iter())
            .map(|change| json!({"blob": change.blob.map(|blob| blob.to_string())}))
            .collect();
        Ok(json!({
            "path": report.display.to_string(),
            "entries": entries,
            "complete": report.history.complete(),
        }))
    }

    /// Each capability of an enabled plugin mapped to `{"read_only": bool}`.
    pub(super) fn capabilities(&self) -> Value {
        let mut map = serde_json::Map::new();
        for (name, read_only) in self.host.capabilities() {
            map.insert(name, json!({"read_only": read_only}));
        }
        Value::Object(map)
    }
}

/// Who runs the code: the machine, as `ran` records it (its variable, else
/// the machine's own name), the session the environment names by a valid
/// `local_` id, else by Claude Code's bare id, the caller's remote, and the
/// board's root as `board -C` takes it.
pub(super) fn context(host: &dyn Host) -> Value {
    let settings = host.settings();
    let variable = |name: &str| {
        (settings.environment.get(name)).map(|value| value.to_string_lossy().into_owned())
    };
    let printed = |program: &str, arguments: &[&str], succeeded: bool| {
        crate::printed_by(&|run| host.run(run).ok(), program, arguments, succeeded)
    };
    let session = (SESSION_VARIABLES.iter())
        .filter_map(|name| variable(name))
        .chain(variable(BARE_SESSION_VARIABLE).map(|id| format!("local_{id}")))
        .find(|id| board_plugin::shape::session_id(id));
    let remote = match host.caller_remote() {
        crate::Origin::Url(url) => Some(url),
        _ => None,
    };
    json!({
        "machine": crate::machine(&variable, &printed),
        "session": session,
        "remote": remote,
        "root": host.board_root().map(|root| root.to_string_lossy().into_owned()),
    })
}
