//! A grant's state, derived each time it is read and never stored: expired
//! at `until`; active for a process grant, a signed one, or one the owner
//! answered with break-glass; refused when the owner refused its effect; pending
//! otherwise (the lifecycle record of the change that added the plugin).

use std::time::SystemTime;

use board_model::{Code, LogicalPath, moment};
use board_ops::{Host, Limit, PluginError, Shown, literal};
use serde::Serialize;
use serde_json::Value;

use crate::grant::{BREAK_GLASS, SIGNED};
use crate::records::{BreakGlassRecord, Class, GrantRecord};
use crate::{GRANT, refused};

/// A grant as a query read it.
pub(crate) struct Held {
    pub(crate) path: String,
    pub(crate) record: GrantRecord,
}

/// Each grant whose fields `condition`, SQL over `body`, admits, newest
/// first. A row that does not read as a grant is left out.
pub(crate) fn grants(host: &dyn Host, condition: &str) -> Result<Vec<Held>, PluginError> {
    let sql = format!(
        "SELECT logical, body FROM records WHERE type = {} AND {condition} \
         ORDER BY json_extract(body, '$.at') DESC, logical DESC",
        literal(<GrantRecord as board_plugin::shape::Record>::TYPE)
    );
    let rows = rows(host, &sql)?;
    Ok((rows.into_iter())
        .filter_map(|(path, body)| {
            let record = serde_json::from_value(body).ok()?;
            Some(Held { path, record })
        })
        .collect())
}

/// The path and body of each row `sql` gives.
pub(crate) fn rows(host: &dyn Host, sql: &str) -> Result<Vec<(String, Value)>, PluginError> {
    let report =
        (host.query(sql, Limit::ALL)).map_err(|error| refused("query", &error.refusal()))?;
    Ok((report.rows.into_iter())
        .filter_map(|row| {
            let path = row.first()?.as_str()?.to_owned();
            let body = match row.get(1)? {
                Value::String(text) => serde_json::from_str(text).ok()?,
                other => other.clone(),
            };
            Some((path, body))
        })
        .collect())
}

/// What a read found a grant to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum State {
    Active,
    Pending,
    Refused,
    Expired,
}

/// How an active grant was approved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum How {
    /// A process grant, which needs no one's approval.
    Granted,
    /// The owner signed its effect.
    Signed,
    /// The owner answered its question with break-glass.
    BreakGlass,
    /// The owner answered an owner grant's question, which lets the change
    /// go on until merge.
    Answered,
}

/// A grant's state and how it came to it.
pub(crate) struct Derived {
    pub(crate) state: State,
    pub(crate) how: Option<How>,
    /// The answer that chose break-glass, when one did.
    pub(crate) break_glass: Option<String>,
}

/// The state of `held` at `now`. `at_merge` is whether the gate is one that
/// an answered owner grant does not admit: merge, the settings write and
/// the board signature. It reads the owner's signature without asking.
pub(crate) fn derive(
    host: &dyn Host,
    held: &Held,
    now: SystemTime,
    at_merge: bool,
) -> Result<Derived, PluginError> {
    let derived = |state, how| Derived {
        state,
        how,
        break_glass: None,
    };
    if moment(&held.record.until).is_none_or(|until| until <= now) {
        return Ok(derived(State::Expired, None));
    }
    if !held.record.class.signed() {
        return Ok(derived(State::Active, Some(How::Granted)));
    }
    let at: LogicalPath = (held.path.parse()).expect("a queried path is a logical path");
    let shown = Shown::Record(serde_json::to_vec(&held.record).expect("a grant serializes"));
    match host.decided(GRANT, &at, Some(&shown)) {
        Ok(Some(_)) => return Ok(derived(State::Active, Some(How::Signed))),
        Ok(None) => {}
        Err(refusal) if refusal.code.as_str() == Code::SettingsRefused.as_str() => {
            return Ok(derived(State::Refused, None));
        }
        Err(refusal) => return Err(refused("decide", &refusal)),
    }
    let chosen = chosen(host, held.record.question.as_deref())?;
    if let Some((answer, _)) = chosen.iter().find(|(_, choice)| choice == BREAK_GLASS) {
        return Ok(Derived {
            state: State::Active,
            how: Some(How::BreakGlass),
            break_glass: Some(answer.clone()),
        });
    }
    let answered = chosen.iter().any(|(_, choice)| choice == SIGNED);
    if held.record.class == Class::Owner && answered && !at_merge {
        return Ok(derived(State::Active, Some(How::Answered)));
    }
    Ok(derived(State::Pending, None))
}

/// Each answer to `question` by a person, with the option it chose. An
/// answer that names no person, such as one only a session wrote, chooses
/// nothing here. Board cannot tell the owner's answer from another
/// person's, so a break-glass use is recorded and shown until the owner signs.
/// The query matches `question` as the answer holds it, which is right for
/// answers in this board; an answer in a mounted board names its question
/// by its own path, and is not found (a soft limit, until a gate runs in a
/// mounted board).
fn chosen(host: &dyn Host, question: Option<&str>) -> Result<Vec<(String, String)>, PluginError> {
    let Some(question) = question else {
        return Ok(Vec::new());
    };
    let sql = format!(
        "SELECT logical, body FROM records WHERE type IN ('plans/answer/v1', 'plans/answer/v2') \
         AND json_extract(body, '$.question') = {} ORDER BY logical",
        literal(question)
    );
    Ok((rows(host, &sql)?.into_iter())
        .filter(|(_, body)| body.pointer("/by/person").and_then(Value::as_str).is_some())
        .filter_map(|(path, body)| {
            let choice = body.get("choice")?.as_str()?.to_owned();
            Some((path, choice))
        })
        .collect())
}

/// The break-glass record of the grant at `grant`, if one was written.
pub(crate) fn break_glass(host: &dyn Host, grant: &str) -> Result<Option<String>, PluginError> {
    let sql = format!(
        "SELECT logical, body FROM records WHERE type = {} AND json_extract(body, '$.grant') = {}",
        literal(<BreakGlassRecord as board_plugin::shape::Record>::TYPE),
        literal(grant)
    );
    Ok(rows(host, &sql)?.into_iter().next().map(|(path, _)| path))
}
