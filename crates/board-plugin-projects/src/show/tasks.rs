//! The `tasks` section of `show`: each root task's tree, read through
//! `tasks.tree`, as rows in tree order with each one's depth, who holds
//! each task, its due day and the first line of its body. `list` and each
//! child of `show` count the same rows.

use std::collections::BTreeSet;

use board_model::LogicalPath;
use board_ops::Host;
use board_plugin::shape::{Actor, BoardPath, Date, Prose, SUMMARY_WORDS, Summary};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

/// A task in one of the project's trees. `through` is what `tasks.tree`
/// reads of the far task a stand-in names, and null for any other task.
/// `claimed_by` is the task's `owner`, `due` its due day and `summary` the
/// first line of its body that is not blank, cut to 25 words; a stand-in
/// gives its own.
/// A root that cannot be read is a row with its path and the code of why,
/// and nulls elsewhere. Its paths are logical paths in this board, typed
/// as paths rather than references because a section's schema is a choice
/// of shapes, under which Board looks for no reference.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct TaskRow {
    #[schemars(with = "BoardPath")]
    path: String,
    #[schemars(with = "Option<Prose>")]
    title: Option<String>,
    status: Option<String>,
    depth: usize,
    #[schemars(with = "Option<BoardPath>")]
    parent: Option<String>,
    through: Value,
    code: Option<String>,
    claimed_by: Option<Actor>,
    #[schemars(with = "Option<Date>")]
    due: Option<String>,
    #[schemars(with = "Option<Summary>")]
    summary: Option<String>,
}

impl TaskRow {
    /// Whether the task is still to do: read, and neither done nor dropped.
    pub(crate) fn open(&self) -> bool {
        (self.status.as_deref()).is_some_and(|status| !["done", "dropped"].contains(&status))
    }

    pub(crate) fn done(&self) -> bool {
        self.status.as_deref() == Some("done")
    }
}

/// How many of `rows` are open and how many done.
pub(crate) fn tally(rows: &[TaskRow]) -> (usize, usize) {
    let open = rows.iter().filter(|row| row.open()).count();
    let done = rows.iter().filter(|row| row.done()).count();
    (open, done)
}

/// The roots a project lists, as logical paths with no broken reference
/// known, as `list` and a child's counts pass them to [`trees`].
pub(crate) fn listed_roots(held: &crate::read::Held) -> Vec<(String, Option<String>)> {
    (held.record.tasks.iter())
        .map(|stored| (held.logical(stored), None))
        .collect()
}

/// The rows of each root of `roots`, a logical path and the code of a
/// broken reference, in order. A root whose reference is broken, or which
/// `tasks.tree` refuses for its path, is one row with the code; any other
/// refusal of `tasks.tree`, such as the plugin not being enabled, leaves
/// the section unavailable with its code. A task that two roots both reach
/// is listed once, where it first appears.
pub(crate) fn trees(
    host: &dyn Host,
    roots: &[(String, Option<String>)],
) -> Result<Vec<TaskRow>, String> {
    let target: board_plugin::Target = "tasks.tree"
        .parse()
        .expect("tasks.tree is <plugin>.<capability>");
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for (path, code) in roots {
        if seen.contains(path) {
            continue;
        }
        if let Some(code) = code {
            seen.insert(path.clone());
            rows.push(broken(path, code));
            continue;
        }
        match host.call(&target, &json!({"path": path})) {
            Ok(report) => flatten(&report.output["tree"], 0, None, &mut seen, &mut rows),
            Err(refusal) => {
                let code = refusal.code.as_str().to_owned();
                if refusal.fields.get("path").and_then(Value::as_str) == Some(path) {
                    seen.insert(path.clone());
                    rows.push(broken(path, &code));
                } else {
                    return Err(code);
                }
            }
        }
    }
    Ok(rows)
}

/// A root that cannot be read.
fn broken(path: &str, code: &str) -> TaskRow {
    TaskRow {
        path: path.to_owned(),
        title: None,
        status: None,
        depth: 0,
        parent: None,
        through: Value::Null,
        code: Some(code.to_owned()),
        claimed_by: None,
        due: None,
        summary: None,
    }
}

/// Pushes `node`, a node of `tasks.tree`, and its children by title, each
/// one deeper, skipping any task already in `seen`.
fn flatten(
    node: &Value,
    depth: usize,
    parent: Option<&str>,
    seen: &mut BTreeSet<String>,
    rows: &mut Vec<TaskRow>,
) {
    let Some(path) = node.get("path").and_then(Value::as_str) else {
        return;
    };
    if !seen.insert(path.to_owned()) {
        return;
    }
    let text = |field: &str| node.get(field).and_then(Value::as_str).map(str::to_owned);
    rows.push(TaskRow {
        path: path.to_owned(),
        title: text("title"),
        status: text("status"),
        depth,
        parent: parent.map(str::to_owned),
        through: node.get("through").cloned().unwrap_or(Value::Null),
        code: None,
        claimed_by: (node.get("owner").cloned())
            .and_then(|owner| serde_json::from_value(owner).ok()),
        due: None,
        summary: None,
    });
    for child in (node.get("children").and_then(Value::as_array))
        .into_iter()
        .flatten()
    {
        flatten(child, depth + 1, Some(path), seen, rows);
    }
}

/// Fills each read row's `due` and `summary` from its task, read in one
/// `get`. A task that cannot be read, or a `get` that Board refuses,
/// leaves both null.
pub(crate) fn details(host: &dyn Host, rows: &mut [TaskRow]) {
    let read: Vec<(usize, LogicalPath)> = (rows.iter().enumerate())
        .filter(|(_, row)| row.code.is_none())
        .filter_map(|(at, row)| Some((at, row.path.parse().ok()?)))
        .collect();
    let paths: Vec<LogicalPath> = read.iter().map(|(_, path)| path.clone()).collect();
    if paths.is_empty() {
        return;
    }
    let Ok(answers) = host.get_each(&paths) else {
        return;
    };
    for ((at, _), answer) in read.into_iter().zip(answers) {
        let Ok(report) = answer else {
            continue;
        };
        let row = &mut rows[at];
        row.due = (report.record.as_ref().ok())
            .and_then(|record| record.get("due"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        row.summary = summary(&crate::frontmatter::body(&String::from_utf8_lossy(
            &report.bytes,
        )));
    }
}

/// The first line of `body` that is not blank, its words joined by single
/// spaces and cut to [`SUMMARY_WORDS`], the last ending in `…` when cut.
pub(crate) fn summary(body: &str) -> Option<String> {
    let line = body.lines().find(|line| !line.trim().is_empty())?;
    let words: Vec<&str> = line.split_whitespace().collect();
    if words.len() <= SUMMARY_WORDS {
        return Some(words.join(" "));
    }
    Some(format!("{}…", words[..SUMMARY_WORDS].join(" ")))
}
