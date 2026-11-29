//! `board upgrade check` and `board upgrade apply`
//! (docs/architecture/released/upgrading.md): what this machine's Board and the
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
use crate::version::{MinBoard, Running, STAMPS_FROM, Version, install};
use crate::{Board, CallFailed};

mod release;
#[cfg(test)]
mod tests;

pub use release::{RELEASES_URL, Release, newest_release};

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
pub const BREW_STEP: &str = crate::version::BREW_STEP;

/// What a release brings to a board: the plugins `apply` enables, and the
/// capability calls it runs then, each with its input, for a board that
/// had not been upgraded to that release.
#[derive(Debug)]
pub struct ReleaseRow {
    pub release: &'static str,
    pub enable: &'static [&'static str],
    pub migrate: &'static [(&'static str, &'static str)],
}

/// The board-side steps of each release that has any, oldest first.
pub const RELEASE_ROWS: &[ReleaseRow] = &[ReleaseRow {
    release: "0.1.8",
    enable: &["rules", "changes", "github"],
    migrate: &[("github.migrate", r#"{"apply": true}"#)],
}];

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

/// Whether the board holds every enabled plugin's shipped schemas, older
/// ones that `apply` replaces, or ones that differ while a note names a
/// newer release, which `apply` leaves for that release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaState {
    Current,
    Older,
    Newer,
}

impl SchemaState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Current => "current",
            Self::Older => "older",
            Self::Newer => "newer",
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
    /// What a migration left as it is, or why it failed, by capability, and
    /// each plugin whose schema a newer Board stamped. While it lists
    /// anything, apply leaves `min_board` as it is.
    pub refused: Vec<String>,
    /// The note apply wrote, or none when this machine already has one.
    pub note: Option<String>,
    /// Each machine that has left no note for this release, which must
    /// install it before it writes the board again.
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
    /// The board-side steps of each release, `RELEASE_ROWS` but in tests.
    pub rows: &'a [ReleaseRow],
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

    /// The newest release any machine's note names, when it is newer than
    /// `running`. A source build has none, since its apply enables nothing.
    fn newer_than(&self, running: &Running) -> Option<Version> {
        let newest = self.newest.values().map(|(version, _)| *version).max()?;
        (!running.is_source() && newest > running.version).then_some(newest)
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
        // A machine's note for a newer release means the board may hold that
        // release's schemas unstamped, which apply here would replace.
        let newer = read.newer_than(&running);
        let state = match (&gate, &newest) {
            (Some(WriteGate::TooOld { .. } | WriteGate::Unreadable { .. }), _) => {
                MachineState::TooOld
            }
            (_, Ok(release)) if release_newer(release, &running) => MachineState::Behind,
            _ if newer.is_some() => MachineState::Behind,
            _ => MachineState::Current,
        };
        let schemas = match (behind.is_empty(), newer) {
            (true, _) => SchemaState::Current,
            (false, Some(_)) => SchemaState::Newer,
            (false, None) => SchemaState::Older,
        };
        let mut steps = Vec::new();
        if state != MachineState::Current {
            let released = (newest.as_ref().ok()).and_then(|release| release.version.parse().ok());
            let version = released.max(newer).unwrap_or(running.version);
            let why = match (state, newer) {
                (MachineState::TooOld, _) => format!(
                    "this Board is {}, below the board's min_board, so every write and sync is refused",
                    running.version
                ),
                (_, Some(newer)) => format!(
                    "a note in /notes names Board {newer}, newer than this Board {}, so apply here would replace that release's schemas and leaves them",
                    running.version
                ),
                (MachineState::Behind | MachineState::Current, None) => format!(
                    "Board {version} is released and this machine runs {}",
                    running.version
                ),
            };
            steps.push(Step {
                command: install_step(&running, version),
                why,
            });
        }
        // A release build's apply raises min_board to its release once every
        // enable and migration goes through, so while min_board is lower an
        // apply that refused has more to do, and a rerun retries it.
        let floor = self.min_board_version();
        let unraised = !running.is_source() && floor.is_none_or(|floor| floor < running.version);
        let why = if schemas == SchemaState::Older {
            Some("the board holds older schemas, which apply replaces, and it writes this machine's note".to_owned())
        } else if !noted {
            Some(format!(
                "this machine has left no note for Board {}; apply writes it",
                running.version
            ))
        } else if unraised {
            let floor = floor.map_or_else(|| "unset".to_owned(), |floor| floor.to_string());
            Some(format!(
                "the board's min_board is {floor}, below Board {}; apply raises it once every enable and migration goes through, and this machine's last note lists what refused",
                running.version
            ))
        } else {
            None
        };
        if let Some(why) = why.filter(|_| state != MachineState::TooOld && newer.is_none()) {
            steps.push(Step {
                command: "board upgrade apply".to_owned(),
                why,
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

    /// `board upgrade apply`: writes nothing when this Board is below
    /// `min_board`. A release build enables each plugin whose schemas the
    /// board holds older and each that a release since the old `min_board`
    /// names, and runs those releases' migrations. When every one went
    /// through, it raises `min_board` to this release. Last, it writes this
    /// machine's note, unless one for this release is there. Each machine
    /// that has left no note for this release is named in `waiting`; it
    /// installs this release before it writes the board again. A source
    /// build writes only its note. While a note names a newer release than
    /// this one, apply enables nothing and lists each plugin it would have
    /// enabled as refused, since that release's schemas may be unstamped.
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
        let floor = self.min_board_version();
        let release = !self.running.is_source();
        let raising = (release && floor.is_none_or(|floor| floor < running)).then_some(running);
        if release {
            // The enables run before min_board is raised, so a schema is
            // stamped only when the min_board found admits only Boards that
            // tolerate a stamp. A first apply that raises min_board to 0.1.10
            // therefore writes unstamped schemas, and the next release's
            // apply stamps them.
            let stamps = floor.is_some_and(|floor| floor >= STAMPS_FROM);
            // Below 0.1.10 no stamp tells this Board that a newer release
            // wrote a schema, so a newer machine's note stands in for one.
            let newer = read.newer_than(&self.running);
            self.enable_all(applying, floor, stamps, newer, &mut applied)?;
            self.migrate_all(applying, floor, &mut applied);
        }
        // min_board is raised last, and only when every enable and migration
        // went through, so a rerun after a partial apply still reads the old
        // floor and takes the same release rows.
        if let Some(release) = raising.filter(|_| applied.refused.is_empty())
            && self.raise_min_board(&release)?
        {
            applied.raised = Some(release.to_string());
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
        self.config().min_board.as_ref().and_then(MinBoard::version)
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

    /// Writes `min_board` as `release`, keeping a build date it names, and
    /// returns whether it wrote. It reads `min_board` again and writes
    /// nothing when that is already at or above `release`, as it is when
    /// another machine's raise arrived after the board was opened, so apply
    /// never lowers it.
    fn raise_min_board(&self, release: &Version) -> Result<bool, UpgradeError> {
        let (blob, mut config, _) =
            config_file(self.repositories()).map_err(|_| UpgradeError::Changed)?;
        let fields = config.as_object_mut().ok_or(UpgradeError::Changed)?;
        let fresh = (fields.get("min_board").cloned())
            .and_then(|value| serde_json::from_value::<MinBoard>(value).ok());
        if (fresh.as_ref().and_then(MinBoard::version)).is_some_and(|fresh| fresh >= *release) {
            return Ok(false);
        }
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
        Ok(true)
    }

    /// Enables each plugin whose stored schemas are older and each that a
    /// release above `floor` names, one commit each. While a note names
    /// `newer`, a release above this one, it lists each as refused instead.
    fn enable_all(
        &self,
        applying: &Applying<'_>,
        floor: Option<Version>,
        stamps: bool,
        newer: Option<Version>,
        applied: &mut Applied,
    ) -> Result<(), UpgradeError> {
        let mut names: BTreeSet<String> = (self.behind(applying.plugins.directory)?.into_iter())
            .map(|behind| behind.plugin)
            .collect();
        for row in rows_since(applying.rows, floor, self.running.version) {
            names.extend(row.enable.iter().map(|name| (*name).to_owned()));
        }
        for name in names {
            let Ok(plugin) = name.parse::<PluginName>() else {
                continue;
            };
            if let Some(newer) = newer {
                let code = Code::PluginSchemaNewer.as_str();
                applied.refused.push(format!(
                    "plugin {name}: {code}: a note in /notes names Board {newer}, newer than this Board {}, so apply leaves the schemas that release may have written; install Board {newer}",
                    self.running.version
                ));
                continue;
            }
            let enabled = self.plugin_enable_with(
                applying.plugins.directory,
                applying.cache,
                &plugin,
                applying.commands,
                stamps,
            );
            let report = match enabled {
                // No older Board replaces a newer one's schema, so the
                // plugin is listed and min_board stays.
                Err(error @ EnableError::Newer { .. }) => {
                    let code = error.code().as_str();
                    applied
                        .refused
                        .push(format!("plugin {name}: {code}: {error}"));
                    continue;
                }
                enabled => enabled?,
            };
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
        for row in rows_since(applying.rows, floor, self.running.version) {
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
fn rows_since(
    rows: &[ReleaseRow],
    floor: Option<Version>,
    running: Version,
) -> impl Iterator<Item = &ReleaseRow> {
    rows.iter().filter(move |row| {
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
         - Refused: {}\n",
        applied.raised.as_deref().unwrap_or("unchanged"),
        list(&applied.enabled),
        list(&applied.migrated),
        list(&applied.refused),
    );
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
