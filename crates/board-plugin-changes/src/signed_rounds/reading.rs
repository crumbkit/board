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
use crate::round::{self, root_of};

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
    /// When Board first asked the owner, as the effect records it.
    pub(crate) requested: Option<String>,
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
/// board for the board whose root is `root`. The personal board is read
/// only when it is the one the known boards file in the owner's passwd
/// home names, which `HOME` and the XDG variables do not move, as the
/// allowed signers file is found; `Host::decided` confirms each approval
/// in the same board. `Err` says why Board could not read them: no
/// personal board is named there or for this run, it cannot be opened, or
/// the two differ. The board then reads on, so a caller cannot hide the
/// owner's approvals by pointing Board at another known boards file.
pub(crate) fn asked(host: &dyn Host, root: &str) -> Result<Vec<Asked>, String> {
    let owners = host.owners_personal().map_err(|refusal| {
        format!(
            "Board found no personal board in the owner's known boards file, in the home \
             the passwd entry names: {}",
            said(&refusal)
        )
    })?;
    let personal = host
        .board(&Elsewhere::Personal)
        .map_err(|refusal| said(&refusal))?;
    let named = round::host_root(personal.as_ref()).map_err(|error| error.message)?;
    if named != root_of(&owners) {
        return Err(format!(
            "the personal board this run names, {named}, is not {}, the one the known boards \
             file in the owner's passwd home names",
            root_of(&owners)
        ));
    }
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
        requested: effect.asked.clone(),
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

/// What [`newest`] found among the owner's answered approvals.
#[derive(Debug, Default)]
pub(crate) struct Newest<'a> {
    /// The newest approval Board confirmed, by its `set`.
    pub(crate) approved: Option<&'a Asked>,
    /// A line naming each approval passed over.
    pub(crate) skipped: Vec<String>,
    /// A line naming each approval of `on` that Board could not confirm and
    /// that no newer confirmed `off` outranks, each of which makes the
    /// board read on.
    pub(crate) doubted: Vec<String>,
}

/// The newest of `approvals` the owner approved, by its `set`. An `off` is
/// left out when its `set` is more than [`AHEAD`] after `now`, or more than
/// [`AHEAD`] after the time Board asked the owner about it (the effect's
/// `asked`), which the owner answered after, or when it has neither time;
/// so an `off` dated ahead of the owner's answer never wins later. An
/// approval with no readable `set` is left out too. An approval Board
/// cannot confirm is left out, but one that says `on` and that no newer
/// confirmed `off` outranks is doubted, so the board reads on.
pub(crate) fn newest(approvals: &[(Asked, Verdict)], now: SystemTime) -> Newest<'_> {
    let mut newest = Newest::default();
    let mut found: Option<(&Asked, SystemTime)> = None;
    let mut unconfirmed: Vec<(&Asked, &str)> = Vec::new();
    for (each, verdict) in approvals {
        match verdict {
            Verdict::Approved => {}
            Verdict::Unconfirmed(why) if each.state == Switch::On => {
                unconfirmed.push((each, why));
                continue;
            }
            Verdict::Unconfirmed(why) => {
                (newest.skipped).push(format!(
                    "approval {} could not be confirmed: {why}",
                    each.id
                ));
                continue;
            }
            Verdict::Unanswered | Verdict::Refused => continue,
        }
        let Some(at) = moment(&each.set) else {
            (newest.skipped).push(format!("approval {} has no readable set", each.id));
            continue;
        };
        if each.state == Switch::Off
            && let Some(why) = ahead(each, at, now)
        {
            (newest.skipped).push(format!("approval {} of off {why}", each.id));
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
    for (each, why) in unconfirmed {
        let line = format!("approval {} of on could not be confirmed: {why}", each.id);
        let outranked = found.is_some_and(|(best, when)| {
            best.state == Switch::Off && moment(&each.set).is_some_and(|at| when > at)
        });
        if outranked {
            newest.skipped.push(line);
        } else {
            newest.doubted.push(line);
        }
    }
    newest.approved = found.map(|(each, _)| each);
    newest
}

/// Why the approved `off` `each`, set `at`, does not count at `now`: dated
/// more than [`AHEAD`] after the clock or after Board asked the owner, or
/// with no time Board asked.
fn ahead(each: &Asked, at: SystemTime, now: SystemTime) -> Option<String> {
    if at > now + AHEAD {
        return Some(format!(
            "is dated {}, more than 10 minutes ahead of the clock",
            each.set
        ));
    }
    let Some(asked) = each.requested.as_deref() else {
        return Some("has no time Board asked the owner, so it cannot be ordered".to_owned());
    };
    match moment(asked) {
        Some(when) if at <= when + AHEAD => None,
        Some(_) => Some(format!(
            "is dated {}, more than 10 minutes after Board asked the owner at {asked}",
            each.set
        )),
        None => Some(format!(
            "names a time Board asked, {asked}, that does not parse"
        )),
    }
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
    let Newest {
        approved,
        skipped,
        doubted,
    } = match approvals {
        Ok(approvals) => newest(approvals, now),
        Err(why) => {
            unread.push(format!("Board could not read the owner's approvals: {why}"));
            Newest::default()
        }
    };
    unread.extend(doubted);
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
