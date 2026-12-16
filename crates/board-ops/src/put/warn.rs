//! Writes that warn: a record or file Board writes although a check fails,
//! and the task each such write files in the board it writes
//! (docs/architecture/writes.md, Warnings).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use board_model::{
    Code, Fields, LogicalPath, RecordType, escaped, frontmatter, frontmatter_prose,
    render_frontmatter, several_faults,
};
use board_tree::{Judged, Lock, Resolver, Working};
use serde_json::{Map, Value, json};

use super::{Expect, Prepared, PutError, Refused, Removal, Schemas, credential, refused};
use crate::board::Board;
use crate::put::Bulk;
use crate::put::Written;
use crate::verdict::{Fault, SchemaFound};

/// The type of the task a warned write files.
pub const TASK_TYPE: &str = "tasks/task/v3";

/// What a task a put files for its warnings is filed for.
#[derive(Debug)]
pub(crate) struct Filed {
    /// The task's path as its warnings show it ([`Warning::task`]).
    pub(crate) shown: String,
}

/// What a check found wrong with a record or file that a put wrote anyway.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub code: Code,
    /// What failed, as the refusal states the fault, with no word that says
    /// the record was refused: Board wrote it.
    pub message: String,
    /// The refusal a strict put gives in place of this warning.
    pub refusal: String,
    pub fields: Fields,
    /// The type the record claims, when it claims a well-formed one.
    pub record_type: Option<RecordType>,
    /// The path of the task the write filed or extended, with each span
    /// gitleaks finds a credential in shown as `*`, or `None` when the put
    /// filed no task for it.
    pub task: Option<String>,
    /// The path of the task for this warning, shown as [`Warning::task`]
    /// would show it, which the put names if it files the task.
    pub(crate) shown_task: Option<String>,
    /// What the task lists the record with: [`Warning::message`], naming
    /// the record by its path in the board that files the task, which
    /// differs from the caller's through a mount.
    pub(crate) listed: String,
}

impl Warning {
    /// Whether the put filed this warning's record in `task`, the path of
    /// a task in the board that files it. The task is matched by the path
    /// [`task_path`] gives for the warning's code and record type, which
    /// no masking changes, never by [`Warning::task`], which shows every
    /// task as `*` when the scan that masks it cannot finish.
    pub(crate) fn filed_in(&self, task: &LogicalPath) -> bool {
        self.task.is_some()
            && task_path(self.code, self.record_type.as_ref()).as_ref() == Some(task)
    }
}

/// The paths a put through a mount shows its caller: the mount, and each
/// record's path from the caller's root by the path it lands at in the
/// mounted board.
#[derive(Clone, Debug)]
pub(crate) struct ShownThrough {
    pub(crate) mount: LogicalPath,
    pub(crate) paths: BTreeMap<LogicalPath, LogicalPath>,
}

impl ShownThrough {
    /// `error` naming the record or file it refuses by the caller's path.
    fn shown(&self, mut error: PutError) -> PutError {
        if let PutError::Record { path, .. } | PutError::Nul { path, .. } = &mut error
            && let Some(shown) = self.paths.get(path)
        {
            path.clone_from(shown);
        }
        error
    }

    /// `path`, a path in the mounted board, from the caller's root.
    fn beneath(&self, path: &LogicalPath) -> String {
        (self.mount.beneath(path)).map_or_else(|_| path.to_string(), |shown| shown.to_string())
    }
}

impl Refused {
    /// Whether Board writes the record and warns, rather than refusing it:
    /// a record of a user's type that fails its schema or has no usable
    /// one, a record with no `$type` or one that is not a type name, and a
    /// plugin manifest or repository record that does not read. Every
    /// other refusal keeps it: among them a record of another of Board's
    /// own types that does not read as that type, a `board` type Board
    /// does not know, and a record whose `$type` a command-line put's drops
    /// removed.
    pub(crate) fn warns(&self) -> bool {
        match self {
            Self::NoType => true,
            // A record whose `$type` the drops removed would be stored
            // untyped, out of reach of every later check.
            Self::AfterDrops { refused, .. } => {
                !matches!(**refused, Self::NoType) && refused.warns()
            }
            Self::Fault(fault) => match fault {
                Fault::Record(_) | Fault::Manifest(_) | Fault::Repository(_) => true,
                Fault::NoSchema { found, .. } => !matches!(found, SchemaFound::Symlink(_)),
                Fault::Code(code) => *code == Code::RecordBadType,
                Fault::Schema(_) | Fault::Own { .. } => false,
            },
            Self::Json(_) | Self::Frontmatter(_) | Self::Empty | Self::NotAnObject => false,
        }
    }
}

impl PutError {
    /// What a warning in place of this refusal says: the fault, with no
    /// word that says the record was refused or cannot be written.
    fn warning_text(&self) -> String {
        match self {
            Self::Record { path, refused } => {
                format!("the record for {path}{}", refused::stated(refused, path))
            }
            Self::Nul { path, offset } => format!("{path} holds NUL at byte offset {offset}"),
            _ => self.to_string(),
        }
    }

    /// Whether the class of this refusal warns (docs/architecture/errors.md).
    pub(crate) fn warns(&self) -> bool {
        match self {
            Self::Record { refused, .. } => refused.warns(),
            Self::Nul { .. } | Self::VarUnused { .. } | Self::BulkReason { .. } => true,
            _ => false,
        }
    }
}

impl Board {
    /// Makes every put of this board, and of a board it puts through a
    /// mount, refuse what it would otherwise write with a warning.
    pub const fn put_strictly(&mut self) {
        self.writing.strict = true;
    }

    /// Marks every commit this board makes from now on as a bulk one, with
    /// the trailer `Board-Bulk: <reason>`. A reason no trailer can hold is
    /// left off, and each commit's first write carries a warning
    /// for it, unless the put is strict, which refuses it here, or the
    /// `refuse` list of the board that writes names
    /// `board::put::bulk_reason` with no paths, which refuses the write.
    pub fn mark_bulk_reason(&mut self, reason: &str) -> Result<(), PutError> {
        match Bulk::new(reason) {
            Ok(bulk) => self.mark_bulk(bulk),
            Err(error) => {
                // The reason is left off the commit, so no scan reads it:
                // the warning, and a strict refusal, show a credential in it
                // as `*`, as a refusal does.
                if self.writing.strict {
                    return Err(self.echoless(error));
                }
                let mut warning = self.warning(&error, None, None);
                let shown = self.echoless(PutError::BulkReason {
                    reason: reason.to_owned(),
                });
                (warning.message, warning.fields) = (shown.to_string(), shown.fields());
                warning.refusal.clone_from(&warning.message);
                warning.listed.clone_from(&warning.message);
                self.writing.bad_bulk_reason = Some(reason.to_owned());
                self.writing.bulk_warning = Some(warning);
            }
        }
        Ok(())
    }

    /// The refusal of a `--bulk` reason no trailer can hold, when this
    /// board's `refuse` list names `board::put::bulk_reason` with no paths.
    /// The board that writes judges it, so a put through a mount is judged
    /// by the mounted board's list alone, as a put made there is.
    pub(crate) fn refuses_bulk_reason(&self) -> Option<PutError> {
        let reason = self.writing.bad_bulk_reason.as_ref()?;
        (self.config().refuses(Code::PutBulkReason, "")).then(|| {
            self.echoless(PutError::BulkReason {
                reason: reason.clone(),
            })
        })
    }

    /// `error`, a refusal of a write that lands at the physical `file`, as
    /// a warning, when its class warns and neither a strict put, the
    /// board's `refuse` list nor a `file` under `.board/` keeps it a
    /// refusal; otherwise `error`. The
    /// warning shows each span gitleaks finds a credential in as `*`, as
    /// the refusal would (`Board::echoless`), so neither its message, its
    /// fields nor the task it files echoes one. Through a mount it names
    /// the record and its task by their paths from the caller's root, as
    /// a strict put's refusal names the record, and the task it files
    /// lists the record by its path in the mounted board.
    pub(crate) fn warned(
        &self,
        mut error: PutError,
        file: &str,
        record_type: Option<RecordType>,
    ) -> Result<Warning, PutError> {
        // Under `.board/`, a refusal keeps refusing, as it did before
        // warnings: a schema, a plugin's manifest or the configuration that
        // does not read would turn off checks or keep the board shut.
        let own = file == ".board" || file.starts_with(".board/");
        if !error.warns() || own || self.writing.strict || self.config().refuses(error.code(), file)
        {
            return Err(error);
        }
        // Each fault is masked as the record holds it, before an escape can
        // join a credential to the character before it.
        self.shown_faults(error.record_error_mut());
        let Some(through) = &self.writing.through else {
            return Ok(self.warning(&error, record_type, None));
        };
        let listed = error.warning_text();
        Ok(self.warning(&through.shown(error), record_type, Some((through, listed))))
    }

    /// The warning in place of `error`, a refusal whose class warns and
    /// whose schema faults [`Board::shown_faults`] has read, with
    /// each span gitleaks finds a credential in shown as `*`. A put through
    /// a mount gives `through`, and the message its task lists.
    fn warning(
        &self,
        error: &PutError,
        record_type: Option<RecordType>,
        through: Option<(&ShownThrough, String)>,
    ) -> Warning {
        let task = task_path(error.code(), record_type.as_ref());
        let mut shown_task = task.map(|task| match &through {
            Some((through, _)) => through.beneath(&task),
            None => task.to_string(),
        });
        let listed = through.map(|(_, listed)| listed);
        let mut warning = Warning {
            code: error.code(),
            message: error.warning_text(),
            refusal: error.to_string(),
            fields: error.fields(),
            record_type,
            task: None,
            shown_task: None,
            listed: listed.unwrap_or_else(|| error.warning_text()),
        };
        // The task's path is named after the record's type, which may hold
        // a credential, so it is shown as every other text is.
        self.redacting(&mut |each| {
            each(&mut warning.message);
            each(&mut warning.listed);
            each(&mut warning.refusal);
            credential::field_texts(&mut warning.fields, each);
            // No later scan reads what a put that succeeds prints, as one
            // reads a refusal's, so each fault's printed texts are read.
            for fault in &mut warning.fields.faults {
                each(&mut fault.pointer);
                each(&mut fault.fix);
            }
            if let Some(task) = &mut shown_task {
                each(task);
            }
        });
        warning.shown_task = shown_task;
        warning
    }

    /// `prepared`, with a task for each code and record type its warnings
    /// name, filed or extended in this board, when the board holds the
    /// schema of [`TASK_TYPE`]. A task's path passes each check a caller's
    /// path passes: one the put cannot place, such as one that leads
    /// through a link out of the board or into `.board/`, or that differs
    /// only in case from a file HEAD holds, is left out, and so is one at
    /// a file that the put writes or removes in `removed`, in any case. Its
    /// warnings then name no task. The scan of new paths reads the task's
    /// path with the rest ([`Board::scan_credentials`]).
    pub(crate) fn file_tasks<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        mut prepared: Vec<Prepared>,
        removed: &[Removal],
    ) -> Vec<Prepared> {
        if prepared.iter().all(|item| item.warnings.is_empty()) {
            return prepared;
        }
        let Ok(task_type) = TASK_TYPE.parse::<RecordType>() else {
            return prepared;
        };
        if schemas.schema(self, &task_type).is_err() {
            return prepared;
        }
        let mut tasks: BTreeMap<LogicalPath, Vec<(usize, usize)>> = BTreeMap::new();
        for (at, item) in prepared.iter().enumerate() {
            for (each, warning) in item.warnings.iter().enumerate() {
                let Some(path) = task_path(warning.code, warning.record_type.as_ref()) else {
                    continue;
                };
                tasks.entry(path).or_default().push((at, each));
            }
        }
        for (path, warned) in tasks {
            let listed: Vec<(LogicalPath, &Warning)> = (warned.iter())
                .map(|(at, each)| (prepared[*at].path.clone(), &prepared[*at].warnings[*each]))
                .collect();
            let mut task = match self.task(lock, view, schemas, &path, &listed) {
                Ok(task) => task,
                Err(Unfiled::Uncommitted) => {
                    for (at, each) in warned {
                        not_updated(&mut prepared[at].warnings[each]);
                    }
                    continue;
                }
                Err(Unfiled::Other) => continue,
            };
            // Two files whose paths differ only in case are one file on a
            // case-insensitive file system, as a batch's lines are.
            let file = task.target.path.as_str();
            let clashes = (prepared.iter().map(|other| other.target.path.as_str()))
                .chain(removed.iter().map(|removal| removal.file.as_str()))
                .any(|other| other.eq_ignore_ascii_case(file));
            if clashes {
                continue;
            }
            let (_, warning) = &listed[0];
            task.filed = Some(Filed {
                shown: (warning.shown_task.clone()).unwrap_or_else(|| path.to_string()),
            });
            for (at, each) in warned {
                let warning = &mut prepared[at].warnings[each];
                warning.task.clone_from(&warning.shown_task);
            }
            prepared.push(task);
        }
        prepared
    }

    /// `writes`, the report of `prepared`, with each task the put filed
    /// shown by its path and file with each span gitleaks finds a
    /// credential in as `*`, as its warnings show it. Only a task whose
    /// warnings' path was cut is read again.
    pub(crate) fn show_tasks<'p>(
        &self,
        writes: &mut [Written],
        prepared: impl IntoIterator<Item = &'p Prepared>,
    ) {
        for (written, item) in writes.iter_mut().zip(prepared) {
            let Some(filed) = &item.filed else { continue };
            if filed.shown == item.path.as_str() {
                continue;
            }
            let (mut display, mut file) =
                (written.display.to_string(), written.location.path.clone());
            self.redacting(&mut |each| {
                each(&mut display);
                each(&mut file);
            });
            let shown = display.parse().or_else(|_| "/*".parse());
            if let Ok(shown) = shown {
                written.display = shown;
            }
            written.location.path = file;
        }
    }

    /// The task at `path` with each of `listed` added, ready to write.
    /// [`Unfiled::Uncommitted`] when the board commits its puts and the
    /// task's file holds edits no commit holds, which the put's commit
    /// would otherwise carry; [`Unfiled::Other`] when it cannot be read or
    /// placed, a file there is not a task, or it would itself warn.
    fn task<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        path: &LogicalPath,
        listed: &[(LogicalPath, &Warning)],
    ) -> Result<Prepared, Unfiled> {
        let target = view.file_target(path).map_err(|_| Unfiled::Other)?;
        // One read gives both the bytes the task is built from and the
        // judgement that no commit is missing them. A file that differs
        // from HEAD only by git's line-ending conversion is built from
        // HEAD's bytes, so the commit keeps HEAD's line endings.
        let (read, stored) = match self.read_task(&target.path) {
            Ok(Read::Committed(working)) => (working, None),
            Ok(Read::Converted(working, head)) => (working, Some(head)),
            Ok(Read::Uncommitted) => return Err(Unfiled::Uncommitted),
            Err(_) => return Err(Unfiled::Other),
        };
        let (held, expect) = match read {
            Working::Missing => (None, Expect::Absent),
            Working::Read(contents) => (
                Some(
                    String::from_utf8(stored.unwrap_or(contents.bytes))
                        .map_err(|_| Unfiled::Other)?,
                ),
                Expect::Blob(contents.blob),
            ),
            Working::TooLarge => return Err(Unfiled::Other),
        };
        // A file there that is not a task, such as a person's notes, is
        // left as it is, and the warning names no task.
        if held.as_deref().is_some_and(|text| !is_task(text)) {
            return Err(Unfiled::Other);
        }
        let text = task_text(held.as_deref(), listed).ok_or(Unfiled::Other)?;
        let task = self.prepare_file(lock, view, schemas, path, expect, text.as_bytes());
        let task = task.map_err(|_| Unfiled::Other)?;
        if task.warnings.is_empty() {
            Ok(task)
        } else {
            Err(Unfiled::Other)
        }
    }
}

impl Board {
    /// The task's working-tree file at `file`, read once: on a board that
    /// commits its puts, [`Read::Uncommitted`] when it holds edits no
    /// commit holds ([`board_tree::Repository::read_uncommitted`]).
    fn read_task(&self, file: &str) -> Result<Read, board_tree::GitError> {
        let repository = self.repository();
        if !self.config().commit_on_put {
            return Ok(Read::Committed(repository.read_working(file)?));
        }
        Ok(match repository.read_uncommitted(file)? {
            (_, Judged::Edited) => Read::Uncommitted,
            (working, Judged::Converted(head)) => Read::Converted(working, head),
            (working, Judged::Clean) => Read::Committed(working),
        })
    }

    /// Takes out of `prepared`, and out of `previous`, which holds one
    /// entry for each of `prepared`, each task the put files whose file no
    /// longer holds what the put read from it, or that now holds edits no
    /// commit holds, such as a note a person saved while the put ran. The
    /// task is left as the person left it, and each warning that named it
    /// names no task and says the task was not updated.
    pub(crate) fn leave_moved_tasks<T>(&self, prepared: &mut Vec<Prepared>, previous: &mut Vec<T>) {
        let mut at = 0;
        while at < prepared.len() {
            let item = &prepared[at];
            let moved = item.filed.is_some() && !self.task_unmoved(item);
            if !moved {
                at += 1;
                continue;
            }
            previous.remove(at);
            Self::leave_task(prepared, at, []);
        }
    }

    /// Takes the task at `at` out of `prepared`: each warning that named
    /// it, in `prepared` and in `reported`, names no task and says the task
    /// was not updated.
    pub(crate) fn leave_task<'w>(
        prepared: &mut Vec<Prepared>,
        at: usize,
        reported: impl IntoIterator<Item = &'w mut Warning>,
    ) {
        let task = prepared.remove(at);
        let untie = |warning: &mut Warning| {
            if warning.filed_in(&task.path) {
                warning.task = None;
                not_updated(warning);
            }
        };
        prepared
            .iter_mut()
            .flat_map(|item| &mut item.warnings)
            .for_each(untie);
        reported.into_iter().for_each(untie);
    }

    /// Whether `task`'s file still holds what the put read from it, with
    /// no edit that no commit holds.
    pub(crate) fn task_unmoved(&self, task: &Prepared) -> bool {
        let held = match self.read_task(&task.target.path) {
            Ok(Read::Committed(Working::Missing)) => None,
            Ok(
                Read::Committed(Working::Read(contents))
                | Read::Converted(Working::Read(contents), _),
            ) => Some(contents.blob),
            _ => return false,
        };
        match task.expect {
            Expect::Absent => held.is_none(),
            Expect::Blob(blob) => held == Some(blob),
            Expect::Any => false,
        }
    }
}

/// A task's working-tree file as [`Board::read_task`] reads it.
enum Read {
    /// What the file holds, which no edit outside a commit changed.
    Committed(Working),
    /// What the file holds, which differs from HEAD's blob only by git's
    /// line-ending and other conversions, and HEAD's bytes.
    Converted(Working, Vec<u8>),
    /// The file holds edits no commit holds.
    Uncommitted,
}

/// Ends `warning`'s message with what it says when its task holds edits no
/// commit holds and the put left it alone.
fn not_updated(warning: &mut Warning) {
    if let Some(task) = &warning.shown_task {
        let _ = write!(warning.message, "; the task {task} {NOT_UPDATED}");
    }
}

/// Why a put filed no task for a warning.
enum Unfiled {
    /// The task's file holds edits no commit holds, so the put leaves it
    /// as the person left it, and each warning says so.
    Uncommitted,
    /// Anything else: the warning names no task and says nothing more.
    Other,
}

/// What a warning adds after its task's path when the task holds edits no
/// commit holds.
const NOT_UPDATED: &str = "was not updated because it has uncommitted edits; commit or discard them, then run the put again";

/// Whether `text` is a task: Markdown whose frontmatter claims a
/// `tasks/task/` type.
fn is_task(text: &str) -> bool {
    let value = frontmatter(text.as_bytes()).ok().flatten();
    (value
        .as_ref()
        .and_then(|value| value.get("$type")?.as_str()))
    .is_some_and(|kind| kind.starts_with("tasks/task/"))
}

/// Where the task for `code` and `record_type` lives:
/// `/tasks/board-<area>-<reason>-<type>.md`, with `untyped` for a record
/// that claims no well-formed type. An unused `--var` and a `--bulk`
/// reason no trailer holds change nothing stored, so they file no task.
pub(crate) fn task_path(code: Code, record_type: Option<&RecordType>) -> Option<LogicalPath> {
    if matches!(code, Code::PutVarUnused | Code::PutBulkReason) {
        return None;
    }
    let code = code.as_str().replace("::", "-").replace('_', "-");
    let kind = record_type.map_or_else(
        || "untyped".to_owned(),
        |kind| kind.as_str().replace('/', "-"),
    );
    format!("/tasks/{code}-{kind}.md").parse().ok()
}

/// The task's text: a new task's, or `held` with its status set open and
/// one entry line added for each of `listed` whose path no entry outside a
/// code fence lists ([`appended`]). A task is append only: Board writes its
/// heading and its "To fix each" line once, when it creates the task, and
/// never changes a line that is already there, an entry's message
/// included. `None` when `listed` is empty or `held`'s frontmatter cannot
/// be set open by changing its `status` line alone.
fn task_text(held: Option<&str>, listed: &[(LogicalPath, &Warning)]) -> Option<String> {
    let (path, first) = listed.first()?;
    let Some(held) = held else {
        let mut text = render_frontmatter(&new_task(first), "");
        let _ = write!(text, "\n{LIST_START} `{}`.\n\n", first.code);
        text.push_str(&entries(listed, &BTreeSet::new(), "\n"));
        let mut fields = first.fields.clone();
        fields.path = None;
        let hint = if fields.faults.len() > 1 {
            several_faults(&code_span(&refused::listing(path)))
        } else {
            first.code.hint(&fields)
        };
        let _ = writeln!(text, "\n{LIST_FIX}{}. {LIST_CLOSE}", escaped(&hint));
        return Some(text);
    };
    let prose = frontmatter_prose(held)?;
    let block = &held[..held.len() - prose.len()];
    // A task with no line below its frontmatter takes its line ending from
    // the frontmatter.
    let lined = if prose.contains('\n') { prose } else { held };
    let newline = if lined.contains("\r\n") { "\r\n" } else { "\n" };
    let mut text = reopened(block)?;
    match appended(prose, listed, newline) {
        // The closing `---` line of a task with no body and no final line
        // ending gets one, so the entry goes on a line of its own.
        Some(added) if !text.ends_with('\n') => {
            text.push_str(newline);
            text.push_str(&added);
        }
        Some(added) => text.push_str(&added),
        None => text.push_str(prose),
    }
    Some(text)
}

/// The line that starts a new task's list of paths.
const LIST_START: &str = "Board wrote these records although they fail";

/// How the line that ends a new task's list starts.
const LIST_FIX: &str = "To fix each: ";

/// How the line that ends a new task's list ends.
const LIST_CLOSE: &str = "`board check <path>` says whether a record is clean; mark this task done once every record listed is.";

/// One entry line, `` - <path as a code span>: <message> ``, for each of
/// `listed` whose path's span is not in `held` or listed before it, each
/// ending with `newline`.
fn entries(listed: &[(LogicalPath, &Warning)], held: &BTreeSet<String>, newline: &str) -> String {
    let mut seen = BTreeSet::new();
    let mut text = String::new();
    for (path, warning) in listed {
        let span = code_span(path.as_str());
        if held.contains(&span) || !seen.insert(span.clone()) {
            continue;
        }
        let _ = write!(text, "- {span}: {}{newline}", escaped(&warning.listed));
    }
    text
}

/// `prose`, a task's text below its frontmatter, with an entry line for
/// each of `listed` that no entry outside a code fence lists by the same
/// span, each ending with `newline`, or `None` when every path is listed.
/// The lines go at the end of `prose`, or directly above the line that
/// opens a code fence `prose` leaves open at its end. Board never looks
/// for the list or its last entry, so every byte of `prose` stays in its
/// order. Fences are read without HTML or list items, so an HTML block or
/// element, or a list item's fence, left open at the end takes the lines
/// in (docs/architecture/writes/tasks.md lists each case).
fn appended(prose: &str, listed: &[(LogicalPath, &Warning)], newline: &str) -> Option<String> {
    let (lines, unclosed) = task_lines(prose);
    let held: BTreeSet<String> = (lines.iter())
        .filter(|line| !line.fenced)
        .filter_map(|line| Some(entry(line.text)?.0))
        .collect();
    let added = entries(listed, &held, newline);
    if added.is_empty() {
        return None;
    }
    let at = unclosed.unwrap_or(prose.len());
    let mut text = prose[..at].to_owned();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push_str(newline);
    }
    text.push_str(&added);
    text.push_str(&prose[at..]);
    Some(text)
}

/// A line of a task's prose: its text with no line ending, and whether it
/// opens, closes or lies inside a code fence.
struct TaskLine<'t> {
    text: &'t str,
    fenced: bool,
}

/// The lines of `prose`, each marked when it belongs to a fenced code
/// block: from a line of three or more backticks or tildes, indented by
/// at most three spaces, through the line that closes it with at least as
/// many of the same character, or to the end of `prose`; and where the
/// line that opens a fence `prose` leaves open starts.
fn task_lines(prose: &str) -> (Vec<TaskLine<'_>>, Option<usize>) {
    let mut lines = Vec::new();
    let mut open: Option<(char, usize, usize)> = None;
    let mut end = 0;
    for line in prose.split_inclusive('\n') {
        let start = end;
        end += line.len();
        let text = line.trim_end_matches('\n').trim_end_matches('\r');
        let fence = fence(text);
        let fenced = match (open, fence) {
            (Some((mark, length, _)), Some((closing, run, rest)))
                if closing == mark && run >= length && rest.trim().is_empty() =>
            {
                open = None;
                true
            }
            (Some(_), _) => true,
            (None, Some((mark, run, rest))) if mark == '~' || !rest.contains('`') => {
                open = Some((mark, run, start));
                true
            }
            (None, _) => false,
        };
        lines.push(TaskLine { text, fenced });
    }
    (lines, open.map(|(_, _, start)| start))
}

/// The fence `line` starts with, when it starts with one: its character,
/// how many of it, and the rest of the line.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let mark = rest
        .chars()
        .next()
        .filter(|mark| matches!(mark, '`' | '~'))?;
    let run = rest.len() - rest.trim_start_matches(mark).len();
    (run >= 3).then(|| (mark, run, &rest[run..]))
}

/// The entry `line` holds, `` - <path as a code span>: <message> ``: the
/// path's code span as written, and the message.
fn entry(line: &str) -> Option<(String, &str)> {
    let rest = line.strip_prefix("- ")?;
    let fence = rest.len() - rest.trim_start_matches('`').len();
    if fence == 0 {
        return None;
    }
    // The span closes at the next run of exactly as many backticks.
    let mut at = fence;
    loop {
        let start = at + rest[at..].find('`')?;
        let run = rest[start..].len() - rest[start..].trim_start_matches('`').len();
        at = start + run;
        if run == fence {
            break;
        }
    }
    let message = rest[at..].strip_prefix(": ")?;
    Some((rest[..at].to_owned(), message))
}

/// `path` as a Markdown code span that reads back as `path` whatever
/// characters it holds: fenced by one backtick more than its longest run
/// of them, and padded with a space on each side when it ends with one.
fn code_span(path: &str) -> String {
    let longest = (path.split(|char| char != '`').map(str::len).max()).unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    if path.starts_with('`') || path.ends_with('`') {
        format!("{fence} {path} {fence}")
    } else {
        format!("{fence}{path}{fence}")
    }
}

/// `head`, a task's frontmatter block from its first `---` line through
/// its closing line, with its status open. A task already open keeps every
/// byte; otherwise only its one top-level `status` line is replaced, or one
/// is added before the closing line when it has none, so comments and the
/// order of keys stay. `None` when that does not read back as the same
/// frontmatter with the status open, such as when the status is a block.
fn reopened(head: &str) -> Option<String> {
    let mut value = frontmatter(head.as_bytes()).ok().flatten()?;
    if value.get("status").and_then(Value::as_str) == Some("open") {
        return Some(head.to_owned());
    }
    let crlf = head.trim_start_matches('\u{feff}').starts_with("---\r\n");
    let newline = if crlf { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = head.split_inclusive('\n').collect();
    let end = lines.len().checked_sub(1)?;
    let status = format!("status: \"open\"{newline}");
    let found: Vec<usize> = (1..end).filter(|&at| keyed(lines[at], "status")).collect();
    match found.as_slice() {
        [] => lines.insert(end, &status),
        // A value continued on the lines below is not one line to replace.
        [at] if !lines[at + 1].starts_with([' ', '\t']) => lines[*at] = &status,
        _ => return None,
    }
    let text = lines.concat();
    value
        .as_object_mut()?
        .insert("status".to_owned(), json!("open"));
    (frontmatter(text.as_bytes()).ok().flatten() == Some(value)).then_some(text)
}

/// Whether `line` is the top-level line of `key`.
fn keyed(line: &str, key: &str) -> bool {
    let Some(rest) = line.strip_prefix(key) else {
        return false;
    };
    let rest = rest.trim_start_matches([' ', '\t']);
    rest.strip_prefix(':')
        .is_some_and(|value| value.is_empty() || value.starts_with(char::is_whitespace))
}

/// The frontmatter of a new task for `warning`.
fn new_task(warning: &Warning) -> Map<String, Value> {
    let title = match &warning.record_type {
        Some(record_type) => format!("Records of `{record_type}` fail `{}`", warning.code),
        None => format!("Records with no record type fail `{}`", warning.code),
    };
    let mut record = Map::new();
    record.insert("$type".to_owned(), json!(TASK_TYPE));
    record.insert("title".to_owned(), json!(title));
    record.insert("status".to_owned(), json!("open"));
    record
}
