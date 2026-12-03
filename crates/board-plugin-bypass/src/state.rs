//! A grant's state, derived each time it is read and never stored: invalid
//! when it is not committed or its fields are not what `grant` would write;
//! expired at `until`; active for a process grant or one whose effect the
//! owner signed; refused when the owner refused its effect; pending
//! otherwise (the lifecycle record of the change that added the plugin).
//!
//! Only a grant at `/bypasses/<id>` in the board the gate runs in counts,
//! and only once that board's git history holds it, so a file an agent
//! writes and deletes leaves no bypass unrecorded. A record elsewhere,
//! deeper under `/bypasses/`, or in a mounted repository is never read, so
//! a file committed to a mounted repository, such as a test fixture, is
//! never a grant.

use std::time::{Duration, SystemTime};

use board_model::{Code, LogicalPath, bypass_classify, bypass_pin, moment};
use board_ops::{Host, Limit, PluginError, Shown, literal};
use board_plugin::shape::Record;
use serde::Serialize;
use serde_json::Value;

use crate::grant::{MOST_MINUTES, REASON_WORDS};
use crate::records::{Class, GrantRecord};
use crate::{GRANT, refused};

/// A grant as a query read it, and whether the board's `HEAD` holds it as
/// the working tree does.
pub(crate) struct Held {
    pub(crate) path: String,
    pub(crate) record: GrantRecord,
    pub(crate) committed: bool,
}

/// Each grant at `/bypasses/<id>` in this board whose fields `condition`,
/// SQL over `body`, admits, newest first, committed or not. A row that does
/// not read as a grant is left out. A record of this board is the one whose
/// working-tree path is its logical path; a mounted repository's record is
/// under the mount's path, which its own path does not name.
pub(crate) fn grants(host: &dyn Host, condition: &str) -> Result<Vec<Held>, PluginError> {
    let sql = format!(
        "SELECT r.logical, r.body, e.change FROM records AS r \
         JOIN entries AS e ON e.source = r.source AND e.path = r.path \
         WHERE r.type = {} \
         AND r.logical GLOB '/bypasses/*' AND r.logical NOT GLOB '/bypasses/*/*' \
         AND '/' || r.path = r.logical || '.json' AND {condition} \
         ORDER BY json_extract(r.body, '$.at') DESC, r.logical DESC",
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
            let committed = row.get(2)?.as_str() == Some("committed");
            Some(Held {
                path,
                record,
                committed,
            })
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
    /// It is not committed, or its fields are not what `grant` writes, so
    /// it never admits.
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

/// A grant's state, how it came to it, and for an invalid grant, or a
/// pending one whose approval Board could not verify, why.
pub(crate) struct Derived {
    pub(crate) state: State,
    pub(crate) how: Option<How>,
    pub(crate) why: Option<String>,
}

/// The change `scope` names, `/changes/<name>`, when it starts with one.
pub(crate) fn scope_change(scope: &str) -> Option<&str> {
    let name = scope.strip_prefix("/changes/")?;
    let length = name.find(['/', '#', '@']).unwrap_or(name.len());
    (length > 0).then(|| &scope[.."/changes/".len() + length])
}

/// Why `held` is not a grant `grant` would write and commit at `now`, if
/// it is not: it is not committed; its class is not the one the registry
/// gives its gate and scope; its `by` names anything but a session; a
/// signed class names no session or question, or a process class names a
/// question; its change is not the one its scope names; a leak grant's
/// finding is not its scope's pin; its `at` is after `now` or not before
/// `until`; its window is longer than [`MOST_MINUTES`]; or its reason is
/// shorter than [`REASON_WORDS`].
pub(crate) fn invalid(held: &Held, now: SystemTime) -> Option<String> {
    let record = &held.record;
    if !held.committed {
        return Some(
            "it is not committed to the board's git history, so it leaves no record".to_owned(),
        );
    }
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
    if let Some(why) = authored(record) {
        return Some(why);
    }
    if let Some(change) = scope_change(&record.scope)
        && record.change.as_deref() != Some(change)
    {
        return Some(format!(
            "its change is {}, and its scope names {change}",
            record.change.as_deref().unwrap_or("absent")
        ));
    }
    let pin = bypass_pin(&record.gate, &record.scope);
    if class == Class::Leak && record.finding.as_deref() != pin {
        return Some(format!(
            "its finding is {}, and its scope pins {}",
            record.finding.as_deref().unwrap_or("absent"),
            pin.unwrap_or("none")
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

/// Why `record`'s author and question are not what `grant` writes: `by`
/// names only a session; a signed class names a session and a question; a
/// process class names no question.
fn authored(record: &GrantRecord) -> Option<String> {
    if let Some(by) = &record.by
        && (by.session.is_none()
            || by.person.is_some()
            || by.program.is_some()
            || by.agent.is_some())
    {
        return Some(
            "its by names more than a session, and a grant's author is only the session that \
             wrote it"
                .to_owned(),
        );
    }
    let session = record.by.as_ref().is_some_and(|by| by.session.is_some());
    match (record.class.signed(), session, &record.question) {
        (true, false, _) => Some(format!(
            "a {} grant names the session that asks the owner, and it names none",
            record.class.as_str()
        )),
        (true, true, None) => Some(format!(
            "a {} grant names the owner's question, and it names none",
            record.class.as_str()
        )),
        (false, _, Some(question)) => Some(format!(
            "a process grant asks no one, and it names the question {question}"
        )),
        _ => None,
    }
}

/// The longest a grant counts.
fn window() -> Duration {
    Duration::from_secs(u64::from(MOST_MINUTES) * 60)
}

/// The state of `held` at `now`. It reads the owner's signature without
/// asking. An answer to the grant's question counts for nothing, since any
/// writer of the board can write one under any name. When Board cannot
/// read or verify the owner's approval, such as an approval whose
/// signature fails, the grant is pending and `why` says so, so one bad
/// record hides no other grant.
pub(crate) fn derive(host: &dyn Host, held: &Held, now: SystemTime) -> Derived {
    let derived = |state, how| Derived {
        state,
        how,
        why: None,
    };
    if let Some(why) = invalid(held, now) {
        return Derived {
            state: State::Invalid,
            how: None,
            why: Some(why),
        };
    }
    if moment(&held.record.until).is_none_or(|until| until <= now) {
        return derived(State::Expired, None);
    }
    if !held.record.class.signed() {
        return derived(State::Active, Some(How::Granted));
    }
    let at: LogicalPath = (held.path.parse()).expect("a queried path is a logical path");
    let shown = Shown::Record(serde_json::to_vec(&held.record).expect("a grant serializes"));
    match host.decided(GRANT, &at, Some(&shown)) {
        // An approval that names no effect is the owner's own capability,
        // which no plugin asks; it is no signature.
        Ok(Some(report)) if report.effect.is_some() => derived(State::Active, Some(How::Signed)),
        Ok(_) => derived(State::Pending, None),
        Err(refusal) if refusal.code.as_str() == Code::SettingsRefused.as_str() => {
            derived(State::Refused, None)
        }
        Err(refusal) => Derived {
            state: State::Pending,
            how: None,
            why: Some(format!(
                "Board could not verify the owner's approval of its effect ({}: {})",
                refusal.code.as_str(),
                refusal.message
            )),
        },
    }
}
