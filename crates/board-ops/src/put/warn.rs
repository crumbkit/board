//! Writes that warn: a record or file Board writes although a check fails,
//! and the task each such write files in the board it writes
//! (docs/architecture/writes.md, Warnings).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use board_model::{
    Code, Fields, LogicalPath, RecordType, frontmatter, frontmatter_prose, render_frontmatter,
};
use board_tree::{Lock, Resolver, Working};
use serde_json::{Map, Value, json};

use super::{Expect, Prepared, PutError, Refused, Schemas, credential};
use crate::board::Board;
use crate::put::Bulk;
use crate::verdict::{Fault, SchemaFound};

/// The type of the task a warned write files.
pub const TASK_TYPE: &str = "tasks/task/v3";

/// The most paths a filed task lists; it counts the rest.
pub const MAX_TASK_PATHS: usize = 50;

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
    /// The task the write filed or extended, or `None` when the board holds
    /// no schema for [`TASK_TYPE`].
    pub task: Option<LogicalPath>,
}

impl Refused {
    /// Whether Board writes the record and warns, rather than refusing it:
    /// a record of a user's type that fails its schema or has no usable
    /// one, a record with no `$type` or one that is not a type name, and a
    /// plugin manifest or repository record that does not read. Every
    /// other refusal, a record of Board's own types, and a record whose
    /// `$type` a command-line put's drops removed keep their refusal.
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
                Fault::Schema(_) => false,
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
                format!("the record for {path}{}", super::refused::stated(refused))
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
        self.strict = true;
    }

    /// Marks every commit this board makes from now on as a bulk one, with
    /// the trailer `Board-Bulk: <reason>`. A reason no trailer can hold is
    /// left off, and each commit's first write carries a warning
    /// for it, unless the put is strict or the board's `refuse` list names
    /// `board::put::bulk_reason` with no paths, which refuses it.
    pub fn mark_bulk_reason(&mut self, reason: &str) -> Result<(), PutError> {
        match Bulk::new(reason) {
            Ok(bulk) => self.mark_bulk(bulk),
            Err(error) => {
                // The reason is left off the commit, so no scan reads it:
                // the warning, and a strict refusal, show a credential in it
                // as `*`, as a refusal does.
                let mut warning =
                    (self.warned(error, "", None)).map_err(|error| self.echoless(error))?;
                let shown = self.echoless(PutError::BulkReason {
                    reason: reason.to_owned(),
                });
                (warning.message, warning.fields) = (shown.to_string(), shown.fields());
                warning.refusal.clone_from(&warning.message);
                self.bulk_warning = Some(warning);
            }
        }
        Ok(())
    }

    /// `error`, a refusal of a write that lands at the physical `file`, as
    /// a warning, when its class warns and neither a strict put, the
    /// board's `refuse` list nor a `file` under `.board/` keeps it a
    /// refusal; otherwise `error`. The
    /// warning shows each span gitleaks finds a credential in as `*`, as
    /// the refusal would (`Board::echoless`), so neither its message, its
    /// fields nor the task it files echoes one.
    pub(crate) fn warned(
        &self,
        error: PutError,
        file: &str,
        record_type: Option<RecordType>,
    ) -> Result<Warning, PutError> {
        // Under `.board/`, a refusal keeps refusing, as it did before
        // warnings: a schema, a plugin's manifest or the configuration that
        // does not read would turn off checks or keep the board shut.
        let own = file == ".board" || file.starts_with(".board/");
        if !error.warns() || own || self.strict || self.config().refuses(error.code(), file) {
            return Err(error);
        }
        let mut warning = Warning {
            code: error.code(),
            message: error.warning_text(),
            refusal: error.to_string(),
            fields: error.fields(),
            record_type,
            task: None,
        };
        self.redacting(&mut |each| {
            each(&mut warning.message);
            each(&mut warning.refusal);
            credential::field_texts(&mut warning.fields, each);
        });
        Ok(warning)
    }

    /// `prepared`, with a task for each code and record type its warnings
    /// name, filed or extended in this board, when the board holds the
    /// schema of [`TASK_TYPE`]. A task the put cannot place, or that the
    /// put already writes, is left out, and its warnings name no task.
    pub(crate) fn file_tasks<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        mut prepared: Vec<Prepared>,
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
            let Some(task) = self.task(lock, view, schemas, &path, &listed) else {
                continue;
            };
            if (prepared.iter()).any(|other| other.target.path == task.target.path) {
                continue;
            }
            for (at, each) in warned {
                prepared[at].warnings[each].task = Some(path.clone());
            }
            prepared.push(task);
        }
        prepared
    }

    /// The task at `path` with each of `listed` added, ready to write, or
    /// `None` when it cannot be read or placed, a file there is not a
    /// task, or it would itself warn.
    fn task<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        path: &LogicalPath,
        listed: &[(LogicalPath, &Warning)],
    ) -> Option<Prepared> {
        let target = view.file_target(path).ok()?;
        let (held, expect) = match self.repository().read_working(&target.path).ok()? {
            Working::Missing => (None, Expect::Absent),
            Working::Read(contents) => (
                Some(String::from_utf8(contents.bytes).ok()?),
                Expect::Blob(contents.blob),
            ),
            Working::TooLarge => return None,
        };
        // A file there that is not a task, such as a person's notes, is
        // left as it is, and the warning names no task.
        if held.as_deref().is_some_and(|text| !is_task(text)) {
            return None;
        }
        let text = task_text(held.as_deref(), listed)?;
        let task = (self.prepare_file(lock, view, schemas, path, expect, text.as_bytes())).ok()?;
        task.warnings.is_empty().then_some(task)
    }
}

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
/// that claims no well-formed type.
pub(crate) fn task_path(code: Code, record_type: Option<&RecordType>) -> Option<LogicalPath> {
    let code = code.as_str().replace("::", "-").replace('_', "-");
    let kind = record_type.map_or_else(
        || "untyped".to_owned(),
        |kind| kind.as_str().replace('/', "-"),
    );
    format!("/tasks/{code}-{kind}.md").parse().ok()
}

/// The task's text: `held`'s frontmatter, open again, or a new task's,
/// and its list of paths with each of `listed` added or brought up to
/// date, up to [`MAX_TASK_PATHS`], then a count of the rest. `None` when
/// `listed` is empty.
fn task_text(held: Option<&str>, listed: &[(LogicalPath, &Warning)]) -> Option<String> {
    let (_, first) = listed.first()?;
    let mut record = held
        .and_then(|text| frontmatter(text.as_bytes()).ok().flatten())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_else(|| new_task(first));
    record.insert("status".to_owned(), json!("open"));
    let held_prose = held.and_then(frontmatter_prose).unwrap_or_default();
    let (before, list, after) = list_in(held_prose);
    let (mut entries, mut more) = entries_in(list);
    for (path, warning) in listed {
        let path = path.to_string();
        let message = warning.message.replace('\n', " ");
        if let Some(entry) = entries.iter_mut().find(|(listed, _)| *listed == path) {
            entry.1 = message;
        } else if entries.len() < MAX_TASK_PATHS {
            entries.push((path, message));
        } else {
            more += 1;
        }
    }
    let mut prose = before.to_owned();
    let _ = write!(prose, "\n{LIST_START} `{}`.\n\n", first.code);
    for (path, message) in &entries {
        let _ = writeln!(prose, "- `{path}`: {message}");
    }
    if more > 0 {
        let _ = write!(prose, "\nand {more} more.\n");
    }
    let _ = write!(
        prose,
        "\nTo fix each: {}. `board check <path>` says whether a record is clean; mark this task done once every record listed is.\n",
        first.code.hint(&Fields {
            path: None,
            ..first.fields.clone()
        })
    );
    prose.push_str(after);
    Some(render_frontmatter(&record, &prose))
}

/// The line that starts a task's list of paths.
const LIST_START: &str = "Board wrote these records although they fail";

/// The line that ends a task's list, after which a person's text follows.
const LIST_END: &str = "\nTo fix each: ";

/// `prose` split into what comes before its list of paths, the list from
/// its first line through its "To fix each" line, and what comes after,
/// so a warned write rewrites only the list. Prose with no list is all
/// before it.
fn list_in(prose: &str) -> (&str, &str, &str) {
    let Some(start) = prose.find(&format!("\n{LIST_START}")) else {
        return (prose, "", "");
    };
    let end = (prose[start..].find(LIST_END))
        .and_then(|at| {
            let line = start + at + LIST_END.len();
            prose[line..].find('\n').map(|eol| line + eol + 1)
        })
        .unwrap_or(prose.len());
    (&prose[..start], &prose[start..end], &prose[end..])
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

/// The paths a task's `prose` lists, each with its message, and the count
/// of the rest.
fn entries_in(prose: &str) -> (Vec<(String, String)>, usize) {
    let mut entries = Vec::new();
    let mut more = 0;
    for line in prose.lines() {
        if let Some(rest) = line.strip_prefix("- `")
            && let Some((path, message)) = rest.split_once("`: ")
        {
            entries.push((path.to_owned(), message.to_owned()));
        } else if let Some(count) = (line.strip_prefix("and "))
            .and_then(|rest| rest.strip_suffix(" more."))
            .and_then(|count| count.parse().ok())
        {
            more = count;
        }
    }
    (entries, more)
}
