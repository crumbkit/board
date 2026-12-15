//! `board rm`: removing the file a logical path names, or every file
//! beneath it (docs/architecture/writes/removing.md).

use std::collections::{BTreeMap, HashSet};
use std::fmt::{self, Write as _};
use std::path::Path;
use std::time::Duration;

use board_model::{BINARY_NAME, Code, Location, LogicalPath, ObjectId, Refusal, Source};
use board_tree::{Lock, Removes, Resolver, Target, WriteError};

use super::{Expect, Failure, PutError, PutReport, Removal};
use crate::board::Board;
use crate::guard::Change;
use crate::read::read_at;
use crate::refs::RefsError;
use crate::snapshot::Referenced;

/// How many referrers of one removed path a refusal or warning names; it
/// counts the rest.
pub const MAX_LISTED: usize = 20;

/// The record types whose `surfaced` list names a record without making rm
/// refuse to remove it.
const SURFACING: [&str; 2] = ["changes/change/v1", "changes/change/v2"];

/// What `board rm` removes at a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removing {
    /// The one file the path names, only if it is what the expect says.
    File(Expect),
    /// Every file beneath the directory the path names, as `rm -r` does.
    Beneath,
}

/// What `board rm` does about the records that would still name what it
/// removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Referrers<'a> {
    /// Refuses the removal while a typed reference field outside it names
    /// a path it removes, and warns of a change's `surfaced` list or a
    /// Markdown link that does, reading the index kept under the cache
    /// directory when one is given.
    Check(Option<&'a Path>),
    /// Removes without looking, as `--leave-dangling` asks.
    LeaveDangling,
}

/// A path a removal removes and the referrers outside it that name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub path: LogicalPath,
    pub by: Vec<Referrer>,
}

/// A record or Markdown file that names a removed path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Referrer {
    /// Its logical path, or its path in its board when it has none.
    pub path: String,
    /// Each JSON pointer, or each Markdown link's destination as written,
    /// whose reference reaches the removed path.
    pub at: Vec<String>,
}

/// How many times rm searches for referrers before it refuses a removal
/// that keeps finding, under the lock, a file the search did not see.
pub(super) const SEARCHES: usize = 3;

/// What one search for referrers found: the paths only a link or a
/// surfaced list names, and each file searched, by its working-tree path.
#[derive(Debug, Default)]
struct Searched {
    softly: Vec<Named>,
    checked: HashSet<String>,
}

/// What a removal under the lock did.
#[derive(Debug)]
pub(crate) enum Locked {
    Removed(PutReport),
    /// It removed nothing, because it would remove a file the search did
    /// not see, which this [`PutError::Changed`] names.
    Unchecked(PutError),
}

/// What one removal asks for: the path, what to remove there, what to do
/// when it names nothing, and the commit message.
pub(crate) type Asked<'a> = (&'a LogicalPath, Removing, Unmatched, Option<&'a str>);

/// What a removal of a path that names nothing does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unmatched {
    /// Refuses it with `board::path::not_found`.
    Refuse,
    /// Removes nothing and reports the path absent.
    Ignore,
}

impl Board {
    /// Takes the lock, waiting up to `wait`, and removes what `removing`
    /// says at `path`, with one commit when `commit_on_put` is set. The
    /// commit's message is `message` when given, and otherwise names the
    /// command, as `board rm <path>`. Before it takes the lock, it finds
    /// the records outside the removal that name what it removes, as
    /// `referrers` says, so a slow search holds no other writer.
    pub fn remove_waiting(
        &self,
        path: &LogicalPath,
        removing: Removing,
        unmatched: Unmatched,
        referrers: Referrers<'_>,
        message: Option<&str>,
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        let asked = (path, removing, unmatched, message);
        self.remove_searching(asked, referrers, wait, &mut |_| {})
    }

    /// Removes what `asked` names as `remove_waiting` says, calling
    /// `between` with the number of searches before this one after each
    /// search and before the lock is taken. Under the lock it compares the
    /// files it would remove with those the search saw; when it would remove
    /// one the search did not see, it searches again, up to [`SEARCHES`]
    /// times, then refuses with [`PutError::Changed`].
    pub(crate) fn remove_searching(
        &self,
        asked: Asked<'_>,
        referrers: Referrers<'_>,
        wait: Duration,
        between: &mut dyn FnMut(usize),
    ) -> Result<PutReport, PutError> {
        let (path, removing, ..) = asked;
        let mut tries = 0;
        loop {
            let searched = match referrers {
                Referrers::Check(cache) => Some(self.referrers(path, removing, cache)?),
                Referrers::LeaveDangling => None,
            };
            let checked = searched.as_ref().map(|searched| &searched.checked);
            between(tries);
            match self.remove_locked(asked, checked, wait)? {
                Locked::Removed(report) => {
                    let softly = searched.map(|searched| searched.softly);
                    return Ok(self.shown_report(PutReport {
                        referenced_softly: softly.unwrap_or_default(),
                        ..report
                    }));
                }
                Locked::Unchecked(_) if tries + 1 < SEARCHES => tries += 1,
                Locked::Unchecked(changed) => return Err(changed),
            }
        }
    }

    /// Removes what `asked` names under the lock, as `remove_waiting` says,
    /// unless it would remove a file outside `checked`, the files whose
    /// referrers were searched, which it reports as unchecked.
    pub(crate) fn remove_locked(
        &self,
        (path, removing, unmatched, message): Asked<'_>,
        checked: Option<&HashSet<String>>,
        wait: Duration,
    ) -> Result<Locked, PutError> {
        let lock = self.repositories().lock(wait)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let (removals, default) = match removing {
            Removing::File(expect) => (
                self.prepare_removal(&lock, &mut view, path, expect)
                    .map(|removal| vec![removal]),
                format!("{BINARY_NAME} rm {path}"),
            ),
            Removing::Beneath => (
                self.prepare_removals(&mut view, path),
                format!("{BINARY_NAME} rm -r {path}"),
            ),
        };
        let removals = match removals {
            Err(error) if unmatched.ignores(&error) => {
                return Ok(Locked::Removed(PutReport::absent(path.clone())));
            }
            removals => removals?,
        };
        let unchecked = (removals.iter())
            .find(|removal| checked.is_some_and(|checked| !checked.contains(&removal.file)));
        if let Some(removal) = unchecked {
            return Ok(Locked::Unchecked(PutError::Changed {
                asked: path.clone(),
                path: removal.path.clone(),
            }));
        }
        let report = self.write_all(
            lock,
            &mut Vec::new(),
            &removals,
            message.unwrap_or(&default),
        );
        report.map(Locked::Removed).map_err(Failure::one)
    }

    /// Finds the file `path` names in `view`, under the lock that the
    /// removal will hold, compares it with `expect`, and checks
    /// that only the owner may remove it. `Expect::Absent` never holds,
    /// since the file is there.
    pub(crate) fn prepare_removal(
        &self,
        _lock: &Lock,
        view: &mut Resolver<'_, '_>,
        path: &LogicalPath,
        expect: Expect,
    ) -> Result<Removal, PutError> {
        let (target, removes) = view.removal_target(path)?;
        self.checked_removal(path, target, removes, expect)
    }

    /// Each file beneath the directory `path` names in `view`, checked as
    /// one removal is.
    fn prepare_removals(
        &self,
        view: &mut Resolver<'_, '_>,
        path: &LogicalPath,
    ) -> Result<Vec<Removal>, PutError> {
        (view.removal_targets(path)?.into_iter())
            .map(|(logical, target, removes)| {
                self.checked_removal(&logical, target, removes, Expect::Any)
            })
            .collect()
    }

    /// The removal of `target`, which `path` names, if it holds what
    /// `expect` says and the gate lets it go.
    fn checked_removal(
        &self,
        path: &LogicalPath,
        target: Target,
        removes: Removes,
        expect: Expect,
    ) -> Result<Removal, PutError> {
        let blob = (self.repository().working_blob(&target.path)).map_err(WriteError::from)?;
        if !expect.holds(blob) {
            return Err(PutError::Stale {
                path: path.clone(),
                found: Some(blob),
            });
        }
        self.gate(&target, Change::Remove(removes))?;
        Ok(Removal {
            path: path.clone(),
            file: target.path,
            blob,
        })
    }
}

impl Board {
    /// The paths the removal of `path` would remove that only a change's
    /// `surfaced` list or a Markdown link outside it names, with those
    /// referrers, and the files searched. A typed reference field outside
    /// the removal that names one refuses it as [`PutError::Referenced`],
    /// and a file that does not hold what `--expect` says refuses it first,
    /// as stale. A path the removal cannot resolve has no referrers here;
    /// the removal refuses it under the lock, or finds a file that was not
    /// searched.
    fn referrers(
        &self,
        path: &LogicalPath,
        removing: Removing,
        cache: Option<&Path>,
    ) -> Result<Searched, PutError> {
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let targets = match removing {
            Removing::File(_) => (view.removal_target(path))
                .map(|(target, removes)| vec![(path.clone(), target, removes)]),
            Removing::Beneath => view.removal_targets(path),
        };
        let Ok(targets) = targets else {
            return Ok(Searched::default());
        };
        if let (Removing::File(expect), [(_, target, _)]) = (removing, targets.as_slice()) {
            let blob = (self.repository().working_blob(&target.path)).map_err(WriteError::from)?;
            if !expect.holds(blob) {
                let found = Some(blob);
                return Err(PutError::Stale {
                    path: path.clone(),
                    found,
                });
            }
        }
        let removed: HashSet<(&Source, &str)> = (targets.iter())
            .map(|(_, target, _)| (&target.location.board.source, target.path.as_str()))
            .collect();
        let asked: Vec<(&Location, bool)> = (targets.iter())
            .map(|(_, target, removes)| (&target.location, *removes == Removes::Pointer))
            .collect();
        let reaching =
            (self.reaching(&asked, cache)).map_err(|error| PutError::Refs(Box::new(error)))?;
        let (mut hard, mut softly) = (Vec::new(), Vec::new());
        for ((logical, _, _), reaching) in targets.iter().zip(reaching) {
            let left = reaching.into_iter().filter(|referenced| {
                !removed.contains(&(&referenced.source, referenced.path.as_str()))
            });
            let (mut typed, mut listed) = (Vec::new(), Vec::new());
            for referenced in left {
                if self.softly(&mut view, &referenced) {
                    listed.push(referenced);
                } else {
                    typed.push(referenced);
                }
            }
            if !typed.is_empty() {
                hard.push(named(logical, typed));
            } else if !listed.is_empty() {
                softly.push(named(logical, listed));
            }
        }
        if !hard.is_empty() {
            return Err(PutError::Referenced { named: hard });
        }
        let checked = (targets.into_iter())
            .map(|(_, target, _)| target.path)
            .collect();
        Ok(Searched { softly, checked })
    }

    /// Whether `referenced` leaves rm free to remove what it names: it is a
    /// Markdown link, or an entry of a change's `surfaced` list. A
    /// referrer whose type cannot be read counts as a typed field.
    fn softly(&self, view: &mut Resolver<'_, '_>, referenced: &Referenced) -> bool {
        let reached = &referenced.reached;
        if reached.link {
            return true;
        }
        if !reached.pointer.starts_with("/surfaced/") {
            return false;
        }
        let Some(logical) = &referenced.logical else {
            return false;
        };
        let record = (self.locate_in(view, logical).ok())
            .and_then(|location| {
                let types = self.types_of(&location.board);
                read_at(view, (location, &types), logical, true).ok()
            })
            .and_then(|report| report.record.ok());
        let kind = record
            .as_ref()
            .and_then(|record| record.get("$type")?.as_str());
        kind.is_some_and(|kind| SURFACING.contains(&kind))
    }
}

/// `path` and its referrers in `reaching`, one for each record or file, in
/// path order.
fn named(path: &LogicalPath, reaching: Vec<Referenced>) -> Named {
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for referenced in reaching {
        let shown = (referenced.logical.as_ref()).map_or(referenced.path, ToString::to_string);
        by.entry(shown)
            .or_default()
            .push(referenced.reached.pointer);
    }
    Named {
        path: path.clone(),
        by: (by.into_iter())
            .map(|(path, at)| Referrer { path, at })
            .collect(),
    }
}

impl fmt::Display for Referrer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at {}", self.path, self.at.join(" and "))
    }
}

/// Each of `named` with up to [`MAX_LISTED`] of its referrers and how many
/// there are, as a refusal's message names them.
pub(super) fn listed(named: &[Named]) -> String {
    let mut text = String::new();
    for (n, named) in named.iter().enumerate() {
        if n > 0 {
            text.push_str("; ");
        }
        let count = named.by.len();
        let records = if count == 1 { "record" } else { "records" };
        let _ = write!(
            text,
            "{} is named by {count} {records} it does not remove: ",
            named.path
        );
        let shown: Vec<String> = (named.by.iter().take(MAX_LISTED))
            .map(ToString::to_string)
            .collect();
        text.push_str(&shown.join(", "));
        if count > MAX_LISTED {
            let _ = write!(text, ", and {} more", count - MAX_LISTED);
        }
    }
    text
}

/// Why a removal of `asked` that found `path` unseen after every search
/// removed nothing.
pub(super) fn changed(asked: &LogicalPath, path: &LogicalPath) -> String {
    format!(
        "files under {asked} changed while rm searched for their referrers, {SEARCHES} times, \
         and the last search did not see {path}"
    )
}

impl Expect {
    /// Whether a file holding `blob` is what this expect says.
    fn holds(self, blob: ObjectId) -> bool {
        match self {
            Self::Any => true,
            Self::Absent => false,
            Self::Blob(expected) => expected == blob,
        }
    }
}

/// The refusal of a removal whose referrers could not be searched: the
/// search's own, with the way to remove without searching.
pub(super) fn unsearched(error: &RefsError) -> Refusal {
    let mut refusal = error.refusal();
    let leave = "or run rm again with `--leave-dangling` to remove without looking for referrers";
    refusal.hint = Some(match refusal.hint {
        Some(hint) => format!("{hint}; {leave}"),
        None => leave.to_owned(),
    });
    refusal
}

impl Unmatched {
    /// Whether `error` refuses a path that names nothing, and that is
    /// ignored.
    pub(crate) fn ignores(self, error: &PutError) -> bool {
        self == Self::Ignore && error.code() == Code::PathNotFound
    }
}
