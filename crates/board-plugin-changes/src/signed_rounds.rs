//! `changes.signed-rounds`: whether a board's owner checks need signed
//! approval rounds, a setting each board holds at `/settings/signed-rounds`
//! that is off when nothing is there.
//!
//! With `state`, the command asks the owner's Touch ID through
//! `Host::decide` for the capability `changes.signed-rounds`, showing the
//! record it would write, and writes the record once the owner has
//! approved. Both directions need the owner: on, because a board that needs
//! rounds without a signer passes no owner check; off, so that an agent on
//! the Mac cannot switch a board off to make its own answers count. The
//! command adds no statement layout and no signing namespace: Board signs
//! the approval as it signs every approval.
//!
//! Observe reads the state ([`reading::read`]) whenever an owner check
//! runs. On a board that is off, [`apply`] adds the labelled answers and
//! decisions ([`labelled`]) to what owner checks count, so no check's code
//! changes; on a board that is on, nothing differs from signed rounds
//! alone.
//!
//! Invariant: Once the owner's approved "on" exists for a board, only a
//! record the owner signed can make that board read off, and every unsigned
//! or ambiguous input reads on. The exceptions are edits of the owner's own
//! files outside Board, which the doc's Limits list.
//!
//! What the reading consumes, and how each input keeps the invariant:
//!
//! - The board's record, read through the index: it can only add `on`.
//! - Board's index and cache folder (`XDG_CACHE_HOME`): read only for the
//!   record, never for approvals.
//! - The owner's known boards file in the passwd home, and the run's: both
//!   must name one personal board, or the board reads on. Rewriting the
//!   owner's file is a stated exception.
//! - `HOME`, `XDG_CONFIG_HOME`, `BOARD_PLUGIN`: none moves the owner's file
//!   or the effect folders; a changed plugin changes the id, so reads on.
//! - The effect folders: a listing error, a symbolic link at `effects`,
//!   `effects/answered` or `effects/pending`, or more than
//!   [`stored::MOST_FILES`] files reads on. Deleting them is a stated
//!   exception.
//! - Each answered file: one that is not a plain file, over
//!   [`stored::MOST_BYTES`], not JSON, another type, or an effect that does
//!   not parse reads on. Deleting it, or a one-field edit that leaves a
//!   valid effect, is a stated exception.
//! - Pending files: never count; `shown` reuses no `off` set after Board
//!   asked.
//! - The named board's path, by device and inode: unknown reads on. A
//!   moved board with another folder at its old path, a copy, or a second
//!   mount reads off, a stated exception.
//! - `Host::decided` (the seen record, its signature, the landing): only a
//!   signed approval confirms; an unanswered or unconfirmed `on` reads on;
//!   a refusal counts only for the stored effect's own id. Rewriting the
//!   seen record to a refusal is a stated exception.
//! - Links and mounts at `/settings`: they change the id `decided`
//!   recomputes, so an `on` reads on.
//! - `set`, `asked` and the clock: an `on` with no readable `set` reads on;
//!   an `off` counts only when signed, set no later than its `asked` and no
//!   more than 10 minutes ahead; a tie reads on.
//! - The allowed signers file: missing or replaced reads on.

use std::time::SystemTime;

use board_model::{moment, utc};
use board_ops::{Host, PluginError, Shown};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::board::{logical, text};
use crate::flow::blob_at;
use crate::gates::Observed;
use crate::records::{SIGNED_ROUNDS_PATH, SignedRoundsRecord, Switch};
use crate::round::{self, State};
use crate::{PLUGIN, refusal, to_value};

/// The capability the owner approves.
pub(crate) const CAPABILITY: &str = "changes.signed-rounds";
/// The code a missing owner check's detail names when Board could not read
/// the setting or the owner's approvals of it, so the board reads on.
pub(crate) const UNREADABLE: &str = "changes::signed_rounds::unreadable";
/// The code `--state` refuses with when Board cannot read the owner's
/// approvals of the setting, so it asks nothing.
pub(crate) const UNASKED: &str = "changes::signed_rounds::unasked";
/// The code `--state` refuses with when `/settings/signed-rounds` would not
/// land at itself, so the owner would approve a record somewhere else.
pub(crate) const MOVED: &str = "changes::signed_rounds::moved";

/// What stands at `/settings` or `/settings/signed-rounds` other than the
/// setting's own record: a link or a mount, which moves where the setting
/// lands.
const MOVING: &str = "SELECT logical, kind FROM entries WHERE logical = '/settings' \
     OR (logical = '/settings/signed-rounds' AND kind <> 'record') ORDER BY logical LIMIT 1";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SignedRoundsInput")]
pub(crate) struct Input {
    /// The state to ask the owner to approve for this board: on, so owner
    /// checks count an answer or a decision only when a round the owner
    /// signed names it, or off. Without it, the command says the board's
    /// state and why, and writes nothing.
    #[serde(default)]
    state: Option<Switch>,
}

/// The board's state, and what the command asked and wrote.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SignedRoundsOutput")]
pub(crate) struct Output {
    /// Whether this board's owner checks need signed rounds now.
    state: Switch,
    /// Why: what `/settings/signed-rounds` says, the owner's newest
    /// approval, and anything Board could not read or confirm.
    why: String,
    /// The state the owner was asked to approve.
    #[serde(skip_serializing_if = "Option::is_none")]
    asked: Option<Switch>,
    /// Whether the owner has approved, refused or not yet answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    answer: Option<State>,
    /// The effect's id, which `board answer <effect> approve` answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    effect: Option<String>,
    /// Whether this run wrote `/settings/signed-rounds`.
    wrote: bool,
}

pub(crate) fn signed_rounds(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { state } = PluginError::read_input(PLUGIN, "signed-rounds", input)?;
    let root = round::host_root(host)?;
    let now = host.settings().now;
    let Some(wanted) = state else {
        let reading = reading::read(host, &root, now);
        return Ok(to_value(Output {
            state: reading.state,
            why: reading.why,
            asked: None,
            answer: None,
            effect: None,
            wrote: false,
        }));
    };
    if let Some(link) = symlinked(&root) {
        return Err(refusal(
            MOVED,
            format!(
                "{link} in the board's folder is a symbolic link, so {SIGNED_ROUNDS_PATH} does \
                 not land at itself and the owner would approve a record elsewhere; remove it \
                 and ask again"
            ),
            [("path", json!(link))],
        ));
    }
    if let Some(row) = crate::board::rows(host, MOVING)?.first() {
        let (at, kind) = (text(row.first()), text(row.get(1)));
        return Err(refusal(
            MOVED,
            format!(
                "{} is a {}, so {SIGNED_ROUNDS_PATH} does not land at itself and the owner \
                 would approve a record elsewhere; remove it and ask again",
                at.unwrap_or("/settings"),
                kind.unwrap_or("file")
            ),
            [("path", json!(at))],
        ));
    }
    let found = reading::asked(host, &root).map_err(|why| {
        refusal(
            UNASKED,
            format!(
                "Board could not read the owner's approvals of {CAPABILITY}: {why}; run Board \
                 with the known boards file in the owner's home, or fix the personal board, and \
                 ask again"
            ),
            [("path", json!("/effects"))],
        )
    })?;
    let record = shown(host, &found, wanted, now);
    let bytes = serde_json::to_vec(&record).expect("a record of strings serializes");
    let at = logical(SIGNED_ROUNDS_PATH, "decide")?;
    let (answer, effect) =
        round::outcome(host.decide(CAPABILITY, &at, Some(&Shown::Record(bytes))))?;
    let held = reading::held(host);
    let same = |state: Switch, set: &str| {
        record.get("state") == Some(&json!(state.word())) && record.get("set") == Some(&json!(set))
    };
    let wrote = answer == State::Approved
        && !matches!(&held, reading::Held::Holds(state, set) if same(*state, set));
    if wrote {
        let line = json!({
            "path": SIGNED_ROUNDS_PATH,
            "expect": blob_at(host, SIGNED_ROUNDS_PATH)?,
            "record": record,
        });
        crate::board::put(host, &[line])?;
    }
    let reading = reading::read(host, &root, now);
    Ok(to_value(Output {
        state: reading.state,
        why: reading.why,
        asked: Some(wanted),
        answer: Some(answer),
        effect,
        wrote,
    }))
}

/// The first of `settings` and `settings/signed-rounds.json` in the board's
/// folder at `root` that is a symbolic link, which Board's walk lists as
/// what it leads to, so the query of [`MOVING`] cannot see it.
fn symlinked(root: &str) -> Option<&'static str> {
    ["settings", "settings/signed-rounds.json"]
        .into_iter()
        .find(|part| {
            std::fs::symlink_metadata(std::path::Path::new(root).join(part))
                .is_ok_and(|meta| meta.file_type().is_symlink())
        })
}

/// The record to ask the owner about for `wanted`: the newest one already
/// asked for this board with that state, pending or approved, when it is
/// newer than every approval of the other state, so a rerun after the
/// owner answers finds the same effect; otherwise a new record set now. A
/// refused one is asked again with a new record, and so is an `off` whose
/// `set` is later than the time Board asked, which never counts.
fn shown(host: &dyn Host, found: &[reading::Asked], wanted: Switch, now: SystemTime) -> Value {
    let judged: Vec<(&reading::Asked, Option<reading::Verdict>)> = (found.iter())
        .map(|each| (each, each.answered.then(|| reading::verdict(host, each))))
        .collect();
    let other = (judged.iter())
        .filter(|(each, verdict)| {
            each.state != wanted && *verdict == Some(reading::Verdict::Approved)
        })
        .filter_map(|(each, _)| moment(&each.set))
        .max();
    let mut usable: Vec<(&reading::Asked, SystemTime)> = (judged.iter())
        .filter(|(each, verdict)| {
            each.state == wanted && matches!(verdict, None | Some(reading::Verdict::Approved))
        })
        .filter_map(|(each, _)| Some((*each, moment(&each.set)?)))
        .filter(|(_, at)| other.is_none_or(|other| *at > other) && *at <= now + reading::AHEAD)
        // An `off` set after Board asked would never count once approved,
        // so asking the owner about it again would leave the board on.
        .filter(|(each, at)| each.state == Switch::On || newest::set_by_board(each, *at))
        .collect();
    usable.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
    if let Some((each, _)) = usable.first() {
        return each.record.clone();
    }
    to_value(SignedRoundsRecord {
        tag: board_plugin::shape::Tag::default(),
        state: wanted,
        set: utc(now),
    })
}

/// Records in `found` whether the board's signed rounds are on, as
/// `reading` says, and on a board that is off adds each labelled answer and
/// decision to what owner checks count, with the records its typed fields
/// name, marking a labelled answer to a `plans/question/v1` that no round
/// covers as untyped. Rounds the owner signed count in both states.
pub(crate) fn apply(found: &mut Observed, reading: Reading) {
    if !reading.on() {
        for path in labelled::untyped(&found.records, &found.accepted) {
            if !found.covered.contains(&path) {
                found.untyped.insert(path);
            }
        }
        for (path, named) in labelled::labelled(&found.records, &found.accepted) {
            found.covered.insert(path.clone());
            found.bound.entry(path).or_default().extend(named);
        }
    }
    found.signed_rounds = Some(reading);
}

/// Whether the board at `root`, read through `host`, needs signed rounds
/// now, which `changes round` asks for each item's board.
pub(crate) fn on(host: &dyn Host, root: &str) -> bool {
    reading::read(host, root, host.settings().now).on()
}

pub(crate) mod labelled;
pub(crate) mod newest;
pub(crate) mod reading;
pub(crate) mod stored;

pub(crate) use reading::Reading;

#[cfg(test)]
mod tests;
