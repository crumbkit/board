//! A grant's state, derived each time it is read and never stored: invalid
//! when its fields are not what `grant` would write; expired at `until`;
//! active for a process grant or one whose effect the owner signed; refused
//! when the owner refused its effect; pending otherwise (the lifecycle record
//! of the change that added the plugin).
//!
//! Only a grant at `/bypasses/<id>` in the board the gate runs in counts.
//! A record elsewhere, deeper under `/bypasses/`, or in a mounted
//! repository is never read, so a file committed to a mounted repository,
//! such as a test fixture, is never a grant.

use std::time::{Duration, SystemTime};

use board_model::{Code, LogicalPath, bypass_classify, moment};
use board_ops::{Host, Limit, PluginError, Shown, literal};
use board_plugin::shape::Record;
use serde::Serialize;
use serde_json::Value;

use crate::grant::{MOST_MINUTES, REASON_WORDS};
use crate::records::{Class, GrantRecord};
use crate::{GRANT, refused};

/// A grant as a query read it.
pub(crate) struct Held {
    pub(crate) path: String,
    pub(crate) record: GrantRecord,
}

/// Each grant at `/bypasses/<id>` in this board whose fields `condition`,
/// SQL over `body`, admits, newest first. A row that does not read as a
/// grant is left out. A record of this board is the one whose working-tree
/// path is its logical path; a mounted repository's record is under the
/// mount's path, which its own path does not name.
pub(crate) fn grants(host: &dyn Host, condition: &str) -> Result<Vec<Held>, PluginError> {
    let sql = format!(
        "SELECT logical, body FROM records WHERE type = {} \
         AND logical GLOB '/bypasses/*' AND logical NOT GLOB '/bypasses/*/*' \
         AND '/' || path = logical || '.json' AND {condition} \
         ORDER BY json_extract(body, '$.at') DESC, logical DESC",
        literal(GrantRecord::TYPE)
    );
    let report =
        (host.query(&sql, Limit::ALL)).map_err(|error| refused("query", &error.refusal()))?;
    Ok((report.rows.into_iter())
        .filter_map(|row| {
            let path = row.first()?.as_str()?.to_owned();
            let body = match row.get(1)? {
                Value::String(text) => serde_json::from_str(text).ok()?,
                other => other.clone(),
            };
            let record = serde_json::from_value(body).ok()?;
            Some(Held { path, record })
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
    /// Its fields are not what `grant` writes, so it never admits.
    Invalid,
}

/// How an active grant was approved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum How {
    /// A process grant, which needs no one's approval.
    Granted,
    /// The owner signed its effect with Touch ID.
    Signed,
}

/// A grant's state, how it came to it, and for an invalid one why.
pub(crate) struct Derived {
    pub(crate) state: State,
    pub(crate) how: Option<How>,
    pub(crate) why: Option<String>,
}

/// Why `record` is not a grant `grant` would write at `now`, if it is not:
/// its class is not the one the registry gives its gate and scope, its
/// `at` is after `now` or not before `until`, its window is longer than
/// [`MOST_MINUTES`], or its reason is shorter than [`REASON_WORDS`].
pub(crate) fn invalid(record: &GrantRecord, now: SystemTime) -> Option<String> {
    let class = match bypass_classify(&record.gate, &record.scope) {
        Ok(class) => Class::from(class),
        Err(_) => return Some(format!("{} for {} is no gate", record.gate, record.scope)),
    };
    if class != record.class {
        return Some(format!(
            "it holds class {}, and the registry classes {} for {} as {}",
            record.class.as_str(),
            record.gate,
            record.scope,
            class.as_str()
        ));
    }
    let (Some(at), Some(until)) = (moment(&record.at), moment(&record.until)) else {
        return Some("its at or until is not a time".to_owned());
    };
    if at > now {
        return Some(format!("its at {} is after now", record.at));
    }
    if until <= at || until.duration_since(at).unwrap_or_default() > window() {
        return Some(format!(
            "it counts from {} to {}, where a grant counts for 1 to {MOST_MINUTES} minutes",
            record.at, record.until
        ));
    }
    let words = record.reason.split_whitespace().count();
    (words < REASON_WORDS)
        .then(|| format!("its reason has {words} words, fewer than {REASON_WORDS}"))
}

/// The longest a grant counts.
fn window() -> Duration {
    Duration::from_secs(u64::from(MOST_MINUTES) * 60)
}

/// The state of `held` at `now`. It reads the owner's signature without
/// asking. An answer to the grant's question counts for nothing, since any
/// writer of the board can write one under any name.
pub(crate) fn derive(
    host: &dyn Host,
    held: &Held,
    now: SystemTime,
) -> Result<Derived, PluginError> {
    let derived = |state, how| Derived {
        state,
        how,
        why: None,
    };
    if let Some(why) = invalid(&held.record, now) {
        return Ok(Derived {
            state: State::Invalid,
            how: None,
            why: Some(why),
        });
    }
    if moment(&held.record.until).is_none_or(|until| until <= now) {
        return Ok(derived(State::Expired, None));
    }
    if !held.record.class.signed() {
        return Ok(derived(State::Active, Some(How::Granted)));
    }
    let at: LogicalPath = (held.path.parse()).expect("a queried path is a logical path");
    let shown = Shown::Record(serde_json::to_vec(&held.record).expect("a grant serializes"));
    match host.decided(GRANT, &at, Some(&shown)) {
        // An approval that names no effect is the owner's own capability,
        // which no plugin asks; it is no signature.
        Ok(Some(report)) if report.effect.is_some() => {
            Ok(derived(State::Active, Some(How::Signed)))
        }
        Ok(_) => Ok(derived(State::Pending, None)),
        Err(refusal) if refusal.code.as_str() == Code::SettingsRefused.as_str() => {
            Ok(derived(State::Refused, None))
        }
        Err(refusal) => Err(refused("decide", &refusal)),
    }
}
