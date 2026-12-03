//! `changes.signed-rounds`, and how the gates read whether a board's owner
//! checks need signed approval rounds: on only for a board the owner lists
//! in one file outside every board, which board-ops's signed rounds module
//! reads from [`Host::signed_rounds_file`]
//! (docs/architecture/writes/signed-rounds/README.md).
//!
//! The command writes nothing. It prints the board's state, why, the
//! listed boards that are stale, and the line that lists this board, which
//! the owner adds to the file in an editor to turn the board on.
//!
//! Observe reads the setting of the board that holds the change
//! ([`reading`]), judging the root's identity that Board took when it made
//! the plugin call's host, before any record was read, and checks the root
//! and the holding board again after the gates' last read ([`confirm`]). On a board that is off, [`apply`] adds
//! the labelled answers and decisions ([`labelled`]) to what owner checks
//! count, so no check's code changes; on a board that is on, nothing
//! differs from signed rounds alone.

use board_ops::signed_rounds::{Entry, SignedRounds, SignedRoundsFile};
use board_ops::{Host, PluginError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::gates::Observed;
use crate::round::{self, located};
use crate::{PLUGIN, refusal, to_value};

/// The code a reading names when it reads on because Board could not read
/// the owner's signed-rounds file or the board's root.
pub(crate) const UNREADABLE: &str = "changes::signed_rounds::unreadable";
/// The code the gates refuse with when the board's root changed while they
/// read their records.
pub(crate) const MOVED: &str = "changes::signed_rounds::moved";

/// Why `reading` is on or off, naming [`UNREADABLE`] when Board could not
/// read the file or the root.
pub(crate) fn why(reading: &SignedRounds) -> String {
    if reading.unreadable {
        format!("{UNREADABLE}: {}", reading.why)
    } else {
        reading.why.clone()
    }
}

/// Whether a board's owner checks need signed rounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Switch {
    On,
    Off,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SignedRoundsInput")]
pub(crate) struct Input {}

/// One board the owner's file lists, as the file holds it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SignedRoundsBoard")]
pub(crate) struct Listed {
    /// The board's canonical root when it was listed.
    #[schemars(with = "board_plugin::shape::HostPath")]
    path: String,
    /// The `st_dev` of that root.
    device: u64,
    /// The `st_ino` of that root.
    inode: u64,
}

impl From<Entry> for Listed {
    fn from(entry: Entry) -> Self {
        Self {
            path: entry.path,
            device: entry.device,
            inode: entry.inode,
        }
    }
}

/// The board's state, why, and the line that lists it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "SignedRoundsOutput")]
pub(crate) struct Output {
    /// Whether this board's owner checks need signed rounds now.
    state: Switch,
    /// Why: what the owner's file says of this board, or what Board could
    /// not read or check, which reads on.
    why: String,
    /// The entry that lists this board, by its canonical root, device and
    /// inode; none when Board could not open the root.
    #[serde(skip_serializing_if = "Option::is_none")]
    entry: Option<Listed>,
    /// The entry as one JSON line, which the owner adds to the `boards`
    /// array of the file to turn this board on.
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<String>,
    /// Each listed board whose path no longer opens to its device and
    /// inode: a board copied, cloned or moved to another volume, or gone.
    stale: Vec<Listed>,
}

pub(crate) fn signed_rounds(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input {} = PluginError::read_input(PLUGIN, "signed-rounds", input)?;
    let reading = own(host);
    let line = (reading.entry.as_ref())
        .map(|entry| serde_json::to_string(entry).expect("an entry of strings and numbers"));
    Ok(to_value(Output {
        state: if reading.on { Switch::On } else { Switch::Off },
        why: why(&reading),
        stale: reading.stale().into_iter().map(Listed::from).collect(),
        entry: reading.entry.map(Listed::from),
        line,
    }))
}

/// The setting of the board that holds the change at `path`: the run's own
/// board, or, for a change reached through a mount, a reading that is on
/// while the owner's file lists any board.
pub(crate) fn reading(host: &dyn Host, path: &str) -> Result<SignedRounds, PluginError> {
    held(host, &own(host), path)
}

/// [`reading`], given the run's own board's reading `own`, which a caller
/// that judges many changes reads once.
pub(crate) fn held(
    host: &dyn Host,
    own: &SignedRounds,
    path: &str,
) -> Result<SignedRounds, PluginError> {
    Ok(match holder(host, path)? {
        Some(holder) => through(host, &holder),
        None => own.clone(),
    })
}

/// The root of the board that holds the change at `path` when a mount
/// reaches it, or none when the run's own board holds it.
fn holder(host: &dyn Host, path: &str) -> Result<Option<String>, PluginError> {
    let root = round::host_root(host)?;
    let place = (located(host, &root, &[path.to_owned()])?.pop()).flatten();
    Ok(place.filter(|place| !place.own).map(|place| place.root))
}

/// Refuses with [`MOVED`] when the board's root changed since `reading`
/// opened it, or when the change at `path` is now held by another board
/// than when Board read the setting, as a mount written or removed in
/// between does: the gates' records may come from another folder.
pub(crate) fn confirm(
    host: &dyn Host,
    path: &str,
    reading: &SignedRounds,
) -> Result<(), PluginError> {
    if let Some(why) = reading.moved() {
        return Err(refusal(MOVED, why, []));
    }
    if !reading.listed {
        return Ok(());
    }
    let now = holder(host, path)?;
    if now == reading.holder {
        return Ok(());
    }
    let named = |holder: &Option<String>| {
        holder.as_ref().map_or_else(
            || "this board".to_owned(),
            |root| format!("the board at {root}, through a mount"),
        )
    };
    let why = format!(
        "{path} was held by {} when Board read the signed-rounds setting and by {} after it \
         read the gates' records, so the records may come from another board; run the command \
         again",
        named(&reading.holder),
        named(&now)
    );
    Err(refusal(MOVED, why, []))
}

/// Whether the board that holds the record at `place_root`, as `located`
/// found it from the run's board at `own_root`, needs signed rounds: `own`,
/// the run's own board's state, which a caller that asks for many records
/// reads once, or for a board reached through a mount, the file's.
pub(crate) fn on_at(host: &dyn Host, own: bool, own_root: &str, place_root: &str) -> bool {
    if place_root == own_root {
        own
    } else {
        through(host, place_root).on
    }
}

/// The setting of the board `host` runs in, read from the root the host
/// reads it through; on when the host names no root.
pub(crate) fn own(host: &dyn Host) -> SignedRounds {
    own_in(host, &host.signed_rounds_file())
}

/// [`own`], read through `file`.
fn own_in(host: &dyn Host, file: &SignedRoundsFile) -> SignedRounds {
    match host.board_root() {
        Some(root) => SignedRounds::read(file, root),
        None => SignedRounds::rootless(file),
    }
}

/// Whether `changes round`, which runs in no sending effect, asks the owner
/// nothing for the records of the change at `path`, although `reading`,
/// taken in a sending effect, reads on: the owner's file lists another
/// board and not this one, and only the effect reads every board on. The
/// owner's Touch ID approval through `changes.approve` is then the only
/// approval that can count.
pub(crate) fn rounds_ask_nothing(
    host: &dyn Host,
    path: &str,
    reading: &SignedRounds,
) -> Result<bool, PluginError> {
    if !reading.on || reading.sending.is_none() {
        return Ok(false);
    }
    let file = SignedRoundsFile {
        sending: None,
        ..host.signed_rounds_file()
    };
    let outside = match holder(host, path)? {
        Some(holder) => SignedRounds::through_mount(&file, &holder),
        None => own_in(host, &file),
    };
    Ok(!outside.on)
}

/// The setting of a change reached through a mount and held by the board
/// at `holder`: on while the owner's file lists any board.
fn through(host: &dyn Host, holder: &str) -> SignedRounds {
    SignedRounds::through_mount(&host.signed_rounds_file(), holder)
}

/// Records in `found` whether the board's signed rounds are on, as
/// `reading` says, and on a board that is off adds each labelled answer and
/// decision to what owner checks count, with the records its typed fields
/// name, marking a labelled answer to a `plans/question/v1` that no round
/// covers as untyped. Rounds the owner signed count in both states.
pub(crate) fn apply(found: &mut Observed, reading: SignedRounds) {
    if !reading.on {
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

pub(crate) mod labelled;

#[cfg(test)]
mod tests;
