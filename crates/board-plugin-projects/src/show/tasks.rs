//! The `tasks` section of `show`: each root task's tree, read through
//! `tasks.tree`, as rows in tree order with each one's depth.

use std::collections::BTreeSet;

use board_ops::Host;
use board_plugin::shape::{BoardPath, Prose};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

/// A task in one of the project's trees. `through` is what `tasks.tree`
/// reads of the far task a stand-in names, and null for any other task.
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
    });
    for child in (node.get("children").and_then(Value::as_array))
        .into_iter()
        .flatten()
    {
        flatten(child, depth + 1, Some(path), seen, rows);
    }
}
