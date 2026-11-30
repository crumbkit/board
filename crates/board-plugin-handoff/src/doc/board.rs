//! The handoff records the board and its mounts hold now, the board that
//! holds each, and reading one record's file.

use board_model::{Code, LogicalPath, Object};
use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::Record;
use serde_json::{Value, json};

use super::subject_of;
use crate::records::{HandoffDoc, Kind, Role, Status};
use crate::{refusal, refused};

/// A group of records of which one is current: kind, subject, role, and
/// the board that holds them.
pub(crate) type Key = (Kind, String, Option<Role>, String);

/// A record the board holds now.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub(crate) path: String,
    /// The board that holds it, as [`board_of`] names it. A mounted board
    /// names subjects from its own root, so a subject groups records only
    /// within one board.
    pub(crate) board: String,
    pub(crate) blob: String,
    pub(crate) kind: Option<Kind>,
    /// The subject as the record names it.
    pub(crate) subject: String,
    /// The subject as [`subject_of`] gives it, which groups records about
    /// one subject however they spell it.
    pub(crate) group: String,
    pub(crate) role: Option<Role>,
    pub(crate) title: String,
    pub(crate) written: String,
    pub(crate) status: Option<Status>,
    pub(crate) superseded_by: Option<String>,
}

impl Held {
    pub(crate) fn current(&self) -> bool {
        self.status == Some(Status::Current)
    }

    /// Whether it is a current record of `key`'s group.
    pub(crate) fn current_in(&self, key: &Key) -> bool {
        let (kind, group, role, board) = key;
        self.current()
            && self.kind == Some(*kind)
            && (&self.group, &self.role, &self.board) == (group, role, board)
    }
}

/// The records the board holds now, and the logical path of each mount.
pub(crate) struct Holdings {
    pub(crate) records: Vec<Held>,
    mounts: Vec<String>,
}

impl Holdings {
    /// The board that holds `path`, as [`board_of`] names it.
    pub(crate) fn board_of(&self, path: &str) -> String {
        board_of(&self.mounts, path)
    }
}

/// The board that holds `path`: the deepest of `mounts` above it, or `/`
/// for the board itself.
pub(crate) fn board_of(mounts: &[String], path: &str) -> String {
    (mounts.iter())
        .filter(|mount| {
            path.strip_prefix(mount.trim_end_matches('/'))
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|mount| mount.len())
        .map_or_else(|| "/".to_owned(), Clone::clone)
}

/// The rows of `sql`, or the refusal of the query.
fn rows(host: &dyn Host, sql: &str) -> Result<Vec<Vec<Value>>, PluginError> {
    let report =
        (host.query(sql, Limit::ALL)).map_err(|error| refused("query", &error.refusal()))?;
    Ok(report.rows)
}

/// Every `handoff/doc/v1` record in the board and its mounts, by path,
/// each with the board that holds it.
pub(crate) fn held(host: &dyn Host) -> Result<Holdings, PluginError> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let mounts: Vec<String> = rows(
        host,
        "SELECT logical FROM entries WHERE kind = 'pointer' AND logical IS NOT NULL",
    )?
    .iter()
    .map(|row| text(&row[0]))
    .collect();
    let sql = format!(
        "SELECT logical, blob, body FROM records WHERE type = {} ORDER BY logical",
        literal(HandoffDoc::TYPE)
    );
    let records = (rows(host, &sql)?.iter())
        .map(|row| {
            let body: Value = (row[2].as_str())
                .and_then(|body| serde_json::from_str(body).ok())
                .unwrap_or(Value::Null);
            let read = |key: &str| body[key].as_str().map(str::to_owned);
            Held {
                path: text(&row[0]),
                board: board_of(&mounts, &text(&row[0])),
                blob: text(&row[1]),
                kind: read("kind").and_then(|kind| named(&kind, &Kind::ALL, Kind::name)),
                subject: read("subject").unwrap_or_default(),
                group: subject_of(&read("subject").unwrap_or_default()),
                role: read("role").and_then(|role| named(&role, &Role::ALL, Role::name)),
                title: read("title").unwrap_or_default(),
                written: read("written").unwrap_or_default(),
                status: read("status").and_then(|status| {
                    named(&status, &[Status::Current, Status::Superseded], |status| {
                        status.name()
                    })
                }),
                superseded_by: read("superseded_by"),
            }
        })
        .collect();
    Ok(Holdings { records, mounts })
}

/// The one of `all` whose name is `text`.
pub(crate) fn named<T: Copy>(text: &str, all: &[T], name: fn(T) -> &'static str) -> Option<T> {
    all.iter().copied().find(|item| name(*item) == text)
}

/// The text and blob of the file at `path`.
pub(crate) fn read(host: &dyn Host, path: &str) -> Result<(String, String), PluginError> {
    let logical = logical(path)?;
    let answers =
        (host.get_each(&[logical])).map_err(|error| refused("get", &error.refusal("get")))?;
    let report = match answers.into_iter().next() {
        Some(Ok(report)) => report,
        Some(Err(error)) if error.code() == Code::PathNotFound => {
            return Err(refusal(
                "handoff::path::not_found",
                format!("{path} names nothing in the board"),
                &[("path", json!(path))],
            ));
        }
        Some(Err(error)) => return Err(refused("get", &error.refusal("get"))),
        None => {
            return Err(refusal(
                "handoff::path::not_found",
                format!("board get gave no answer for {path}"),
                &[("path", json!(path))],
            ));
        }
    };
    let Object::Blob(blob) = report.location.object else {
        return Err(refusal(
            "handoff::path::not_a_file",
            format!("{path} is a directory or a mount, not a Markdown file"),
            &[("path", json!(path))],
        ));
    };
    let text = String::from_utf8(report.bytes).map_err(|_| {
        refusal(
            "handoff::path::not_text",
            format!("{path} is not UTF-8 text"),
            &[("path", json!(path))],
        )
    })?;
    Ok((text, blob.to_string()))
}

/// `path` as a logical path, refused as `board get` would refuse it.
pub(crate) fn logical(path: &str) -> Result<LogicalPath, PluginError> {
    path.parse().map_err(|error: board_model::PathError| {
        let refusal =
            board_model::Refusal::new(error.code(), &error, &board_model::Fields::default());
        refused("get", &refusal)
    })
}
