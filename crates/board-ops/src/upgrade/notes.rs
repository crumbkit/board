//! The notes in `/notes/` that `apply` writes and reads: which machine
//! left a note for which release, this machine's own note, and the guard a
//! newer release's note holds (docs/architecture/released/upgrading.md).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use board_model::{LogicalPath, ObjectId, Source};
use board_tree::Working;
use jiff::civil::Date;

use super::guard::{self, Guard, Named, PLANNED};
use super::{
    Applied, MACHINE_DAYS, NOTE_DAYS, NOTES, Note, PENDING, PLACES, Release, UpgradeError,
    read_error,
};
use crate::Board;
use crate::put::Expect;
use crate::version::Version;

/// The notes' file names, read as `<date>-board-<version>-on-<machine>.md`.
#[derive(Debug, Default)]
pub(super) struct Machines {
    /// Each machine's newest release from its notes, and the newest date.
    pub(super) newest: BTreeMap<String, (Version, Date)>,
    /// Each note so named, oldest first.
    pub(super) notes: Vec<Named>,
    /// Machines with a places join.
    pub(super) joined: BTreeSet<String>,
}

/// This machine's note for the running release, as apply finds it.
#[derive(Debug)]
pub(super) struct Own {
    pub(super) path: LogicalPath,
    pub(super) blob: ObjectId,
    pub(super) text: String,
}

impl Machines {
    /// Each machine, other than `this`, that left a note within 90 days of
    /// `today` or has a join, and has no note for `release` or a newer one.
    pub(super) fn lacking(&self, this: &str, release: &Version, today: Date) -> Vec<String> {
        // A note dated after today still names a machine that exists, so it
        // counts here, though it holds no guard.
        let recent = (self.newest.iter())
            .filter(|(_, (_, date))| {
                days_between(*date, today).is_none_or(|days| days <= MACHINE_DAYS)
            })
            .map(|(machine, _)| machine.clone());
        let machines: BTreeSet<String> = recent.chain(self.joined.iter().cloned()).collect();
        (machines.into_iter())
            .filter(|machine| machine != this)
            .filter(|machine| {
                (self.newest.get(machine)).is_none_or(|(version, _)| version < release)
            })
            .collect()
    }
}

/// The whole days from `from` to `to`, or none when `from` is after `to`,
/// such as a note dated after today. Both are UTC days: apply names its
/// note by the UTC day, and the guard compares it with the UTC day of the
/// newest-release check.
pub(super) fn days_between(from: Date, to: Date) -> Option<i64> {
    (from <= to).then(|| {
        from.until(to)
            .map_or(i64::MAX, |span| i64::from(span.get_days()))
    })
}

/// The date, version and machine a note's file name `name` gives, when it
/// is one `apply` writes.
pub(super) fn parse_note_name(name: &str) -> Option<(Date, Version, String)> {
    let (date, rest) = (name.get(..10)?, name.get(10..)?);
    let date: Date = date.parse().ok()?;
    let rest = rest.strip_prefix("-board-")?.strip_suffix(".md")?;
    let (version, machine) = rest.split_once("-on-")?;
    Some((date, version.parse().ok()?, machine.to_owned()))
}

/// The date a note's file name starts with.
pub(super) fn note_date(name: &str) -> Option<Date> {
    name.get(..10)?.parse().ok()
}

/// The file name of the note `apply` writes on `machine` for `release`.
pub(super) fn note_name(today: Date, release: &Version, machine: &str) -> String {
    format!("{today}-board-{release}-on-{machine}.md")
}

/// The note `apply` writes on `machine`: its heading states the fact, and
/// its body says what changed, at which board commit, and what an agent on
/// another machine runs.
pub(super) fn note_text(
    machine: &str,
    before: Option<Version>,
    running: Version,
    applied: &Applied,
    planned: &BTreeSet<String>,
    head: &str,
    pending: bool,
) -> String {
    let from = before.map_or_else(
        || "This machine left no earlier note.".to_owned(),
        |before| format!("This machine's last note was for Board {before}."),
    );
    let list = |items: &[String]| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    let mut text = format!(
        "# Board {running} is installed on {machine}\n\n\
         `board upgrade apply` ran on {machine} at board commit {head}. {from}\n\n\
         {PLANNED}{}\n\
         - min_board raised to: {}\n\
         - Plugins enabled: {}\n\
         - Migrations run: {}\n\
         - Refused: {}\n",
        list(&planned.iter().cloned().collect::<Vec<_>>()),
        applied.raised.as_deref().unwrap_or("unchanged"),
        list(&applied.enabled),
        list(&applied.migrated),
        list(&applied.refused),
    );
    if pending {
        text.push_str(PENDING);
        text.push('\n');
    }
    if !applied.waiting.is_empty() {
        let _ = writeln!(
            text,
            "- Machines with no note for Board {running}, each of which installs it before it writes the board again: {}",
            applied.waiting.join(", ")
        );
    }
    text.push_str(
        "\nOn another machine, run `board upgrade check`, then the install step it prints and `board upgrade apply`.\n",
    );
    text
}

impl Board {
    /// Where this machine's note for the running release goes: where `own`
    /// already is, or today's name.
    pub(super) fn note_path(
        &self,
        own: Option<&Own>,
        today: Date,
        machine: &str,
    ) -> Result<LogicalPath, UpgradeError> {
        if let Some(own) = own {
            return Ok(own.path.clone());
        }
        let name = note_name(today, &self.running.version, machine);
        format!("/{NOTES}/{name}")
            .parse()
            .map_err(|_| UpgradeError::MachineUnnamed)
    }

    /// The newest note `machine` left for the running release, with its
    /// blob and text.
    pub(super) fn own_note(
        &self,
        read: &Machines,
        machine: &str,
    ) -> Result<Option<Own>, UpgradeError> {
        let found = (read.notes.iter().rev())
            .find(|note| note.machine == machine && note.version == self.running.version);
        let Some(found) = found else {
            return Ok(None);
        };
        let Some((blob, text)) = self.note_at(&found.path)? else {
            return Ok(None);
        };
        let path = (found.path.parse()).map_err(|_| UpgradeError::MachineUnnamed)?;
        Ok(Some(Own { path, blob, text }))
    }

    /// The blob and text of the note at the logical path `path`.
    pub(super) fn note_at(&self, path: &str) -> Result<Option<(ObjectId, String)>, UpgradeError> {
        let reader = &mut self.repository().reader();
        let file = path.trim_start_matches('/');
        let (Working::Read(contents), _) = reader.read_through(file).map_err(read_error)? else {
            return Ok(None);
        };
        Ok(Some((
            contents.blob,
            String::from_utf8_lossy(&contents.bytes).into_owned(),
        )))
    }

    /// The guard the notes hold for this Board on a board whose `min_board`
    /// names `floor`, when `newest` is the newest release check found.
    pub(super) fn guard(
        &self,
        read: &Machines,
        floor: Option<Version>,
        newest: Option<&Release>,
        today: Date,
    ) -> Result<Option<Guard>, UpgradeError> {
        if self.running.is_source() {
            return Ok(None);
        }
        let running = self.running.version;
        let mut held: Option<Guard> = None;
        for note in
            (read.notes.iter()).filter(|note| guard::holds(note, running, floor, newest, today))
        {
            let planned = self
                .note_at(&note.path)?
                .and_then(|(_, text)| guard::planned(&text));
            let guard = held.get_or_insert_with(|| Guard {
                release: note.version,
                running,
                notes: Vec::new(),
                plugins: Some(BTreeSet::new()),
            });
            guard.release = guard.release.max(note.version);
            guard.notes.push(note.path.clone());
            guard.plugins = match (guard.plugins.take(), planned) {
                (Some(mut all), Some(planned)) => {
                    all.extend(planned);
                    Some(all)
                }
                _ => None,
            };
        }
        Ok(held)
    }

    /// The machines and releases the notes' file names give, and the
    /// machines with a places join.
    pub(super) fn machines(&self) -> Result<Machines, UpgradeError> {
        let repository = self.repository();
        let mut machines = Machines::default();
        for name in (repository.names(&Source::WorkingTree, NOTES)).map_err(read_error)? {
            let Some((date, version, machine)) = parse_note_name(&name.segment) else {
                continue;
            };
            let entry = (machines.newest.entry(machine.clone())).or_insert((version, date));
            *entry = (entry.0.max(version), entry.1.max(date));
            machines.notes.push(Named {
                path: format!("/{NOTES}/{}", name.segment),
                date,
                version,
                machine,
            });
        }
        for name in (repository.names(&Source::WorkingTree, PLACES)).map_err(read_error)? {
            if name.directory {
                machines.joined.insert(name.segment);
            }
        }
        machines.notes.sort_by_key(|note| note.date);
        Ok(machines)
    }

    /// The notes dated within 14 days before `today`, newest first.
    pub(super) fn recent_notes(&self, today: Date) -> Result<Vec<Note>, UpgradeError> {
        let repository = self.repository();
        let mut names: Vec<String> = (repository.names(&Source::WorkingTree, NOTES))
            .map_err(read_error)?
            .into_iter()
            .filter(|name| {
                !name.directory
                    && Path::new(&name.segment)
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
            })
            .map(|name| name.segment)
            // A note dated after today is still shown, so the person sees it.
            .filter(|name| {
                note_date(name).is_some_and(|date| {
                    days_between(date, today).is_none_or(|days| days <= NOTE_DAYS)
                })
            })
            .collect();
        names.sort_unstable_by(|a, b| b.cmp(a));
        let reader = &mut repository.reader();
        let mut notes = Vec::new();
        for name in names {
            let file = format!("{NOTES}/{name}");
            let (Working::Read(contents), _) = reader.read_through(&file).map_err(read_error)?
            else {
                continue;
            };
            notes.push(Note {
                path: format!("/{file}"),
                blob: contents.blob,
                date: name[..10].to_owned(),
                text: String::from_utf8_lossy(&contents.bytes).into_owned(),
            });
        }
        Ok(notes)
    }

    /// Writes this machine's note `text` for the running release before
    /// the first enable, where `own` is or else under today's name, and
    /// returns its path and blob.
    pub(super) fn note_first(
        &self,
        own: Option<&Own>,
        today: Date,
        machine: &str,
        text: &str,
    ) -> Result<Option<(LogicalPath, ObjectId)>, UpgradeError> {
        let path = self.note_path(own, today, machine)?;
        let expect = own.map_or(Expect::Absent, |own| Expect::Blob(own.blob));
        let report = self.put_file(&path, expect, text.as_bytes())?;
        let blob = report.writes.first().map(|written| written.blob);
        Ok(blob.map(|blob| (path, blob)))
    }
}
