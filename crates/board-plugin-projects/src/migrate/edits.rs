//! The records a run rewrites or deletes, gathered by path so a record
//! that several changes reach is written once, and the `put --batch` lines
//! that make them, each expecting the blob it read.

use std::collections::BTreeMap;

use board_model::{LogicalPath, Object};
use board_ops::{Host, PluginError};
use serde_json::{Value, json};

use crate::frontmatter::with_keys;
use crate::{refusal, refused};

#[cfg(test)]
mod tests;

/// What becomes of one record.
#[derive(Clone, Debug, Default)]
struct Edit {
    /// Each JSON pointer set, or removed when its value is none.
    changes: Vec<(String, Option<Value>)>,
    /// Whether to remove the record.
    delete: Delete,
}

/// Whether an edit removes its record, and what blob the removal expects.
#[derive(Clone, Debug, Default)]
enum Delete {
    /// The record stays.
    #[default]
    Keep,
    /// Remove it, expecting the blob `get` reads.
    Read,
    /// Remove it, expecting this blob, read some other way.
    Expect(String),
}

/// The records a run rewrites or deletes, by logical path.
#[derive(Clone, Debug, Default)]
pub(crate) struct Edits(BTreeMap<String, Edit>);

impl Edits {
    /// Sets the value at `pointer` in the record at `path`.
    pub(crate) fn set(&mut self, path: &str, pointer: &str, value: Value) {
        (self.0.entry(path.to_owned()).or_default().changes)
            .push((pointer.to_owned(), Some(value)));
    }

    /// Removes the top-level key at `pointer` from the record at `path`.
    pub(crate) fn remove(&mut self, path: &str, pointer: &str) {
        (self.0.entry(path.to_owned()).or_default().changes).push((pointer.to_owned(), None));
    }

    /// Rewrites the task at `path` as `tasks/task/v3`, without `kind`.
    pub(crate) fn as_v3(&mut self, path: &str) {
        self.set(path, "/$type", json!(crate::records::TASK_TYPE));
        self.remove(path, "/kind");
    }

    /// Deletes the file at `path`; `expect` is its blob when the run read
    /// it some other way than through `get`.
    pub(crate) fn delete(&mut self, path: &str, expect: Option<&str>) {
        self.0.entry(path.to_owned()).or_default().delete =
            expect.map_or(Delete::Read, |blob| Delete::Expect(blob.to_owned()));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The lines that make every edit, each reading its record through one
    /// `get` and expecting the blob it read.
    pub(crate) fn lines(&self, host: &dyn Host) -> Result<Vec<Value>, PluginError> {
        let mut lines = Vec::new();
        let mut read: Vec<(&String, &Edit)> = Vec::new();
        for (path, edit) in &self.0 {
            match &edit.delete {
                Delete::Expect(blob) => {
                    lines.push(json!({"path": path, "expect": blob, "remove": true}));
                }
                Delete::Keep | Delete::Read => read.push((path, edit)),
            }
        }
        let named: Vec<&String> = read.iter().map(|(path, _)| *path).collect();
        let paths = parsed(&named)?;
        let answers =
            (host.get_each(&paths)).map_err(|error| refused("get", &error.refusal("get")))?;
        for ((path, edit), answer) in read.into_iter().zip(answers) {
            let report = answer.map_err(|error| refused("get", &error.refusal("get")))?;
            let Object::Blob(blob) = &report.location.object else {
                continue;
            };
            let blob = blob.to_string();
            if matches!(edit.delete, Delete::Read) {
                lines.push(json!({"path": path, "expect": blob, "remove": true}));
                continue;
            }
            let mut record = report.record.clone().unwrap_or(Value::Null);
            for (pointer, value) in &edit.changes {
                apply(&mut record, pointer, value.clone());
            }
            // Board's paths are case-sensitive, and a JSON record's logical
            // path drops `.json`, so only a lowercase `.md` names Markdown.
            let is_markdown = matches!(path.rsplit_once('.'), Some((_, "md")));
            if is_markdown {
                let text = String::from_utf8_lossy(&report.bytes);
                let mut keys: Vec<String> = (edit.changes.iter())
                    .map(|(pointer, _)| top(pointer))
                    .collect();
                keys.dedup();
                let values: Vec<(&str, Option<Value>)> = (keys.iter())
                    .map(|key| (key.as_str(), record.get(key).cloned()))
                    .collect();
                let edited = markdown(path, &text, &values)?;
                lines.push(json!({"path": path, "expect": blob, "text": edited}));
            } else {
                if let (Some(id), Some(fields)) = (&report.id, record.as_object_mut()) {
                    fields.insert(board_model::ID_KEY.to_owned(), json!(id.as_str()));
                }
                lines.push(json!({"path": path, "expect": blob, "record": record}));
            }
        }
        Ok(lines)
    }
}

/// Each of `paths` as a logical path, or `projects::migrate::path` for
/// the first that is none.
fn parsed(paths: &[&String]) -> Result<Vec<LogicalPath>, PluginError> {
    (paths.iter())
        .map(|path| {
            path.parse().map_err(|_| {
                refusal(
                    "projects::migrate::path",
                    format!("{path} is not a path in the board"),
                    &[("path", path)],
                )
            })
        })
        .collect()
}

/// The Markdown `text` at `path` with `values` set in its frontmatter, or
/// `projects::migrate::path` when it has no frontmatter block.
fn markdown(
    path: &str,
    text: &str,
    values: &[(&str, Option<Value>)],
) -> Result<String, PluginError> {
    with_keys(text, values).ok_or_else(|| {
        refusal(
            "projects::migrate::path",
            format!("{path} has no frontmatter block migrate can edit"),
            &[("path", path)],
        )
    })
}

/// The top-level key a JSON pointer starts at.
fn top(pointer: &str) -> String {
    let first = pointer
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    first.replace("~1", "/").replace("~0", "~")
}

/// Sets `value` at `pointer` in `record`, or removes the key there when it
/// is none. A pointer whose parent is missing changes nothing.
fn apply(record: &mut Value, pointer: &str, value: Option<Value>) {
    let (parent, last) = pointer.rsplit_once('/').unwrap_or(("", pointer));
    let key = last.replace("~1", "/").replace("~0", "~");
    let Some(holder) = record.pointer_mut(parent) else {
        return;
    };
    match (holder, value) {
        (Value::Object(fields), Some(value)) => {
            fields.insert(key, value);
        }
        (Value::Object(fields), None) => {
            fields.remove(&key);
        }
        (Value::Array(items), Some(value)) => {
            if let Some(item) = key.parse::<usize>().ok().and_then(|at| items.get_mut(at)) {
                *item = value;
            }
        }
        _ => {}
    }
}
