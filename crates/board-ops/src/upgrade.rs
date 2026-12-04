//! `board upgrade check` and `board upgrade apply`
//! (docs/architecture/released/upgrading.md): what this machine's Board and the
//! board's plugin schemas need after a release, and the board-side steps
//! that apply it, with a dated note in `/notes/` that tells the agents on
//! other machines what changed.

use std::collections::BTreeSet;
use std::path::Path;

use board_model::{Code, LogicalPath, ObjectId, PluginName, Refusal, canonical_json};
use board_plugin::Target;
use board_tree::WriteGate;
use jiff::civil::Date;
use serde_json::Value;

use crate::board::config_file;
use crate::enable::EnableError;
use crate::plugins::{PluginState, Plugins, SchemaProblem};
use crate::put::{Expect, PutError};
use crate::version::{MinBoard, Running, STAMPS_FROM, Version, install};
use crate::{Board, CallFailed};

mod guard;
mod needs;
mod notes;
mod release;
#[cfg(test)]
mod tests;

use guard::Guard;
use notes::note_text;

pub use release::{RELEASES_URL, Release, newest_release};

/// How many days of notes `check` prints.
pub(crate) const NOTE_DAYS: i64 = 14;

/// How many days a machine's last note keeps it among the machines that
/// must leave a note before `apply` raises `min_board`.
pub(crate) const MACHINE_DAYS: i64 = 90;

/// The line of a note that says its apply has not finished.
pub(crate) const PENDING: &str =
    "- This apply has not finished; the next apply on this machine rewrites this note.";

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
    /// What only the person may settle, in words that name no command.
    pub notices: Vec<String>,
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
    /// Whether the raise left the board with no id, because the system's
    /// random source could not be read; `board id show --apply` gives it
    /// one later.
    pub no_board_id: bool,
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
    /// The newest release `check` found, from its cache, if it found one.
    pub newest: Option<Release>,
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
        let floor = self.min_board_version();
        // A note for a newer release on a board below 0.1.10 means the board
        // may hold that release's schemas unstamped, which apply here leaves.
        let guard = self.guard(&read, floor, newest.as_ref().ok(), today)?;
        let state = match (&gate, &newest) {
            (Some(WriteGate::TooOld { .. } | WriteGate::Unreadable { .. }), _) => {
                MachineState::TooOld
            }
            (_, Ok(release)) if release_newer(release, &running) => MachineState::Behind,
            _ if guard.is_some() => MachineState::Behind,
            _ => MachineState::Current,
        };
        let covered = |behind: &Behind| {
            guard
                .as_ref()
                .is_some_and(|guard| guard.covers(&behind.plugin))
        };
        let schemas = if behind.is_empty() {
            SchemaState::Current
        } else if behind.iter().all(covered) {
            SchemaState::Newer
        } else {
            SchemaState::Older
        };
        let mut steps = Vec::new();
        if state != MachineState::Current {
            let released = (newest.as_ref().ok()).and_then(|release| release.version.parse().ok());
            let newer = guard.as_ref().map(|guard| guard.release);
            let version = released.max(newer).unwrap_or(running.version);
            let why = match (state, &guard) {
                (MachineState::TooOld, _) => format!(
                    "this Board is {}, below the board's min_board, so every write and sync is refused",
                    running.version
                ),
                (_, Some(guard)) => format!(
                    "{}. Until then apply here leaves the schemas that release planned to enable and runs no migration",
                    guard.reason()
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
        let unraised = !running.is_source() && floor.is_none_or(|floor| floor < running.version);
        // A source build's apply enables nothing, and the guard holds a plugin
        // it covers, so check names apply for a needed plugin only otherwise.
        let mut needed = if running.is_source() {
            BTreeSet::new()
        } else {
            self.needed()
        };
        needed.retain(|name| guard.as_ref().is_none_or(|guard| !guard.covers(name)));
        let why = if schemas == SchemaState::Older {
            Some("the board holds older schemas, which apply replaces, and it writes this machine's note".to_owned())
        } else if !needed.is_empty() {
            Some(needs::reason(&needed))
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
        // While the guard holds, apply has work only for older schemas the
        // guard does not cover; it runs no migration and raises nothing.
        let applies = guard.is_none() || schemas == SchemaState::Older || !needed.is_empty();
        if let Some(why) = why.filter(|_| state != MachineState::TooOld && applies) {
            steps.push(Step {
                command: "board upgrade apply".to_owned(),
                why,
            });
        }
        Ok(UpgradeCheck {
            running: running.version.to_string(),
            source: running.is_source(),
            newest: newest.map_err(|error| error.refusal()),
            min_board: (self.config().min_board.as_ref()).map(MinBoard::described),
            machine,
            state,
            schemas,
            plugins: behind,
            waiting,
            steps,
            notices: Vec::new(),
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
    /// build writes only its note.
    ///
    /// Below 0.1.10 no stamp marks the schemas a release wrote, so there a
    /// release build writes its note, naming the plugins it enables, before
    /// its first enable, and rewrites it at the end. While such a note names
    /// a newer release (`guard::holds`), apply lists each plugin that note
    /// planned to enable as refused and leaves it, runs no migration, and
    /// leaves `min_board`.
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
        let before = (read.notes.iter())
            .filter(|note| note.machine == machine && note.version < running)
            .map(|note| note.version)
            .max();
        let floor = self.min_board_version();
        let release = !self.running.is_source();
        let raising = (release && floor.is_none_or(|floor| floor < running)).then_some(running);
        let guard = self.guard(&read, floor, applying.newest.as_ref(), applying.today)?;
        let own = self.own_note(&read, &machine)?;
        let noted = (read.newest.get(&machine)).is_some_and(|(version, _)| *version >= running);
        let mut planned = (own.as_ref())
            .and_then(|own| guard::planned(&own.text))
            .unwrap_or_default();
        let mut pending = None;
        if release {
            let names = self.enable_names(applying, floor)?;
            let (held, enabling): (BTreeSet<String>, BTreeSet<String>) = (names.into_iter())
                .partition(|name| guard.as_ref().is_some_and(|guard| guard.covers(name)));
            // The enables run before min_board is raised, so a schema is
            // stamped only when the min_board found admits only Boards that
            // tolerate a stamp. A first apply that raises min_board to 0.1.10
            // therefore writes unstamped schemas, and the next release's
            // apply stamps them.
            let stamps = floor.is_some_and(|floor| floor >= STAMPS_FROM);
            // Below 0.1.10 the note that names this release and the plugins
            // it enables stands in for a stamp, so it is written before the
            // first enable, and a crash after an enable leaves it in place.
            let listed = (own.as_ref()).and_then(|own| guard::planned(&own.text));
            let covered = listed.is_some_and(|listed| enabling.is_subset(&listed));
            planned.extend(enabling.iter().cloned());
            if !stamps && !enabling.is_empty() && !covered {
                let text = note_text(
                    &machine,
                    before,
                    running,
                    &applied,
                    &planned,
                    &self.head_text(),
                    true,
                );
                pending = self.note_first(own.as_ref(), applying.today, &machine, &text)?;
            }
            if let Some(guard) = &guard {
                refuse_held(guard, &held, applying.rows, floor, &mut applied);
            }
            self.enable_all(applying, &enabling, stamps, &mut applied)?;
            if guard.is_none() {
                self.migrate_all(applying, floor, &mut applied);
            }
        }
        // min_board is raised last, and only when every enable and migration
        // went through, so a rerun after a partial apply still reads the old
        // floor and takes the same release rows. While the guard holds it
        // stays below 0.1.10, where the guard still protects the schemas a
        // newer release may have written unstamped.
        let raise = raising.filter(|_| applied.refused.is_empty() && guard.is_none());
        if let Some(release) = raise
            && let Some(no_board_id) = self.raise_min_board(&release)?
        {
            applied.raised = Some(release.to_string());
            applied.no_board_id = no_board_id;
        }
        let target = match (pending, own) {
            (Some((path, blob)), _) => Some((path, Expect::Blob(blob))),
            (None, Some(own)) if own.text.contains(PENDING) => {
                Some((own.path, Expect::Blob(own.blob)))
            }
            (None, _) if !noted => Some((
                self.note_path(None, applying.today, &machine)?,
                Expect::Absent,
            )),
            (None, _) => None,
        };
        if let Some((path, expect)) = target {
            let text = note_text(
                &machine,
                before,
                running,
                &applied,
                &planned,
                &self.head_text(),
                false,
            );
            self.put_file(&path, expect, text.as_bytes())?;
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

    /// Writes `min_board` as `release`, keeping a build date it names. It
    /// returns `None` when it wrote nothing, and else whether the board is
    /// left with no id because the system's random source could not be
    /// read. It reads `min_board` again and writes
    /// nothing when that is already at or above `release`, as it is when
    /// another machine's raise arrived after the board was opened, so apply
    /// never lowers it. The same put writes the board's id when the board
    /// holds none, and keeps the one it holds
    /// (docs/architecture/records/ids/board.md).
    fn raise_min_board(&self, release: &Version) -> Result<Option<bool>, UpgradeError> {
        let (blob, mut config, _) =
            config_file(self.repositories()).map_err(|_| UpgradeError::Changed)?;
        let fields = config.as_object_mut().ok_or(UpgradeError::Changed)?;
        let fresh = match fields.get("min_board").cloned() {
            None => None,
            // A min_board this Board cannot read may be a newer machine's, so
            // apply refuses rather than overwrite it.
            Some(value) => match serde_json::from_value::<MinBoard>(value) {
                Ok(fresh) if fresh.readable() => Some(fresh),
                _ => return Err(UpgradeError::Changed),
            },
        };
        if (fresh.as_ref().and_then(MinBoard::version)).is_some_and(|fresh| fresh >= *release) {
            return Ok(None);
        }
        let mut raised = match fields.get("min_board") {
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
        let held = fresh.as_ref().and_then(MinBoard::board_id);
        let mut no_board_id = false;
        if held.is_none() {
            match crate::id::draw_board_id() {
                Some(id) => raised = crate::id::with_board_id(Some(&raised), &id),
                None => no_board_id = true,
            }
        }
        fields.insert("min_board".to_owned(), raised);
        let path: LogicalPath = "/.board/board".parse().map_err(|_| UpgradeError::Changed)?;
        let bytes = canonical_json(&config).into_bytes();
        self.put(&path, Expect::Blob(blob), &bytes)?;
        Ok(Some(no_board_id))
    }

    /// Each plugin whose stored schemas are older, each that a plugin the
    /// board enables needs, and each that a release above `floor` names.
    fn enable_names(
        &self,
        applying: &Applying<'_>,
        floor: Option<Version>,
    ) -> Result<BTreeSet<String>, UpgradeError> {
        let mut names: BTreeSet<String> = (self.behind(applying.plugins.directory)?.into_iter())
            .map(|behind| behind.plugin)
            .collect();
        names.extend(self.needed());
        for row in rows_since(applying.rows, floor, self.running.version) {
            names.extend(row.enable.iter().map(|name| (*name).to_owned()));
        }
        Ok(names)
    }

    /// Enables each plugin of `names`, one commit each.
    fn enable_all(
        &self,
        applying: &Applying<'_>,
        names: &BTreeSet<String>,
        stamps: bool,
        applied: &mut Applied,
    ) -> Result<(), UpgradeError> {
        for name in names {
            let Ok(plugin) = name.parse::<PluginName>() else {
                continue;
            };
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
                applied.enabled.push(name.clone());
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

/// Lists as refused each plugin of `held`, whose schemas a newer release's
/// note planned to enable, and each migration of the rows above `floor`,
/// since that release may already have run it against what it wrote.
fn refuse_held(
    guard: &Guard,
    held: &BTreeSet<String>,
    rows: &[ReleaseRow],
    floor: Option<Version>,
    applied: &mut Applied,
) {
    let reason = guard.reason();
    let code = Code::PluginSchemaNewer.as_str();
    for name in held {
        applied
            .refused
            .push(format!("plugin {name}: {code}: {reason}"));
    }
    for row in rows_since(rows, floor, guard.running) {
        for (target, _) in row.migrate {
            applied.refused.push(format!("{target}: not run: {reason}"));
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
