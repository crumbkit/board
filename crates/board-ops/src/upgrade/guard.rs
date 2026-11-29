//! The guard that keeps an older Board from replacing the schemas a newer
//! release wrote on a board whose `min_board` is below 0.1.10, where those
//! schemas carry no stamp (docs/architecture/released/upgrading.md).

use std::collections::BTreeSet;

use jiff::civil::Date;

use super::notes::days_between;
use super::{BREW_STEP, MACHINE_DAYS, Release};
use crate::version::{STAMPS_FROM, Version};

/// The line of a note that names the plugins its apply enables.
pub(super) const PLANNED: &str = "- Plugins to enable: ";

/// A note whose file name `apply` writes:
/// `<date>-board-<version>-on-<machine>.md`.
#[derive(Clone, Debug)]
pub(super) struct Named {
    /// The note's logical path, such as `/notes/2026-11-29-board-0.1.10-on-mini.md`.
    pub(super) path: String,
    pub date: Date,
    pub version: Version,
    pub machine: String,
}

/// The notes that name a release newer than the running Board, which hold
/// the guard, with the plugins they planned to enable.
#[derive(Debug)]
pub(super) struct Guard {
    /// The newest release the notes name.
    pub release: Version,
    /// The running release.
    pub running: Version,
    /// Each note's logical path.
    pub notes: Vec<String>,
    /// The plugins the notes planned to enable, or none when a note does
    /// not say, so the guard holds for every plugin.
    pub plugins: Option<BTreeSet<String>>,
}

impl Guard {
    /// Whether the guard holds for `plugin`.
    pub(super) fn covers(&self, plugin: &str) -> bool {
        (self.plugins.as_ref()).is_none_or(|plugins| plugins.contains(plugin))
    }

    /// Why apply leaves what the guard holds, and the ways out.
    pub(super) fn reason(&self) -> String {
        format!(
            "{} names Board {}, newer than this Board {}, and the board's min_board is below {STAMPS_FROM}, so no stamp shows which schemas that release wrote. Install Board {} with `{BREW_STEP}`; if Board {} was rolled back on every machine, the person can remove {} and apply then goes ahead",
            self.notes.join(" and "),
            self.release,
            self.running,
            self.release,
            self.release,
            if self.notes.len() == 1 {
                "that note"
            } else {
                "those notes"
            },
        )
    }
}

/// Whether `note` holds the guard for a Board running `running`, on a board
/// whose `min_board` names `floor`, on `today`, when `newest` is the newest
/// release check found. A note holds it when it names a newer release, the
/// floor is below 0.1.10, so no stamp marks that release's schemas, it is
/// dated today or within the 90 days before, and it names a release at or
/// below the newest tag, or it is dated on or after the day of that check,
/// since a release tagged after the check can reach another machine first.
/// A note dated after today, from a clock that runs ahead or a hand, holds
/// no guard. Every date here is a UTC day. With no newest release, as when
/// apply finds no cached check, every such note naming a newer release
/// holds it, which errs toward guarding. A source build enables nothing,
/// so no note holds the guard for it.
pub(super) fn holds(
    note: &Named,
    running: Version,
    floor: Option<Version>,
    newest: Option<&Release>,
    today: Date,
) -> bool {
    let tagged = |release: &Release| {
        let newest = release.version.parse::<Version>().ok();
        let checked = (release.checked.parse::<jiff::Timestamp>().ok())
            .map(|checked| checked.to_zoned(jiff::tz::TimeZone::UTC).date());
        newest.is_none_or(|newest| note.version <= newest)
            || checked.is_none_or(|checked| note.date >= checked)
    };
    note.version > running
        && floor.is_none_or(|floor| floor < STAMPS_FROM)
        && days_between(note.date, today).is_some_and(|days| days <= MACHINE_DAYS)
        && newest.is_none_or(tagged)
}

/// The plugins a note's text says its apply enables, or none when it does
/// not say.
pub(super) fn planned(text: &str) -> Option<BTreeSet<String>> {
    let line = text.lines().find_map(|line| line.strip_prefix(PLANNED))?;
    Some(
        (line.split(',').map(str::trim))
            .filter(|name| !name.is_empty() && *name != "none")
            .map(str::to_owned)
            .collect(),
    )
}
