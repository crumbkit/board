//! `board upgrade check` and `board upgrade apply`
//! (docs/architecture/upgrading.md): what this machine's Board and the
//! board's plugin schemas need after a release, and the board-side steps
//! that apply it, with a dated note in `/notes/` that tells the agents on
//! other machines what changed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use board_model::{Code, LogicalPath, ObjectId, PluginName, Refusal, Source, canonical_json};
use board_plugin::Target;
use board_tree::{Working, WriteGate};
use jiff::civil::Date;
use serde_json::Value;

use crate::board::config_file;
use crate::enable::EnableError;
use crate::plugins::{PluginState, Plugins, SchemaProblem};
use crate::put::{Expect, PutError};
use crate::version::{Running, Version, install};
use crate::{Board, CallFailed};

#[cfg(test)]
mod tests;

/// The repository whose tags name Board's releases, which `check` asks
/// with `git ls-remote --tags --refs`.
pub const RELEASES_URL: &str = "https://github.com/crumbkit/board";

/// How long a release `check` found answers without asking again.
const FRESH_SECONDS: i64 = 24 * 60 * 60;

/// How long a release `check` found answers when asking fails.
const KEPT_SECONDS: i64 = 7 * 24 * 60 * 60;

/// How many days of notes `check` prints.
pub(crate) const NOTE_DAYS: i64 = 14;

/// How many days a machine's last note keeps it among the machines that
/// must leave a note before `apply` raises `min_board`.
pub(crate) const MACHINE_DAYS: i64 = 90;

/// The folder the notes are in.
const NOTES: &str = "notes";

/// The folder the places plugin keeps each machine's joins in.
const PLACES: &str = "places";

/// The step that installs the newest release built with Homebrew.
pub const BREW_STEP: &str = "brew upgrade crumbkit/tap/board && board skills install";

/// What a release brings to a board: the plugins `apply` enables, and the
/// capability calls it runs then, each with its input, for a board that
/// had not been upgraded to that release.
struct Row {
    release: &'static str,
    enable: &'static [&'static str],
    migrate: &'static [(&'static str, &'static str)],
}

/// The board-side steps of each release that has any, oldest first.
const ROWS: &[Row] = &[Row {
    release: "0.1.8",
    enable: &["rules", "changes", "github"],
    migrate: &[("github.migrate", r#"{"apply": true}"#)],
}];

/// The newest release, and when Board last asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// When `git ls-remote` answered, as an RFC 3339 timestamp.
    pub checked: String,
    /// Whether the cache answered, without asking.
    pub cached: bool,
}

/// The newest release: the cache in `cache_home` when it was checked less
/// than 24 hours before `now`, otherwise the greatest `vX.Y.Z` tag that
/// `ask` gives, cached for next time. When `ask` fails, a cache under 7
/// days old answers, and an older or missing one is
/// `board::upgrade::release_unreachable`.
pub fn newest_release(
    cache_home: Option<&Path>,
    now: jiff::Timestamp,
    ask: &dyn Fn() -> Result<Vec<String>, String>,
) -> Result<Release, UpgradeError> {
    let file = cache_home.map(|home| home.join("board/release.json"));
    let cached = file.as_deref().and_then(read_cache);
    let age = |release: &Release| {
        (release.checked.parse::<jiff::Timestamp>())
            .map_or(i64::MAX, |checked| now.as_second() - checked.as_second())
    };
    if let Some(release) = cached
        .as_ref()
        .filter(|release| age(release) < FRESH_SECONDS)
    {
        return Ok(release.clone());
    }
    match ask() {
        Ok(tags) => {
            let newest = (tags.iter())
                .filter_map(|tag| tag.strip_prefix('v')?.parse::<Version>().ok())
                .filter(Version::is_release)
                .max()
                .ok_or_else(|| UpgradeError::Unreachable {
                    reason: format!("{RELEASES_URL} has no tag that names a release"),
                })?;
            let release = Release {
                version: newest.to_string(),
                checked: now.to_string(),
                cached: false,
            };
            if let Some(file) = &file {
                // A cache that cannot be written costs the next check one
                // more ask.
                let _ = write_cache(file, &release);
            }
            Ok(release)
        }
        Err(reason) => match cached.filter(|release| age(release) < KEPT_SECONDS) {
            Some(release) => Ok(release),
            None => Err(UpgradeError::Unreachable { reason }),
        },
    }
}

fn read_cache(file: &Path) -> Option<Release> {
    let value: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Some(Release {
        version: value
            .get("release")?
            .as_str()?
            .parse::<Version>()
            .ok()?
            .to_string(),
        checked: value.get("checked")?.as_str()?.to_owned(),
        cached: true,
    })
}

fn write_cache(file: &Path, release: &Release) -> std::io::Result<()> {
    let value = serde_json::json!({"release": release.version, "checked": release.checked});
    board_index::write_state(file, &canonical_json(&value).into_bytes())
}

/// Whether this machine runs the newest release, a newer one exists, or
/// the running Board is below the board's `min_board`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineState {
    Current,
    Behind,
    TooOld,
}

impl MachineState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Behind => "behind",
            Self::TooOld => "too_old",
        }
    }
}

/// Whether the board holds every enabled plugin's shipped schemas, holds
/// older ones that `apply` waits to replace until every machine has left a
/// note for this release, or holds older ones that `apply` may replace now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaState {
    Current,
    Waiting,
    Older,
}

impl SchemaState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Waiting => "waiting",
            Self::Older => "older",
        }
    }
}

/// An enabled plugin whose stored schemas differ from those this Board
/// ships, with each schema that does.
#[derive(Debug)]
pub struct Behind {
    pub plugin: String,
    pub schemas: Vec<SchemaProblem>,
}

/// A step this session may take, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub command: String,
    pub why: String,
}

/// A note in `/notes/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub path: String,
    pub blob: ObjectId,
    pub date: String,
    pub text: String,
}

/// What `board upgrade check` found.
#[derive(Debug)]
pub struct UpgradeCheck {
    /// The running release, such as `0.1.10`.
    pub running: String,
    /// Whether the running Board is a source build, numbered 0.0.0.
    pub source: bool,
    /// The newest release, or why none was found.
    pub newest: Result<Release, Refusal>,
    /// The board's `min_board`, as its message names it.
    pub min_board: Option<String>,
    pub machine: Option<String>,
    pub state: MachineState,
    pub schemas: SchemaState,
    pub plugins: Vec<Behind>,
    /// Each machine that has left no note for the running release.
    pub waiting: Vec<String>,
    pub steps: Vec<Step>,
    /// The notes dated within the last 14 days, newest first.
    pub notes: Vec<Note>,
}

/// What `board upgrade apply` did.
#[derive(Debug, Default)]
pub struct Applied {
    pub machine: String,
    /// The `min_board` version apply wrote, when it raised it.
    pub raised: Option<String>,
    /// Each plugin apply enabled, with what each wrote.
    pub enabled: Vec<String>,
    /// Each capability apply ran as a migration.
    pub migrated: Vec<String>,
    /// What a migration left as it is, or why it failed, by capability.
    pub refused: Vec<String>,
    /// The note apply wrote, or none when this machine already has one.
    pub note: Option<String>,
    /// Each machine that has left no note for this release; while one has
    /// not, apply writes no schema.
    pub waiting: Vec<String>,
}

/// What `apply` reads besides the board: where plugins are installed and
/// what a call runs with, where the index is kept, Board's built-in
/// commands, which an alias may not take, this machine's label, and today.
#[derive(Debug)]
pub struct Applying<'a> {
    pub plugins: &'a Plugins<'a>,
    pub cache: Option<&'a Path>,
    pub commands: &'a [&'a str],
    pub machine: Option<String>,
    pub today: Date,
}

/// The notes' file names, read as `<date>-board-<version>-on-<machine>.md`.
#[derive(Debug, Default)]
struct Machines {
    /// Each machine's newest release from its notes, and the newest date.
    newest: BTreeMap<String, (Version, Date)>,
    /// Machines with a places join.
    joined: BTreeSet<String>,
}

impl Machines {
    /// Each machine, other than `this`, that left a note within 90 days of
    /// `today` or has a join, and has no note for `release` or a newer one.
    fn lacking(&self, this: &str, release: &Version, today: Date) -> Vec<String> {
        let recent = (self.newest.iter())
            .filter(|(_, (_, date))| days_between(*date, today) <= MACHINE_DAYS)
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

/// The days from `from` to `to`.
fn days_between(from: Date, to: Date) -> i64 {
    from.until(to)
        .map_or(i64::MAX, |span| i64::from(span.get_days()))
}

/// The date, version and machine a note's file name `name` gives, when it
/// is one `apply` writes.
fn parse_note_name(name: &str) -> Option<(Date, Version, String)> {
    let (date, rest) = (name.get(..10)?, name.get(10..)?);
    let date: Date = date.parse().ok()?;
    let rest = rest.strip_prefix("-board-")?.strip_suffix(".md")?;
    let (version, machine) = rest.split_once("-on-")?;
    Some((date, version.parse().ok()?, machine.to_owned()))
}

/// The date a note's file name starts with.
fn note_date(name: &str) -> Option<Date> {
    name.get(..10)?.parse().ok()
}

/// The file name of the note `apply` writes on `machine` for `release`.
fn note_name(today: Date, release: &Version, machine: &str) -> String {
    format!("{today}-board-{release}-on-{machine}.md")
}

impl Board {
    /// What `board upgrade check` prints: the running Board against
    /// `newest` and `min_board`, each enabled plugin whose stored schemas
    /// differ, the steps this session may take, and the notes from the last
    /// 14 days before `today`. It writes nothing.
    pub fn upgrade_check(
        &self,
        plugins: Option<&Path>,
        newest: Result<Release, UpgradeError>,
        machine: Option<String>,
        today: Date,
    ) -> Result<UpgradeCheck, UpgradeError> {
        let running = self.running.clone();
        let gate = self.min_board_gate();
        let behind = self.behind(plugins)?;
        let read = self.machines()?;
        let this = machine.as_deref().unwrap_or_default();
        let waiting = read.lacking(this, &running.version, today);
        let noted = (read.newest.get(this)).is_some_and(|(version, _)| *version >= running.version);
        let state = match (&gate, &newest) {
            (Some(WriteGate::TooOld { .. } | WriteGate::Unreadable { .. }), _) => {
                MachineState::TooOld
            }
            (_, Ok(release)) if release_newer(release, &running) => MachineState::Behind,
            _ => MachineState::Current,
        };
        let schemas = match () {
            () if behind.is_empty() => SchemaState::Current,
            () if self.may_write_schemas(&waiting) => SchemaState::Older,
            () => SchemaState::Waiting,
        };
        let mut steps = Vec::new();
        if state != MachineState::Current {
            let version = (newest.as_ref().ok())
                .and_then(|release| release.version.parse().ok())
                .unwrap_or(running.version);
            steps.push(Step {
                command: install_step(&running, version),
                why: match state {
                    MachineState::TooOld => format!(
                        "this Board is {}, below the board's min_board, so every write and sync is refused",
                        running.version
                    ),
                    _ => format!(
                        "Board {version} is released and this machine runs {}",
                        running.version
                    ),
                },
            });
        }
        if state != MachineState::TooOld && (!noted || schemas == SchemaState::Older) {
            steps.push(Step {
                command: "board upgrade apply".to_owned(),
                why: if schemas == SchemaState::Older {
                    "the board holds older schemas, which apply replaces, and it writes this machine's note".to_owned()
                } else {
                    format!(
                        "this machine has left no note for Board {}; apply writes it",
                        running.version
                    )
                },
            });
        }
        Ok(UpgradeCheck {
            running: running.version.to_string(),
            source: running.is_source(),
            newest: newest.map_err(|error| error.refusal()),
            min_board: (self.config().min_board.as_ref()).map(ToString::to_string),
            machine,
            state,
            schemas,
            plugins: behind,
            waiting,
            steps,
            notes: self.recent_notes(today)?,
        })
    }

    /// `board upgrade apply`: checks `min_board` and the machines first,
    /// and writes nothing when this Board is below `min_board`. Once every
    /// other machine has left a note for this release or a newer one, it
    /// raises `min_board` to this release, enables each plugin whose
    /// schemas the board holds older and each that a release since the old
    /// `min_board` names, and runs that release's migrations. Last, it
    /// writes this machine's note, unless one for this release is there.
    /// While a machine has left no note, it writes the note alone and names
    /// that machine in `waiting`.
    pub fn upgrade_apply(&self, applying: &Applying<'_>) -> Result<Applied, UpgradeError> {
        match self.min_board_gate() {
            Some(WriteGate::TooOld {
                min_board,
                running,
                install,
            }) => {
                return Err(UpgradeError::TooOld {
                    min_board,
                    running,
                    install,
                });
            }
            Some(WriteGate::Unreadable { detail }) => {
                return Err(UpgradeError::MinBoardUnreadable { detail });
            }
            _ => {}
        }
        let machine = (applying.machine.clone()).ok_or(UpgradeError::MachineUnnamed)?;
        let running = self.running.version;
        let read = self.machines()?;
        let waiting = read.lacking(&machine, &running, applying.today);
        let mut applied = Applied {
            machine: machine.clone(),
            waiting: waiting.clone(),
            ..Applied::default()
        };
        let before = (read.newest.get(&machine)).map(|(version, _)| *version);
        if self.may_write_schemas(&waiting) {
            let floor = self.min_board_version();
            if floor.is_none_or(|floor| floor < running) {
                self.raise_min_board(&running)?;
                applied.raised = Some(running.to_string());
            }
            self.enable_all(applying, floor, &mut applied)?;
            self.migrate_all(applying, floor, &mut applied);
        }
        let noted = (read.newest.get(&machine)).is_some_and(|(version, _)| *version >= running);
        if !noted {
            let name = note_name(applying.today, &running, &machine);
            let text = note_text(&machine, before, running, &applied, &self.head_text());
            let path: LogicalPath = format!("/{NOTES}/{name}")
                .parse()
                .map_err(|_| UpgradeError::MachineUnnamed)?;
            self.put_file(&path, Expect::Absent, text.as_bytes())?;
            applied.note = Some(path.to_string());
        }
        Ok(applied)
    }

    /// What `min_board` makes of this Board's writes.
    fn min_board_gate(&self) -> Option<WriteGate> {
        (self.config().min_board.as_ref()).and_then(|minimum| minimum.gate(&self.running))
    }

    /// The version the board's `min_board` names, if any.
    fn min_board_version(&self) -> Option<Version> {
        self.config()
            .min_board
            .as_ref()
            .and_then(crate::version::MinBoard::version)
    }

    /// Whether `apply` may write stamped schemas: this is a release build,
    /// and every machine that `waiting` does not name has a note for this
    /// release, so raising `min_board` to it locks out every Board that
    /// would refuse a stamped schema.
    fn may_write_schemas(&self, waiting: &[String]) -> bool {
        !self.running.is_source() && waiting.is_empty()
    }

    /// Each enabled plugin whose stored schemas are missing or older.
    fn behind(&self, plugins: Option<&Path>) -> Result<Vec<Behind>, UpgradeError> {
        let listed = self.plugin_list(plugins).map_err(UpgradeError::Plugins)?;
        Ok((listed.plugins.into_iter())
            .filter(|entry| entry.enabled && matches!(entry.state, PluginState::Installed(_)))
            .filter_map(|entry| {
                let schemas: Vec<SchemaProblem> = (entry.schemas.into_iter())
                    .filter(|problem| {
                        matches!(
                            problem.code,
                            Code::PluginSchemaMissing | Code::PluginSchemaDiffers
                        )
                    })
                    .collect();
                (!schemas.is_empty()).then_some(Behind {
                    plugin: entry.name,
                    schemas,
                })
            })
            .collect())
    }

    /// The machines and releases the notes' file names give, and the
    /// machines with a places join.
    fn machines(&self) -> Result<Machines, UpgradeError> {
        let repository = self.repository();
        let mut machines = Machines::default();
        for name in (repository.names(&Source::WorkingTree, NOTES)).map_err(read_error)? {
            let Some((date, version, machine)) = parse_note_name(&name.segment) else {
                continue;
            };
            let entry = machines.newest.entry(machine).or_insert((version, date));
            *entry = (entry.0.max(version), entry.1.max(date));
        }
        for name in (repository.names(&Source::WorkingTree, PLACES)).map_err(read_error)? {
            if name.directory {
                machines.joined.insert(name.segment);
            }
        }
        Ok(machines)
    }

    /// The notes dated within 14 days before `today`, newest first.
    fn recent_notes(&self, today: Date) -> Result<Vec<Note>, UpgradeError> {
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
            .filter(|name| {
                note_date(name).is_some_and(|date| days_between(date, today) <= NOTE_DAYS)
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

    /// Writes `min_board` as `release`, keeping a build date it names.
    fn raise_min_board(&self, release: &Version) -> Result<(), UpgradeError> {
        let (blob, mut config, _) =
            config_file(self.repositories()).map_err(|_| UpgradeError::Changed)?;
        let fields = config.as_object_mut().ok_or(UpgradeError::Changed)?;
        let raised = match fields.get("min_board") {
            Some(Value::Object(pair)) => {
                let mut pair = pair.clone();
                pair.insert("version".to_owned(), Value::String(release.to_string()));
                Value::Object(pair)
            }
            Some(Value::String(text)) if text.parse::<Version>().is_err() => {
                serde_json::json!({"version": release.to_string(), "built": text})
            }
            _ => Value::String(release.to_string()),
        };
        fields.insert("min_board".to_owned(), raised);
        let path: LogicalPath = "/.board/board".parse().map_err(|_| UpgradeError::Changed)?;
        let bytes = canonical_json(&config).into_bytes();
        self.put(&path, Expect::Blob(blob), &bytes)?;
        Ok(())
    }

    /// Enables each plugin whose stored schemas are older and each that a
    /// release above `floor` names, one commit each.
    fn enable_all(
        &self,
        applying: &Applying<'_>,
        floor: Option<Version>,
        applied: &mut Applied,
    ) -> Result<(), UpgradeError> {
        let mut names: BTreeSet<String> = (self.behind(applying.plugins.directory)?.into_iter())
            .map(|behind| behind.plugin)
            .collect();
        for row in rows_since(floor, self.running.version) {
            names.extend(row.enable.iter().map(|name| (*name).to_owned()));
        }
        for name in names {
            let Ok(plugin) = name.parse::<PluginName>() else {
                continue;
            };
            let report = self.plugin_enable(
                applying.plugins.directory,
                applying.cache,
                &plugin,
                applying.commands,
            )?;
            if !report.put.writes.is_empty() || !report.removed.is_empty() {
                applied.enabled.push(name);
            }
        }
        Ok(())
    }

    /// Runs each migration that a release above `floor` names, recording
    /// what it refused or why it failed.
    fn migrate_all(&self, applying: &Applying<'_>, floor: Option<Version>, applied: &mut Applied) {
        // The enables changed `.board/board.json`, which this board read
        // when it opened, so the migrations run in the board opened again.
        let opened = self.open_beside(self.repository().path());
        let board = match opened {
            Ok(mut board) => {
                board.built_in = self.built_in;
                board
            }
            Err(error) => {
                applied
                    .refused
                    .push(format!("{}: {error}", error.code().as_str()));
                return;
            }
        };
        for row in rows_since(floor, self.running.version) {
            for (target, input) in row.migrate {
                let Ok(parsed) = target.parse::<Target>() else {
                    continue;
                };
                applied.migrated.push((*target).to_owned());
                match board.call(&parsed, input.as_bytes(), applying.plugins) {
                    Ok(report) => {
                        let refused = report.output.get("refused").and_then(Value::as_array);
                        for each in refused.into_iter().flatten() {
                            let each = each
                                .as_str()
                                .map_or_else(|| each.to_string(), str::to_owned);
                            applied.refused.push(format!("{target}: {each}"));
                        }
                    }
                    Err(failed) => applied
                        .refused
                        .push(format!("{target}: {}", failed_text(&failed))),
                }
            }
        }
    }

    /// The board's HEAD, as a note names it.
    fn head_text(&self) -> String {
        match self.repository().head() {
            Ok(Some(head)) => head.to_string(),
            _ => "no commit".to_owned(),
        }
    }
}

/// Each row for a release above `floor` and at or below `running`.
fn rows_since(floor: Option<Version>, running: Version) -> impl Iterator<Item = &'static Row> {
    ROWS.iter().filter(move |row| {
        row.release
            .parse::<Version>()
            .is_ok_and(|release| release <= running && floor.is_none_or(|floor| release > floor))
    })
}

fn failed_text(failed: &CallFailed) -> String {
    let refusal = failed.refusal();
    format!("{} {}", refusal.code.as_str(), refusal.message)
}

/// Whether `release` is newer than `running`. A source build is never
/// behind, since no release replaces it.
fn release_newer(release: &Release, running: &Running) -> bool {
    !running.is_source()
        && (release.version.parse::<Version>()).is_ok_and(|newest| newest > running.version)
}

/// The step that installs `version` for `running`: Homebrew for a release
/// build, and for a source build the steps the write gate names.
fn install_step(running: &Running, version: Version) -> String {
    if running.is_source() {
        format!(
            "{}, then `board skills install`",
            install(running, Some(version), None)
        )
    } else {
        BREW_STEP.to_owned()
    }
}

/// The note `apply` writes on `machine`: its heading states the fact, and
/// its body says what changed, at which board commit, and what an agent on
/// another machine runs.
fn note_text(
    machine: &str,
    before: Option<Version>,
    running: Version,
    applied: &Applied,
    head: &str,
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
         - min_board raised to: {}\n\
         - Plugins enabled: {}\n\
         - Migrations run: {}\n\
         - Records a migration refused: {}\n",
        applied.raised.as_deref().unwrap_or("unchanged"),
        list(&applied.enabled),
        list(&applied.migrated),
        list(&applied.refused),
    );
    if !applied.waiting.is_empty() {
        let _ = writeln!(
            text,
            "- Machines with no note for Board {running}: {}. The plugins' schemas wait until each has one.",
            applied.waiting.join(", ")
        );
    }
    text.push_str(
        "\nOn another machine, run `board upgrade check`, then the install step it prints and `board upgrade apply`.\n",
    );
    text
}

fn read_error(error: impl std::fmt::Display) -> UpgradeError {
    UpgradeError::Read {
        reason: error.to_string(),
    }
}

/// A check or apply that stopped.
#[derive(Debug, thiserror::Error)]
pub enum UpgradeError {
    #[error("Board could not find the newest release: {reason}")]
    Unreachable { reason: String },
    #[error(
        "this board needs {min_board}, and this is {running}, so apply wrote nothing; {install}"
    )]
    TooOld {
        min_board: String,
        running: String,
        install: String,
    },
    #[error("this Board cannot read the board's `min_board`, so apply wrote nothing: {detail}")]
    MinBoardUnreadable { detail: String },
    #[error(
        "no source names this machine, so apply cannot name its note: BOARD_MACHINE is unset, ~/.config/board/machine holds no name, and scutil and hostname gave none"
    )]
    MachineUnnamed,
    #[error("the board's .board/board.json changed or could not be read; run apply again")]
    Changed,
    #[error("Board could not read the notes or places: {reason}")]
    Read { reason: String },
    #[error(transparent)]
    Plugins(board_plugin::DiscoveryError),
    #[error(transparent)]
    Put(#[from] PutError),
    #[error(transparent)]
    Enable(#[from] EnableError),
}

impl UpgradeError {
    pub fn code(&self) -> Code {
        match self {
            Self::Unreachable { .. } => Code::UpgradeReleaseUnreachable,
            Self::TooOld { .. } => Code::ConfigBoardTooOld,
            Self::MinBoardUnreadable { .. } => Code::ConfigMinBoardUnreadable,
            Self::MachineUnnamed => Code::UpgradeMachineUnnamed,
            Self::Changed => Code::PutStale,
            Self::Read { .. } => Code::RepoUnreadable,
            Self::Plugins(error) => error.code(),
            Self::Put(error) => error.code(),
            Self::Enable(error) => error.code(),
        }
    }

    pub fn refusal(&self) -> Refusal {
        match self {
            Self::Put(error) => error.refusal(),
            _ => Refusal::new(self.code(), self, &board_model::Fields::default()),
        }
    }
}
