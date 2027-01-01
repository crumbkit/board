//! SQL query construction and row shaping for `board.records`.

use std::fmt::Write as _;

use serde_json::{Value, json};

use super::holds_many;
use crate::literal;

/// The type of a pointer, a mount or a link. `Records` gives pointers to a
/// plugin that asks for this type alone.
const MOUNT_TYPE: &str = "board/mount/v1";

/// The SQL that selects the records `Records` asks for, in path order. A
/// pointer is no record in the index, which keeps its path, code and blob
/// and not its body, so for [`MOUNT_TYPE`] it selects the mounts and links
/// instead, each with the type the pointer has: that one, `board/repo/v1`
/// for a repo record's mount, or none when the pointer is malformed. A mount
/// has no body and any other pointer an empty one. `paths` selects the rows
/// whose logical path is one of them, and none when it is empty.
///
/// `under` tells SQLite, through its `likelihood` hint, that few rows lie in
/// the folder, so it reads the folder's rows through the index of logical
/// paths in place of every row of the type. The board's root, `/repos` and
/// one whole mount hold many rows, so they keep the plain filter.
#[cfg(test)]
pub(crate) fn records_sql(
    record_type: Option<&str>,
    under: Option<&str>,
    glob: Option<&str>,
    paths: Option<&[String]>,
) -> String {
    records_sql_scoped(&RecordsQuery {
        record_type,
        record_types: None,
        under,
        glob,
        paths,
        repo: None,
        fields: None,
    })
}

pub(crate) struct RecordsQuery<'a> {
    pub(crate) record_type: Option<&'a str>,
    pub(crate) record_types: Option<&'a [String]>,
    pub(crate) under: Option<&'a str>,
    pub(crate) glob: Option<&'a str>,
    pub(crate) paths: Option<&'a [String]>,
    pub(crate) repo: Option<&'a str>,
    pub(crate) fields: Option<&'a [String]>,
}

/// Projects only the requested top-level fields of `body` as a JSON object
/// when `body` is a JSON object, omitting absent keys while preserving
/// present `null` values, so callers reading a few fields avoid deserializing
/// full record bodies.
fn projected_body(fields: &[String]) -> String {
    if fields.is_empty() {
        return "CASE WHEN json_type(body) = 'object' THEN '{}' ELSE body END".to_owned();
    }
    let mut pairs = Vec::with_capacity(fields.len());
    let mut removals = Vec::with_capacity(fields.len());
    for field in fields {
        let key = literal(field);
        let member = serde_json::to_string(field).unwrap_or_else(|_| "\"\"".to_owned());
        let path = literal(&format!("$.{member}"));
        pairs.push(format!("{key}, json(body -> {path})"));
        removals.push(format!(
            "CASE WHEN json_type(body, {path}) IS NULL THEN {path} ELSE '$[0]' END"
        ));
    }
    format!(
        "CASE WHEN json_type(body) = 'object' THEN json_remove(json_object({}), {}) ELSE body END",
        pairs.join(", "),
        removals.join(", ")
    )
}

pub(crate) fn records_sql_scoped(query: &RecordsQuery<'_>) -> String {
    let mut sql = if query.record_type == Some(MOUNT_TYPE) {
        "SELECT logical, type, source, code, \
         CASE WHEN (source, path) IN (SELECT source, path FROM mounts) THEN NULL ELSE '{}' END, \
         blob, path FROM entries WHERE kind = 'pointer' AND logical IS NOT NULL"
            .to_owned()
    } else {
        let body = match query.fields {
            Some(fields) => projected_body(fields),
            None => "body".to_owned(),
        };
        format!(
            "SELECT logical, type, source, code, {body}, blob, path \
             FROM records WHERE logical IS NOT NULL"
        )
    };
    if let Some(record_type) = query.record_type.filter(|each| *each != MOUNT_TYPE) {
        let _ = write!(sql, " AND type = {}", literal(record_type));
    }
    if let Some(record_types) = query.record_types {
        let quoted: Vec<String> = record_types.iter().map(|kind| literal(kind)).collect();
        let _ = write!(sql, " AND type IN ({})", quoted.join(", "));
    }
    if let Some(repo) = query.repo {
        // Suppress driving the join from `source` when a record type filter
        // is present so SQLite still drives from `blobs_type` instead of
        // scanning all rows of the source.
        let keyed_by_type = query.record_type.is_some_and(|each| each != MOUNT_TYPE)
            || query.record_types.is_some();
        let col = if keyed_by_type { "+source" } else { "source" };
        let _ = write!(sql, " AND {col} = {}", literal(repo));
    }
    if let Some(under) = query.under {
        let folder = under.trim_end_matches('/');
        let glob = format!("logical GLOB {}", literal(&format!("{folder}/*")));
        if holds_many(folder) {
            let _ = write!(sql, " AND {glob}");
        } else {
            let _ = write!(sql, " AND likelihood({glob}, 0.0001)");
        }
    }
    if let Some(glob) = query.glob {
        let _ = write!(sql, " AND logical GLOB {}", literal(glob));
    }
    if let Some(paths) = query.paths {
        let quoted: Vec<String> = paths.iter().map(|path| literal(path)).collect();
        let _ = write!(sql, " AND logical IN ({})", quoted.join(", "));
    }
    sql.push_str(" ORDER BY logical");
    sql
}

/// One `records` row as the code sees it.
pub(crate) fn row(row: &[Value]) -> Value {
    let body = (row.get(4).and_then(Value::as_str))
        .and_then(|text| board_model::parse_json_lenient(text).ok())
        .unwrap_or(Value::Null);
    let text = |at: usize| row.get(at).and_then(Value::as_str).unwrap_or_default();
    json!({
        "path": row.first().cloned().unwrap_or(Value::Null),
        "type": row.get(1).cloned().unwrap_or(Value::Null),
        "repo": row.get(2).cloned().unwrap_or(Value::Null),
        "degraded": row.get(3).cloned().unwrap_or(Value::Null),
        "body": body,
        "blob": row.get(5).cloned().unwrap_or(Value::Null),
        "board": mount(text(0), text(6)),
    })
}

/// The mount of the board whose file at `path` has the logical path
/// `logical`, `/` for this board: what is left of `logical` once the file's
/// path, or that path without `.json` as a JSON record's logical path
/// drops it, is taken off its end. None when `logical` ends in neither, as
/// it does for a file reached through a link.
fn mount(logical: &str, path: &str) -> Option<String> {
    let shown = [Some(path), path.strip_suffix(".json")];
    let head = (shown.into_iter().flatten())
        .find_map(|path| logical.strip_suffix(path)?.strip_suffix('/'))?;
    Some(if head.is_empty() {
        "/".to_owned()
    } else {
        head.to_owned()
    })
}
