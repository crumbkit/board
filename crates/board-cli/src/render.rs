//! Turning reports into what `board` prints, in crumbkit's formats: text
//! for people, or one JSON document whose `schema` is
//! `board/<command>-report/v2` (docs/architecture.md, Commands).

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

use board_model::{Code, Fields, Location, LogicalPath, Refusal, escaped};
use board_ops::MAX_LIMIT;
use board_ops::{
    Budget, CheckReport, Checked, Detail, EnableReport, Fallback, Finding, Listed, LsReport,
    MAX_FINDINGS, MountUpdateReport, QueryReport, source_name,
};
use board_tree::{Status, Synced};
use clap::error::{ContextKind, ContextValue, ErrorKind};
use crumbkit::commands::COMMANDS_LIST;
use crumbkit::help::{Effects, Goal, Group, Leaf};
use crumbkit::schemas::{SCHEMAS_LIST, SCHEMAS_SHOW};
use crumbkit::{Document, Listing, Prose};
use serde_json::{Map, Value, json};

use crate::report::Output;
use kit::{Flagged, Refused, Said, Whole};
pub(crate) use kit::{Note, warning_line};
pub(crate) use kit::{Printer, TOOL};

mod foreign;
mod get;
mod kit;
mod log;
mod page;
mod plugins;
mod put;
mod refs;
mod starlark;

pub(crate) use foreign::{foreign_add, foreign_list, foreign_seen};
pub(crate) use get::{GET_HELP, get};
pub(crate) use log::{LOG_HELP, log};
use page::Shown;
pub(crate) use plugins::{CALL_REPORT, call, plugin_find, plugin_list};
pub(crate) use put::{mount_add, put};
use put::{put_data, put_text};
pub(crate) use refs::{REFS_HELP, refs};
pub(crate) use starlark::{plugin_check, plugin_copy, plugin_run};

/// The leaf of each command, with the document it prints and its effects.
/// `call` may write and may reach other systems, as the capability it runs
/// decides, so it declares the most a capability can do.
pub(crate) const LEAVES: &[Leaf] = &[
    Leaf::new(&["init"])
        .document(INIT)
        .effects(ADDS.idempotent()),
    Leaf::new(&["check"]).document(CHECK).effects(READS),
    get::LEAF.effects(READS.open_world()),
    Leaf::new(&["ls"]).document(LS).effects(READS),
    log::LEAF.effects(READS),
    refs::LEAF.effects(READS),
    Leaf::new(&["put"])
        .document(PUT)
        .effects(CHANGES.open_world()),
    Leaf::new(&["rm"]).document(PUT).effects(CHANGES),
    Leaf::new(&["sync"])
        .document(SYNC)
        .effects(ADDS.open_world()),
    Leaf::new(&["mount", "add"]).document(PUT).effects(ADDS),
    (Leaf::new(&["mount", "update"]).document(MOUNT_UPDATE)).effects(CHANGES.idempotent()),
    (Leaf::new(&["repo", "add"]).document(REPO_ADD)).effects(ADDS.idempotent()),
    foreign::ADD_LEAF.effects(ADDS.idempotent()),
    foreign::LIST_LEAF.effects(READS),
    foreign::SEEN_LEAF.effects(CHANGES.all_or_none().idempotent()),
    plugins::LIST.effects(READS),
    plugins::FIND.effects(READS),
    (Leaf::new(&["plugin", "enable"]).document(ENABLE)).effects(ADDS.idempotent()),
    starlark::COPY.effects(ADDS),
    starlark::CHECK.effects(READS),
    starlark::RUN.effects(CHANGES),
    plugins::CALL.effects(CHANGES.open_world()),
    Leaf::new(&["query"]).document(QUERY).effects(READS),
    (Leaf::new(&["search"]).document(crate::run::SEARCH)).effects(READS),
    crate::skills::INSTALL.effects(CHANGES.idempotent()),
    crate::skills::LIST.effects(READS),
    Leaf::new(&["commands", "list"])
        .document(COMMANDS_LIST)
        .effects(READS),
    Leaf::new(&["schemas", "list"])
        .document(SCHEMAS_LIST)
        .effects(READS),
    Leaf::new(&["schemas", "show"])
        .document(SCHEMAS_SHOW)
        .effects(READS),
];

/// `board query -h`'s tables, budget and examples.
pub(crate) const QUERY_EXAMPLES: &str = "\
Tables and views:
  entries   one row per entry: source, path, logical, blob, size, kind, type,
            status, code, change, role, schema, id
  records   entries of kind record, with body, the record as JSON, and id
  refs, links, validations, blobs, trees, worktree, mounts, sources,
  state

Rows stop at 64 MiB of output, even with --all; --json then sets `truncated`
and `cut.code`, board::output::over_budget, and the text notes it. A first
row past 64 MiB is refused with that code.

Examples:
  board query \"SELECT logical, code FROM entries WHERE status = 'degraded'\"
  board query \"SELECT logical FROM records WHERE type = 'tasks/task/v3'\" --limit 20
  board query 'SELECT name, sql FROM sqlite_master'";

/// A command that changes nothing.
const READS: Effects = Effects::read_only();
/// A command that adds and overwrites nothing.
const ADDS: Effects = Effects::additive();
/// A command that may overwrite or remove what a board holds.
const CHANGES: Effects = Effects::destructive();

/// The root's commands under the goal each serves, in the order its help
/// lists them.
pub(crate) const GOALS: Group = Group::new(
    &[],
    &[
        Goal::new("These commands make and check a board", &["init", "check"]),
        Goal::new(
            "These commands read files and records",
            &["get", "ls", "log", "refs", "search", "query"],
        ),
        Goal::new(
            "These commands write files, records and types",
            &["put", "rm"],
        ),
        Goal::new(
            "These commands follow remotes and mounts",
            &["sync", "mount", "repo", "foreign"],
        ),
        Goal::new(
            "These commands find and run plugins and install skills",
            &["plugin", "call", "skills"],
        ),
        Goal::new(
            "These commands describe Board's commands and documents",
            &["commands", "schemas"],
        ),
    ],
);

/// The bytes of stdout one run prints before crumbkit cuts a listing or
/// leaves the remaining paths of `get` or `refs` out.
pub(crate) const BUDGET: usize = 64 << 20;

/// A command whose answer is a few lines of text, and a `data` object.
pub(crate) type Answer = Prose<Said, Refused>;

const fn prose(name: &'static str, description: &'static str) -> Document<Answer> {
    Document::new("board", name, 2, description)
}

pub(crate) const INIT: Document<Answer> = prose(
    "init-report",
    "Where the board is, and whether init made it.",
);
/// The put report is at version 3: each write's `degraded` gave way to a
/// `warnings` list.
const PUT: Document<Answer> = Document::new(
    "board",
    "put-report",
    3,
    "What each write wrote or removed, the warnings it carries, and its commit.",
);
const ENABLE: Document<Answer> = prose("plugin-enable-report", "What enabling a plugin wrote.");
const MOUNT_UPDATE: Document<Answer> =
    prose("mount-update-report", "Where a mount moved from and to.");
const REPO_ADD: Document<Answer> = prose(
    "repo-add-report",
    "The repository record's path and remote, whether it was written, and its commit.",
);
/// The sync report is at version 3: `replayed` gave way to `merged`,
/// `conflicts`, `pins` and `failing`. Nothing reads version 2.
const SYNC: Document<Answer> = Document::new(
    "board",
    "sync-report",
    3,
    "What a sync fetched, merged and pushed, and where HEAD moved.",
);

/// `value` as prose that prints `text`.
pub(crate) fn said(value: Value, text: String) -> Answer {
    Prose::new(Said::new(value, text))
}

/// `check`: a line or an object per degraded entry, then per plugin
/// finding, or with `healthy` per entry too, problems first, so a limited
/// listing never hides one behind healthy entries. The summary counts the
/// entries checked, the degraded ones and how many sit under each top-level
/// folder, the findings and the plugins whose check failed. Each degraded entry and each finding reports a problem,
/// so the run exits 1.
pub(crate) fn check(
    printer: Printer,
    report: &CheckReport,
    healthy: bool,
    page: &crate::run::Page,
) -> Output {
    let mut entries: Vec<&Checked> = (report.entries.iter())
        .filter(|entry| healthy || entry.status != Status::Ok)
        .collect();
    entries.sort_by_key(|entry| entry.status == Status::Ok);
    let degraded = entries.iter().filter(|entry| entry.status != Status::Ok);
    let degraded = degraded.count();
    let (problems, fine) = entries.split_at(degraded);
    // Only the rows shown get a hint line (STANDARDS.md 23).
    let shown = page.limit().unwrap_or(usize::MAX);
    let mut hints = Vec::new();
    let mut rows = Vec::with_capacity(entries.len() + report.findings.len());
    for entry in problems {
        rows.push(checked_row(entry, rows.len() < shown, &mut hints));
    }
    for finding in &report.findings {
        rows.push(finding_row(finding, rows.len() < shown, &mut hints));
    }
    for entry in fine {
        rows.push(checked_row(entry, rows.len() < shown, &mut hints));
    }
    let listing = page.first_of(rows).described("entries");
    let checked = report.entries.len();
    let findings = report.findings.len();
    let folders = degraded_folders(&report.entries);
    let mut value = json!({
        "checked": checked,
        "degraded": degraded,
        "findings": findings,
        "plugins_failed": report.plugins_failed(),
    });
    if !folders.is_empty() {
        value["folders"] = json!(folders.iter().cloned().collect::<BTreeMap<_, _>>());
    }
    let mut text = format!(
        "{checked} {} checked, {degraded} degraded",
        if checked == 1 { "entry" } else { "entries" }
    );
    // Text names the folders only when the page leaves degraded entries out;
    // otherwise every entry printed already shows its folder.
    if degraded > shown {
        let counts: Vec<String> = (folders.iter())
            .map(|(folder, count)| format!("{folder} {count}"))
            .collect();
        let _ = write!(text, " ({})", counts.join(", "));
    }
    if findings > 0 {
        let _ = write!(
            text,
            ", {findings} {}",
            if findings == 1 { "finding" } else { "findings" }
        );
    }
    let summary = Said::new(value, text);
    let listing = listing.summary(summary);
    let dropped = (report.dropped.iter()).map(|(plugin, dropped)| {
        Note::Always(format!(
            "note: the {plugin} plugin's check returned {dropped} more findings after the first {MAX_FINDINGS}, and board check does not list them"
        ))
    });
    let mut notes = notes(report.memory, hints);
    notes.extend(dropped);
    notes.extend(report.warnings.iter().map(|text| Note::warning(text)));
    printer.noted(CHECK, listing, notes)
}

/// The count of degraded entries under each top-level folder, as `/folder`,
/// with `/` for entries at the root, largest first and then by name.
fn degraded_folders(entries: &[Checked]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries.iter().filter(|entry| entry.status != Status::Ok) {
        let path = entry
            .logical
            .as_ref()
            .map_or_else(|| format!("/{}", entry.path), ToString::to_string);
        let folder = match path.trim_start_matches('/').split_once('/') {
            Some((first, _)) => format!("/{first}"),
            None => "/".to_owned(),
        };
        *counts.entry(folder).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts
}

/// A checked entry's row, its hint added to `hints` when it is `shown`.
/// Past the page, a row is only counted as a problem or not.
fn checked_row(entry: &Checked, shown: bool, hints: &mut Vec<String>) -> Flagged {
    if !shown {
        return Flagged(Whole::new(match entry.status {
            Status::Degraded(code) => json!({"code": code.as_str()}),
            Status::Ok => Value::Null,
        }));
    }
    let path = named(&entry.path, entry.logical.as_ref(), entry.status);
    let why = entry.detail.as_ref().map_or_default(detail_text);
    let line = format!("{} {path}{why}", Health(entry.status));
    let mut value = json!({
        "source": source_name(&entry.source),
        "path": entry.path,
        "logical": entry.logical.as_ref().map(ToString::to_string),
        "kind": entry.kind.as_str(),
    });
    status_fields(&mut value, entry.status);
    if let (Some(detail), Some(object)) = (&entry.detail, value.as_object_mut()) {
        object.extend(detail_fields(detail));
        if let Some(schema) = &entry.schema {
            object.insert("schema".to_owned(), json!(schema));
        }
    }
    if let (Some(hint), Some(object)) = (entry.hint(), value.as_object_mut()) {
        hints.push(format!("hint: {path}: {hint}"));
        object.insert("hint".to_owned(), json!(hint));
    }
    Flagged(Whole::lined(value, line))
}

/// A plugin finding's row, as `finding <code> <path> <says>`, its hint
/// added to `hints` when it is `shown`. What a plugin wrote is escaped, so
/// it cannot hide or reorder what the line says.
fn finding_row(finding: &Finding, shown: bool, hints: &mut Vec<String>) -> Flagged {
    if !shown {
        return Flagged(Whole::new(json!({"code": finding.code})));
    }
    let (code, path) = (escaped(&finding.code), escaped(&finding.path));
    let line = format!("finding {code} {path} {}", escaped(&finding.says));
    if let Some(hint) = &finding.hint {
        hints.push(format!("hint: {path}: {}", escaped(hint)));
    }
    let value = json!({
        "kind": "finding",
        "plugin": finding.plugin,
        "code": finding.code,
        "path": finding.path,
        "says": finding.says,
        "hint": finding.hint,
    });
    Flagged(Whole::lined(value, line))
}

/// `check`'s document: each degraded entry and each plugin finding, or
/// with `--healthy` each entry too, with the counts of entries checked and
/// degraded, the degraded ones under each top-level folder, findings and
/// failed plugin checks under `summary`. Version 3 added the findings.
const CHECK: Document<Listing<Flagged, Said>> = Document::new(
    "board",
    "check-report",
    3,
    "The degraded entries and plugin findings, with every healthy entry too when --healthy is given, and their counts.",
)
.when_empty("no entry is degraded");

/// `plugin enable`: what it wrote, as `put` says it, or that nothing was
/// needed, with a note for each schema it replaced, removed or kept.
pub(crate) fn plugin_enable(printer: Printer, report: &EnableReport) -> Output {
    let name = report.name.as_str();
    let text = if report.put.writes.is_empty() && report.removed.is_empty() {
        format!("{name} is already enabled\n")
    } else {
        format!("{}enabled {name}\n", put_text(&report.put))
    };
    let mut value = json!(put_data(&report.put));
    value["plugin"] = json!(name);
    value["replaced"] = json!(report.replaced);
    value["removed"] = json!(report.removed);
    value["kept"] = (report.kept.iter())
        .map(|kept| json!({"schema": kept.schema, "type": kept.record_type, "records": kept.records}))
        .collect();
    let notes = (report.replaced.iter()).map(|path| {
        format!(
            "note: replaced {path} with the schema the {name} plugin ships; records its old copy admitted may now be degraded, and `board check` lists them"
        )
    });
    let removed = (report.removed.iter())
        .map(|path| format!("note: removed {path}, which the {name} plugin no longer ships"));
    let kept = report.kept.iter().map(|kept| {
        format!(
            "note: kept {}, which the {name} plugin no longer ships, for the {} record(s) of type {}; migrate them with the plugin's migrate capability if it has one, or move them by hand, and the next enable removes it",
            kept.schema, kept.records, kept.record_type
        )
    });
    let notes = notes.chain(removed).chain(kept).map(Note::Always);
    printer.noted(ENABLE, said(value, text), notes.collect())
}

/// Why an entry fails, to follow its path, with a count of the other
/// failures.
fn detail_text(detail: &Detail) -> String {
    let mut text = format!(" {}", detail.reason);
    if detail.failures > 1 {
        let _ = write!(text, " (and {} more)", detail.failures - 1);
    }
    text
}

/// `pointer`, `reason` and `failures`, for a JSON report.
fn detail_fields(detail: &Detail) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("pointer".to_owned(), json!(detail.pointer));
    fields.insert("reason".to_owned(), json!(detail.reason));
    fields.insert("failures".to_owned(), json!(detail.failures));
    fields
}

/// The budget for a query's rows as crumbkit prints them: each row a
/// compact JSON array, its brackets and the comma or line feed after it,
/// and each value with the comma after it. crumbkit cuts the rows exactly;
/// this only stops the index fetching rows that cannot print.
pub(crate) fn rows_budget(bytes: usize) -> Budget {
    Budget {
        bytes,
        row: 3,
        value: |value| serde_json::to_string(value).map_or(0, |text| text.len()) + 1,
    }
}

/// `query`'s rows: as text, the columns, then one JSON array per row.
pub(crate) fn query(printer: Printer, report: &QueryReport) -> Output {
    let rows: Vec<Whole> = report
        .rows
        .iter()
        .map(|row| Whole::new(json!(row)))
        .collect();
    let listing = Listing::uncounted(rows, report.truncated)
        .bounded(MAX_LIMIT)
        .described("rows");
    let columns = json!(report.columns);
    let mut summary = json!({"columns": columns});
    // Glue: crumbkit cannot tell a cut at the budget, which the index made,
    // from one at the limit, so Board names the budget's code itself.
    let over = Code::OutputOverBudget;
    let mut lines = Vec::new();
    if report.over_budget {
        summary["code"] = json!(over.as_str());
        let hint = over.hint(&Fields::default());
        lines.push(format!(
            "note: the next row would take the output past its budget ({over}); {hint}"
        ));
    }
    let listing = listing.summary(Said::new(summary, columns.to_string()));
    printer.noted(QUERY, listing, notes(report.memory, lines))
}

/// `query`'s document: the rows, with the columns under `summary`.
const QUERY: Document<Listing<Whole, Said>> =
    Document::new("board", "query-report", 2, "The rows a query returned.");

/// The notes for a reader beside a listing: that the index was in memory,
/// then each of `notes`, which say only what the document holds.
fn notes(memory: Option<Fallback>, notes: Vec<String>) -> Vec<Note> {
    let memory = memory.map(|fallback| Note::Always(memory_note(fallback)));
    (memory.into_iter())
        .chain(notes.into_iter().map(Note::Text))
        .collect()
}

/// The note that the index was in memory for this run, and why.
pub(crate) fn memory_note(fallback: Fallback) -> String {
    let why = match fallback {
        Fallback::NoCache => "there is no cache directory",
        Fallback::Busy => "another process held it past the wait",
        Fallback::Unusable => "it could not be used, even rebuilt",
    };
    format!("note: the index is in memory for this run: {why}")
}

/// `init`: as text, what was written, and on stderr what to run next.
pub(crate) fn ls(printer: Printer, report: &LsReport, page: &crate::run::Page) -> Output {
    let rows = report.listed.iter().map(|listed| match listed {
        Listed::Directory {
            name,
            logical: Some(logical),
        } => Whole::lined(
            json!({"name": name, "logical": logical.to_string(), "kind": "directory"}),
            format!("directory {logical}/"),
        ),
        Listed::Directory {
            name,
            logical: None,
        } => {
            let status = Status::Degraded(board_model::Code::PathMalformed);
            let mut value = json!({"name": name, "logical": null, "kind": "directory"});
            status_fields(&mut value, status);
            let line = format!(
                "directory {} {}/",
                Health(status),
                board_model::escaped(name)
            );
            Whole::lined(value, line)
        }
        Listed::Entry {
            name,
            logical,
            kind,
            status,
        } => {
            let mut value = json!({
                "name": name,
                "logical": logical.as_ref().map(ToString::to_string),
                "kind": kind.as_str(),
            });
            status_fields(&mut value, *status);
            let shown = logical
                .as_ref()
                .map_or_else(|| board_model::escaped(name), ToString::to_string);
            let line = format!("{} {} {shown}", kind.as_str(), Health(*status));
            Whole::lined(value, line)
        }
    });
    let display = report.display.to_string();
    let at = location(&report.location, &display);
    let summary = Said::new(json!({"location": at}), format!("{display}:"));
    let listing = page.first_of(rows.collect()).described("entries");
    let listing = listing.summary(summary);
    printer.noted(LS, listing, notes(report.memory, Vec::new()))
}

/// `ls`'s document: the entries, with the directory's `location` under
/// `summary`.
const LS: Document<Listing<Whole, Said>> =
    Document::new("board", "ls-report", 2, "The entries of one directory.")
        .when_empty("the directory is empty");

/// `mount update`: as text, what the mount moved from and to, or that it
/// was already there.
pub(crate) fn mount_update(printer: Printer, report: &MountUpdateReport) -> Output {
    let text = if report.wrote {
        format!("updated {} {} -> {}\n", report.path, report.old, report.new)
    } else {
        format!("{} is at {} already\n", report.path, report.new)
    };
    let value = json!({
        "path": report.path.to_string(),
        "old": report.old.to_string(),
        "new": report.new.to_string(),
        "wrote": report.wrote,
    });
    printer.print(MOUNT_UPDATE, Ok(said(value, text)))
}

/// `repo add`: the record's path, and whether it was written or was there
/// already.
pub(crate) fn repo_add(printer: Printer, added: &board_ops::repo::RepoAdded) -> Output {
    use board_ops::repo::RepoAdded;
    let remote = added.remote();
    let (wrote, commit) = match added {
        RepoAdded::Wrote { report, .. } => (true, report.commit),
        RepoAdded::Unchanged { .. } => (false, None),
    };
    let mut text = if wrote {
        format!("wrote {}\n", remote.path())
    } else {
        format!("unchanged {}: the record is there already\n", remote.path())
    };
    if let Some(commit) = commit {
        let _ = writeln!(text, "commit {commit}");
    }
    let value = json!({
        "path": remote.path().to_string(),
        "remote": remote.as_str(),
        "wrote": wrote,
        "commit": commit.map(|commit| commit.to_string()),
    });
    printer.print(REPO_ADD, Ok(said(value, text)))
}

/// `sync`: as text, a line for the fetch, the merge, each conflict and pin, the push
/// where HEAD moved and each file kept as edited, with its hint on stderr.
pub(crate) fn sync(printer: Printer, report: &Synced) -> Output {
    let upstream = &report.upstream;
    let mut text = format!(
        "fetched {}/{} {}\n",
        upstream.remote, upstream.branch, report.fetched
    );
    if report.merged {
        let _ = writeln!(text, "merged into {}", report.new);
    }
    for conflict in &report.conflicts {
        let _ = writeln!(
            text,
            "conflict in {} ({}): the {} version is kept, both are in history, see {}",
            conflict.path,
            conflict.kind.as_str(),
            conflict.kept.as_str(),
            conflict.record
        );
    }
    for pin in &report.pins {
        let _ = writeln!(
            text,
            "pin {} moved by both sides: kept the {} one ({})",
            pin.path,
            pin.taken.as_str(),
            pin.basis.as_str()
        );
    }
    for path in &report.failing {
        let _ = writeln!(text, "{path} fails the remote's schema");
    }
    if report.pushed {
        let after = match report.attempts {
            1 => String::new(),
            attempts => format!(" after {attempts} attempts"),
        };
        let _ = writeln!(text, "pushed {}{after}", report.new);
    }
    let _ = match report.old {
        Some(old) if old != report.new => writeln!(text, "moved HEAD {old} -> {}", report.new),
        Some(_) => writeln!(text, "HEAD is at {} already", report.new),
        None => writeln!(text, "checked out {}", report.new),
    };
    let (mut kept, mut hints) = (Vec::new(), Vec::new());
    for fields in &report.kept {
        let (code, hint) = (Code::SyncKept, Code::SyncKept.hint(fields));
        let path = fields.path.as_ref().map(ToString::to_string);
        let path = path.unwrap_or_default();
        let _ = writeln!(
            text,
            "kept {path} as edited, without the remote's change: {code}"
        );
        hints.push(Note::Text(format!("hint: {path}: {hint}")));
        kept.push(json!({"path": path, "code": code.as_str(), "hint": hint}));
    }
    let conflicts: Vec<Value> = (report.conflicts.iter())
        .map(|conflict| {
            json!({
                "path": conflict.path,
                "kind": conflict.kind.as_str(),
                "kept": conflict.kept.as_str(),
                "record": conflict.record,
            })
        })
        .collect();
    let pins: Vec<Value> = (report.pins.iter())
        .map(|pin| {
            json!({
                "path": pin.path,
                "local": pin.local.to_string(),
                "remote": pin.remote.to_string(),
                "taken": pin.taken.as_str(),
                "basis": pin.basis.as_str(),
            })
        })
        .collect();
    let value = json!({
        "remote": upstream.remote,
        "branch": upstream.branch,
        "fetched": report.fetched.to_string(),
        "old": report.old.map(|old| old.to_string()),
        "new": report.new.to_string(),
        "merged": report.merged,
        "conflicts": conflicts,
        "pins": pins,
        "failing": report.failing,
        "pushed": report.pushed,
        "attempts": report.attempts,
        "kept": kept,
    });
    printer.noted(SYNC, said(value, text), hints)
}

/// A refusal of a run that has no answer of its own to print.
pub(crate) fn refused(printer: Printer, refusal: Refusal) -> Output {
    printer.print(INIT, Err(refusal))
}

/// `location` as every report prints it, shown as `display`.
fn location(location: &Location, display: &str) -> board_types::Location {
    let pointer = |pointer: &Location| board_types::Pointer {
        follow: pointer.follow.clone(),
        path: pointer.path.clone(),
        repository: pointer.board.repository.to_string_lossy().into_owned(),
        source: source_name(&pointer.board.source),
    };
    board_types::Location {
        display: display.to_owned(),
        path: location.path.clone(),
        pointers: location.pointers.iter().map(pointer).collect(),
        repository: location.board.repository.to_string_lossy().into_owned(),
        source: source_name(&location.board.source),
    }
}

/// How a text listing names an entry: by the logical path every command
/// takes, or by its file, escaped, when it has none or shares it with
/// another file.
fn named(path: &str, logical: Option<&LogicalPath>, status: Status) -> String {
    match logical {
        Some(logical) if status != Status::Degraded(board_model::Code::PathShadowed) => {
            logical.to_string()
        }
        _ => board_model::escaped(path),
    }
}

/// Whether an entry, a reference's target or a plugin is healthy. Text reads
/// `ok`, or `degraded` and the code of the problem. JSON reads `ok` or
/// `degraded`, and the row holds the code in its own `code` field.
struct Health(Status);

impl fmt::Display for Health {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Status::Ok => f.write_str("ok"),
            Status::Degraded(code) => write!(f, "degraded {code}"),
        }
    }
}

impl crumbkit::Shown for Health {
    fn json<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self.0 {
            Status::Ok => "ok",
            Status::Degraded(_) => "degraded",
        })
    }
}

crumbkit::shown!(Health);

/// Adds a JSON row's `status`, and its `code` when it is degraded.
fn status_fields(value: &mut Value, status: Status) {
    value["status"] = json!(Health(status));
    if let Status::Degraded(code) = status {
        value["code"] = json!(code.as_str());
    }
}

/// Board's wording of crumbkit's refusal of a command line given more than
/// `MAX_LIMIT` paths, which says to split them; `None` for any other refusal.
pub(crate) fn too_many_paths(unparsed: &crumbkit::Refused) -> Option<Output> {
    let error = unparsed.error()?;
    let (Some(ContextValue::String(argument)), Some(ContextValue::String(value))) = (
        error.get(ContextKind::InvalidArg),
        error.get(ContextKind::InvalidValue),
    ) else {
        return None;
    };
    if error.kind() != ErrorKind::TooManyValues {
        return None;
    }
    let message = format!(
        "{} was given more than {MAX_LIMIT} paths, and one run answers at most {MAX_LIMIT}",
        unparsed.path().join(" ")
    );
    let hint = format!("split the paths over several runs of at most {MAX_LIMIT} each");
    let mut refusal = Refusal::new(Code::CliUsage, &message, &Fields::default()).with_hint(hint);
    let name = argument.split(' ').next().unwrap_or(argument);
    refusal.fields.insert("argument".to_owned(), name.into());
    refusal
        .fields
        .insert("value".to_owned(), value.as_str().into());
    let printer = Printer {
        view: unparsed.run().clone(),
    };
    Some(refused(printer, refusal))
}

/// The built-in command that a word other tools use for it names: `board
/// read` is a guess at `get`. A built-in command has no aliases, so the
/// word is refused, and the refusal says which command it meant.
const GUESSED: [(&str, &str); 7] = [
    ("read", "get"),
    ("cat", "get"),
    ("show", "get"),
    ("list", "ls"),
    ("write", "put"),
    ("delete", "rm"),
    ("remove", "rm"),
];

/// Board's refusal of a first word that is a guess at a built-in command,
/// which says which command it guessed; `None` for any other refusal.
pub(crate) fn guessed(unparsed: &crumbkit::Refused) -> Option<Output> {
    let error = unparsed.error()?;
    if error.kind() != ErrorKind::InvalidSubcommand {
        return None;
    }
    let Some(ContextValue::String(word)) = error.get(ContextKind::InvalidSubcommand) else {
        return None;
    };
    let (_, meant) = GUESSED.iter().find(|(guess, _)| guess == word)?;
    let message = format!("unrecognized subcommand '{word}'; did you mean `{meant}`?");
    let hint = format!("run `board {meant} -h` for how it is used");
    let mut refusal = Refusal::new(Code::CliUsage, &message, &Fields::default()).with_hint(hint);
    refusal
        .fields
        .insert("subcommand".to_owned(), word.as_str().into());
    let printer = Printer {
        view: unparsed.run().clone(),
    };
    Some(refused(printer, refusal))
}
