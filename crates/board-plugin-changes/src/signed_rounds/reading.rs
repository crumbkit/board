//! Whether a board is on: its `/settings/signed-rounds` record says on, or
//! the newest approval of the owner's for `changes.signed-rounds` on the
//! board's root, by its signed `set`, says on. The reading is made on each
//! run and never cached.
//!
//! Rewriting, removing or replaying the record therefore leaves an
//! approved `on` in force; only a newer approved `off` turns the board off.
//! An `off` whose `set` is more than [`AHEAD`] after the reading clock is
//! ignored, so an approval dated in the future cannot win every later
//! comparison. Anything Board cannot read or confirm reads as on.

use std::path::Path;
use std::time::{Duration, SystemTime};

use board_model::{Code, Effect, Refusal, moment};
use board_ops::{Elsewhere, Host, Shown};
use board_plugin::shape::Record;
use serde_json::Value;

use super::{CAPABILITY, UNREADABLE};
use crate::PLUGIN;
use crate::board::{body, readable, rows, text};
use crate::records::{SIGNED_ROUNDS_PATH, SignedRoundsRecord, Switch};
use crate::round::root_of;

/// How far after the reading clock an approved `off` may be dated and still
/// count: a clock a little fast on another Mac is allowed, a date far
/// ahead is not.
pub(crate) const AHEAD: Duration = Duration::from_mins(10);

/// Every pending or answered `changes.signed-rounds` effect in the personal
/// board.
const ASKED: &str = "SELECT logical, body FROM records WHERE code IS NULL \
     AND type = 'board/effect/v1' \
     AND (logical LIKE '/effects/answered/%' OR logical LIKE '/effects/pending/%') \
     AND json_extract(body, '$.op') = 'changes.signed-rounds'";

/// Whether the board's owner checks need signed rounds, why, and, when it
/// reads on because Board could not read or confirm something, what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reading {
    pub(crate) state: Switch,
    pub(crate) why: String,
    pub(crate) unread: Option<String>,
}

impl Reading {
    /// Whether the board is on.
    pub(crate) fn on(&self) -> bool {
        self.state == Switch::On
    }
}

/// What the board holds at `/settings/signed-rounds`.
#[derive(Clone, Debug)]
pub(crate) enum Held {
    Absent,
    /// A readable record: its state and its `set`.
    Holds(Switch, String),
    /// Anything that is not a readable `changes/signed-rounds/v1`, and why.
    Unreadable(String),
}

/// One `changes.signed-rounds` effect for the board's root: its id, the
/// record it shows, the state and time that record gives, and whether the
/// owner has answered it.
#[derive(Clone, Debug)]
pub(crate) struct Asked {
    pub(crate) id: String,
    pub(crate) record: Value,
    pub(crate) state: Switch,
    pub(crate) set: String,
    pub(crate) answered: bool,
}

/// What `Host::decided` found of one answered effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Approved,
    /// Not answered, or answered without a signature Board accepts as one.
    Unanswered,
    Refused,
    /// Board could not confirm it, and why.
    Unconfirmed(String),
}

/// Whether the board `host` reads, whose root is `root`, is on at `now`.
pub(crate) fn read(host: &dyn Host, root: &str, now: SystemTime) -> Reading {
    let record = held(host);
    let approvals = asked(host, root).map(|found| {
        (found.into_iter())
            .filter(|each| each.answered)
            .map(|each| {
                let verdict = verdict(host, &each);
                (each, verdict)
            })
            .collect::<Vec<_>>()
    });
    judge(&record, approvals.as_deref(), now)
}

/// What the board holds at `/settings/signed-rounds`, as `wip_limit` reads
/// `/settings/changes`.
pub(crate) fn held(host: &dyn Host) -> Held {
    let sql = format!(
        "SELECT e.kind, e.type, e.code, b.body FROM entries AS e \
         LEFT JOIN bodies AS b ON b.blob = e.blob WHERE e.logical = {} ORDER BY e.path LIMIT 1",
        board_ops::literal(SIGNED_ROUNDS_PATH)
    );
    let found = match rows(host, &sql) {
        Ok(found) => found,
        Err(error) => return Held::Unreadable(format!("{} {}", error.code, error.message)),
    };
    let Some(row) = found.first() else {
        return Held::Absent;
    };
    let (kind, record_type, code) = (text(row.first()), text(row.get(1)), row.get(2));
    let why = if kind != Some("record") {
        format!("is a {} file, not a record", kind.unwrap_or("unknown"))
    } else if record_type != Some(SignedRoundsRecord::TYPE) {
        format!(
            "holds a {} record, not a {}",
            record_type.unwrap_or("typeless"),
            SignedRoundsRecord::TYPE
        )
    } else if !readable(code) {
        format!("is degraded with {}", text(code).unwrap_or_default())
    } else {
        let parsed = serde_json::from_value::<SignedRoundsRecord>(Value::Object(body(row.get(3))));
        match parsed {
            Ok(record) => return Held::Holds(record.state, record.set),
            Err(error) => format!("does not parse: {error}"),
        }
    };
    Held::Unreadable(format!("{SIGNED_ROUNDS_PATH} {why}"))
}

/// Every pending or answered `changes.signed-rounds` effect in the personal
/// board for the board whose root is `root`; none when no personal board
/// is named. The known boards file that names it is the owner's, like the
/// approvals themselves; an agent that rewrites it outside Board can hide
/// the approvals, as the effects doc states for an approval removed with
/// git. `Err` says why Board could not read them.
pub(crate) fn asked(host: &dyn Host, root: &str) -> Result<Vec<Asked>, String> {
    let personal = match host.board(&Elsewhere::Personal) {
        Ok(personal) => personal,
        // No personal board is named, so the owner has approved nothing:
        // Board names that as either code.
        Err(refusal)
            if [Code::SettingsNoPersonal, Code::ConfigNotFound]
                .iter()
                .any(|code| refusal.code.as_str() == code.as_str()) =>
        {
            return Ok(Vec::new());
        }
        Err(refusal) => return Err(said(&refusal)),
    };
    let found = rows(personal.as_ref(), ASKED).map_err(|error| error.message)?;
    Ok((found.iter())
        .filter_map(|row| parsed(text(row.first())?, text(row.get(1))?))
        .filter(|each| each.1 == root)
        .map(|(each, _)| each)
        .collect())
}

/// The effect at `logical` whose body is `body`, with the root of the board
/// it names, when it is this plugin's `changes.signed-rounds` kept under
/// its own id and shows a `changes/signed-rounds/v1`.
fn parsed(logical: &str, body: &str) -> Option<(Asked, String)> {
    let effect = Effect::from_value(&serde_json::from_str(body).ok()?).ok()?;
    let (folder, id) = logical.rsplit_once('/')?;
    if effect.op != CAPABILITY || effect.plugin.as_str() != PLUGIN || effect.id() != id {
        return None;
    }
    let record = effect.record?;
    let shown: SignedRoundsRecord = serde_json::from_value(record.clone()).ok()?;
    let asked = Asked {
        id: id.to_owned(),
        record,
        state: shown.state,
        set: shown.set,
        answered: folder == "/effects/answered",
    };
    Some((asked, root_of(Path::new(&effect.board))))
}

/// The owner's answer to `asked`, confirmed with `Host::decided` on the
/// board `host` reads, which checks the owner's signature and that the
/// effect names this board's root.
pub(crate) fn verdict(host: &dyn Host, asked: &Asked) -> Verdict {
    let Ok(at) = SIGNED_ROUNDS_PATH.parse() else {
        return Verdict::Unanswered;
    };
    let bytes = serde_json::to_vec(&asked.record).expect("a parsed record serializes");
    match host.decided(CAPABILITY, &at, Some(&Shown::Record(bytes))) {
        Ok(Some(_)) => Verdict::Approved,
        Ok(None) => Verdict::Unanswered,
        Err(refusal) if refusal.code.as_str() == Code::SettingsRefused.as_str() => Verdict::Refused,
        Err(refusal) => Verdict::Unconfirmed(said(&refusal)),
    }
}

/// Board's refusal as one line.
fn said(refusal: &Refusal) -> String {
    format!("{} {}", refusal.code.as_str(), refusal.message)
}

/// The newest of `approvals` the owner approved, by its `set`, leaving out
/// an `off` dated more than [`AHEAD`] after `now` and one with no readable
/// `set`,
/// with a line naming each approval passed over.
pub(crate) fn newest(
    approvals: &[(Asked, Verdict)],
    now: SystemTime,
) -> (Option<&Asked>, Vec<String>) {
    let mut skipped = Vec::new();
    let mut found: Option<(&Asked, SystemTime)> = None;
    for (each, verdict) in approvals {
        match verdict {
            Verdict::Approved => {}
            Verdict::Unconfirmed(why) => {
                skipped.push(format!(
                    "approval {} could not be confirmed: {why}",
                    each.id
                ));
                continue;
            }
            Verdict::Unanswered | Verdict::Refused => continue,
        }
        let Some(at) = moment(&each.set) else {
            skipped.push(format!("approval {} has no readable set", each.id));
            continue;
        };
        if each.state == Switch::Off && at > now + AHEAD {
            skipped.push(format!(
                "approval {} of off is dated {}, more than 10 minutes ahead of the clock",
                each.id, each.set
            ));
            continue;
        }
        // On a tie the approval that says on wins, so a tie never turns a
        // board off.
        let newer = found.is_none_or(|(best, when)| {
            at > when || (at == when && each.state == Switch::On && best.state == Switch::Off)
        });
        if newer {
            found = Some((each, at));
        }
    }
    (found.map(|(each, _)| each), skipped)
}

/// Whether the board is on, from what it holds at `/settings/signed-rounds`
/// and the owner's answered approvals, or why Board could not read them.
pub(crate) fn judge(
    record: &Held,
    approvals: Result<&[(Asked, Verdict)], &String>,
    now: SystemTime,
) -> Reading {
    let mut unread: Vec<String> = Vec::new();
    let said_record = match record {
        Held::Absent => None,
        Held::Holds(state, _) => Some(*state),
        Held::Unreadable(why) => {
            unread.push(why.clone());
            None
        }
    };
    let (approved, skipped) = match approvals {
        Ok(approvals) => newest(approvals, now),
        Err(why) => {
            unread.push(format!("Board could not read the owner's approvals: {why}"));
            (None, Vec::new())
        }
    };
    let mut reasons: Vec<String> = Vec::new();
    match said_record {
        Some(state) => reasons.push(format!("{SIGNED_ROUNDS_PATH} says {}", state.word())),
        None if unread.is_empty() => reasons.push(format!("no record is at {SIGNED_ROUNDS_PATH}")),
        None => {}
    }
    match approved {
        Some(each) => reasons.push(format!(
            "the owner's newest approval, {}, set {}, says {}",
            each.id,
            each.set,
            each.state.word()
        )),
        None => reasons.push("the owner has approved no state for this board".to_owned()),
    }
    reasons.extend(skipped);
    let on = !unread.is_empty()
        || said_record == Some(Switch::On)
        || approved.is_some_and(|each| each.state == Switch::On);
    let unread = (!unread.is_empty()).then(|| format!("{UNREADABLE}: {}", unread.join("; ")));
    reasons.extend(unread.clone());
    Reading {
        state: if on { Switch::On } else { Switch::Off },
        why: reasons.join("; "),
        unread,
    }
}
