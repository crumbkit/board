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
//! Observe reads the setting of the board that holds the change before it
//! reads the gates' records ([`reading`]), and checks the board's root
//! again after them ([`confirm`]). On a board that is off, [`apply`] adds
//! the labelled answers and decisions ([`labelled`]) to what owner checks
//! count, so no check's code changes; on a board that is on, nothing
//! differs from signed rounds alone.

use board_ops::signed_rounds::{Entry, SignedRounds};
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
    let root = round::host_root(host)?;
    let place = (located(host, &root, &[path.to_owned()])?.pop()).flatten();
    Ok(match place {
        Some(place) if place.root != root => through(host, &place.root),
        _ => own(host),
    })
}

/// Refuses with [`MOVED`] when the board's root changed since `reading`
/// opened it, so the gates' records may come from another folder.
pub(crate) fn confirm(reading: &SignedRounds) -> Result<(), PluginError> {
    match reading.moved() {
        Some(why) => Err(refusal(MOVED, why, [])),
        None => Ok(()),
    }
}

/// Whether the board that holds the record at `place_root`, as `located`
/// found it from the run's board `own`, needs signed rounds.
pub(crate) fn on_at(host: &dyn Host, own: &str, place_root: &str) -> bool {
    if place_root == own {
        self::own(host).on
    } else {
        through(host, place_root).on
    }
}

/// The setting of the board `host` runs in, read from its canonical root.
pub(crate) fn own(host: &dyn Host) -> SignedRounds {
    let root = host.board_root().unwrap_or(std::path::Path::new("/"));
    SignedRounds::read(&host.signed_rounds_file(), root)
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
