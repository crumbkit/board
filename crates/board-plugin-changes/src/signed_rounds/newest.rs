//! Which of the owner's answered approvals of `changes.signed-rounds`
//! decides a board's state: the newest Board confirmed, by its signed
//! `set`, and which answered approvals of `on` Board doubts, so the board
//! reads on.

use std::time::SystemTime;

use board_model::moment;

use super::reading::{AHEAD, Asked, Verdict};
use crate::records::Switch;

/// Why an answered `on` that `Host::decided` neither confirms nor refuses is
/// doubted.
const NEITHER: &str = "Board neither confirms nor refuses the owner's answer, for example \
     because /settings/signed-rounds no longer lands at itself";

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
/// left out when its `set` is more than [`AHEAD`] after `now`, or later than
/// the time Board asked the owner about it (the effect's `asked`), since
/// the command sets the record before it asks, or when it has no `asked`.
/// Neither the effect's id nor the owner's signature covers `asked`, so
/// this holds only for an effect Board wrote. An `off` with no readable
/// `set` is left out too. An approval Board cannot confirm is left out, but
/// one that says `on` and that no newer confirmed `off` outranks is
/// doubted, so the board reads on; an approved `on` with no readable `set`
/// is doubted the same way, and no `off` outranks it, since neither can be
/// ordered.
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
            // An answered `on` that Board neither confirms nor refuses, as
            // when a link moves where `/settings/signed-rounds` lands, so
            // the effect's id no longer matches: doubted, never dropped.
            Verdict::Unanswered if each.state == Switch::On => {
                unconfirmed.push((each, NEITHER));
                continue;
            }
            Verdict::Unanswered | Verdict::Refused => continue,
        }
        let Some(at) = moment(&each.set) else {
            // An `on` that cannot be ordered may be the newest approval, so
            // it is doubted; no `off` can be shown to outrank it.
            if each.state == Switch::On {
                unconfirmed.push((each, "it has no readable set"));
            } else {
                (newest.skipped).push(format!("approval {} has no readable set", each.id));
            }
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
        // A file Board could not read is not called an approval of `on`:
        // it may be any plugin's effect.
        let line = if each.record.is_null() {
            format!("answered effect {} could not be confirmed: {why}", each.id)
        } else {
            format!("approval {} of on could not be confirmed: {why}", each.id)
        };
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

/// Whether `each`, set `at`, was set no later than the time Board asked the
/// owner about it, as the command always sets its record before it asks.
pub(crate) fn set_by_board(each: &Asked, at: SystemTime) -> bool {
    (each.requested.as_deref())
        .and_then(moment)
        .is_some_and(|when| at <= when)
}

/// Why the approved `off` `each`, set `at`, does not count at `now`: dated
/// more than [`AHEAD`] after the clock or later than Board asked the owner,
/// or with no time Board asked.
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
        Some(when) if at <= when => None,
        Some(_) => Some(format!(
            "is dated {}, after Board asked the owner at {asked}",
            each.set
        )),
        None => Some(format!(
            "names a time Board asked, {asked}, that does not parse"
        )),
    }
}
