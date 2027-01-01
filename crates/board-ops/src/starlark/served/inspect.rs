//! Native read-only host answers for `board.locate`, `board.entries`,
//! `board.log`, `board.capabilities` and `board.context`.

use std::fmt::Write as _;

use board_model::{Code, Location, LogicalPath};
use board_plugin_runtime::Refusal;
use serde_json::{Value, json};

use super::{Served, holds_many, logical, refusal};
use crate::{Absent, Host, Limit, literal};

/// The variables that may name the calling session by its `local_` id, in
/// the order read.
const SESSION_VARIABLES: [&str; 2] = ["BOARD_SESSION", "CLAUDE_CODE_HOST_SESSION_ID"];

/// The variable read after [`SESSION_VARIABLES`]: Claude Code's own session
/// id, set outside the desktop app too, without its `local_` prefix.
pub(crate) const BARE_SESSION_VARIABLE: &str = "CLAUDE_CODE_SESSION_ID";

fn located_value(display: &LogicalPath, path: &str, location: &Location, exists: bool) -> Value {
    let commit = match location.board.source {
        board_model::Source::Commit(oid) => Some(oid.to_string()),
        board_model::Source::WorkingTree => None,
    };
    json!({
        "display": display.to_string(),
        "path": path,
        "repository": location.board.repository.to_string_lossy(),
        "commit": commit,
        "mounts": location.pointers.len(),
        "exists": exists,
    })
}

/// Filter and projection for [`entries_sql`] and [`Served::entries`].
pub(crate) struct EntriesQuery<'a> {
    pub(crate) under: Option<&'a str>,
    pub(crate) glob: Option<&'a str>,
    pub(crate) recursive: bool,
    pub(crate) text: bool,
}

/// The SQL that selects indexed entries for `board.entries`, in path order.
pub(crate) fn entries_sql(query: &EntriesQuery<'_>) -> String {
    if let Some(under) = query.under
        && !query.recursive
        && under.trim_end_matches('/').is_empty()
    {
        return root_entries_sql(query);
    }
    let mut sql = if query.text {
        "SELECT e.logical, e.path, e.size, t.body FROM entries e \
         LEFT JOIN texts t ON t.blob = e.blob WHERE e.logical IS NOT NULL"
            .to_owned()
    } else {
        "SELECT e.logical, e.path, e.size FROM entries e WHERE e.logical IS NOT NULL".to_owned()
    };
    if let Some(under) = query.under {
        let folder = under.trim_end_matches('/');
        let within = format!("e.logical GLOB {}", literal(&format!("{folder}/*")));
        if holds_many(folder) {
            let _ = write!(sql, " AND {within}");
        } else {
            let _ = write!(sql, " AND likelihood({within}, 0.0001)");
        }
        if !query.recursive {
            let _ = write!(
                sql,
                " AND e.logical NOT GLOB {}",
                literal(&format!("{folder}/*/*"))
            );
        }
    }
    if let Some(glob) = query.glob {
        let _ = write!(sql, " AND e.logical GLOB {}", literal(glob));
    }
    sql.push_str(" ORDER BY e.logical");
    sql
}

/// Non-recursive root listing via B-tree skip-scan on the working tree's
/// `main.decided` rows (and `temp.fresh`), skipping every subdirectory in one
/// seek instead of scanning all decided entries across mounted boards.
fn root_entries_sql(query: &EntriesQuery<'_>) -> String {
    let mut sql = String::from(
        "WITH RECURSIVE _rk(k) AS (\
         SELECT key FROM temp.reached WHERE source = 'worktree' AND key IS NOT NULL\
         ), _skip(p) AS (\
         SELECT (SELECT min(path) FROM main.decided WHERE key = _rk.k) FROM _rk \
         UNION ALL \
         SELECT CASE \
         WHEN instr(_skip.p, '/') > 0 THEN (\
         SELECT min(d.path) FROM main.decided AS d \
         WHERE d.key = _rk.k AND d.path >= substr(_skip.p, 1, instr(_skip.p, '/') - 1) || '0'\
         ) ELSE (\
         SELECT min(d.path) FROM main.decided AS d \
         WHERE d.key = _rk.k AND d.path > _skip.p\
         ) END \
         FROM _skip CROSS JOIN _rk WHERE _skip.p IS NOT NULL\
         ), _root AS (\
         SELECT d.logical, d.path, d.size, d.blob \
         FROM _skip CROSS JOIN _rk \
         JOIN main.decided AS d ON d.key = _rk.k AND d.path = _skip.p \
         WHERE _skip.p IS NOT NULL AND instr(_skip.p, '/') = 0 \
         AND d.logical IS NOT NULL AND d.logical GLOB '/*' AND d.logical NOT GLOB '/*/*' \
         UNION ALL \
         SELECT f.logical, f.path, f.size, f.blob \
         FROM temp.fresh AS f \
         WHERE f.source = 'worktree' AND f.logical IS NOT NULL \
         AND f.logical GLOB '/*' AND f.logical NOT GLOB '/*/*' AND instr(f.path, '/') = 0\
         ) ",
    );
    if query.text {
        sql.push_str(
            "SELECT e.logical, e.path, e.size, t.body FROM _root AS e \
             LEFT JOIN texts t ON t.blob = e.blob",
        );
    } else {
        sql.push_str("SELECT e.logical, e.path, e.size FROM _root AS e");
    }
    if let Some(glob) = query.glob {
        let _ = write!(sql, " WHERE e.logical GLOB {}", literal(glob));
    }
    sql.push_str(" ORDER BY e.logical");
    sql
}

impl Served<'_> {
    /// Where `path` resolves through any link or mount, or where a file
    /// written there would be when `missing` is set.
    pub(super) fn locate(&self, path: &str, missing: bool) -> Result<Value, Refusal> {
        let at = logical(path)?;
        let mut read = (self.host.get_each(std::slice::from_ref(&at)))
            .map_err(|error| refusal(&error.refusal("get")))?;
        match read.pop() {
            Some(Ok(report)) => Ok(located_value(
                &report.display,
                &report.location.path,
                &report.location,
                true,
            )),
            Some(Err(error))
                if matches!(error, crate::ReadError::NotARecord { .. })
                    || error.code() == Code::PathNotFound
                    || (missing && error.code() == Code::JsonTooLarge) =>
            {
                if !missing {
                    return Ok(Value::Null);
                }
                let mut answered = (self.host.refs(&[at], Absent::Locate, &[]))
                    .map_err(|error| refusal(&error.refusal()))?;
                match answered.pop() {
                    Some(Ok(report)) => match &report.missing {
                        Some(absent) => Ok(located_value(
                            &absent.display,
                            &absent.path,
                            &report.location,
                            false,
                        )),
                        None => Ok(located_value(
                            &report.display,
                            &report.location.path,
                            &report.location,
                            true,
                        )),
                    },
                    Some(Err(error)) if error.code() == Code::PathNotFound => Ok(Value::Null),
                    Some(Err(error)) => Err(refusal(&error.refusal())),
                    None => Ok(Value::Null),
                }
            }
            Some(Err(error)) => Err(refusal(&error.refusal("get"))),
            None => Ok(Value::Null),
        }
    }

    /// Indexed entries under `query.under`, matching `query.glob`, returning
    /// `{path, file, size}` (plus `text` when `query.text` is set).
    pub(super) fn entries(&self, query: &EntriesQuery<'_>) -> Result<Value, Refusal> {
        let sql = entries_sql(query);
        let report =
            (self.host.query(&sql, Limit::ALL)).map_err(|error| refusal(&error.refusal()))?;
        Ok(Value::Array(
            report
                .rows
                .into_iter()
                .map(|row| {
                    let mut map = serde_json::Map::new();
                    map.insert(
                        "path".to_owned(),
                        row.first().cloned().unwrap_or(Value::Null),
                    );
                    map.insert(
                        "file".to_owned(),
                        row.get(1).cloned().unwrap_or(Value::Null),
                    );
                    map.insert(
                        "size".to_owned(),
                        row.get(2).cloned().unwrap_or(Value::Null),
                    );
                    if query.text {
                        map.insert(
                            "text".to_owned(),
                            row.get(3).cloned().unwrap_or(Value::Null),
                        );
                    }
                    Value::Object(map)
                })
                .collect(),
        ))
    }

    /// The commits that changed `path`, newest first, walked from `HEAD`.
    pub(super) fn log(&self, path: &str) -> Result<Value, Refusal> {
        let at = logical(path)?;
        let report = (self.host.log(&at)).map_err(|error| refusal(&error.refusal("log")))?;
        let entries: Vec<Value> = (report.history.changes.iter())
            .map(|change| json!({"blob": change.blob.map(|blob| blob.to_string())}))
            .collect();
        Ok(json!({
            "path": report.display.to_string(),
            "entries": entries,
            "complete": report.history.complete(),
        }))
    }

    /// Each capability of an enabled plugin mapped to `{"read_only": bool}`.
    pub(super) fn capabilities(&self) -> Value {
        let mut map = serde_json::Map::new();
        for (name, read_only) in self.host.capabilities() {
            map.insert(name, json!({"read_only": read_only}));
        }
        Value::Object(map)
    }
}

/// Who runs the code: the machine, as `ran` records it (its variable, else
/// the machine's own name), the session the environment names by a valid
/// `local_` id, else by Claude Code's bare id, the caller's remote, and the
/// board's root as `board -C` takes it.
pub(super) fn context(host: &dyn Host) -> Value {
    let settings = host.settings();
    let variable = |name: &str| {
        (settings.environment.get(name)).map(|value| value.to_string_lossy().into_owned())
    };
    let printed = |program: &str, arguments: &[&str], succeeded: bool| {
        crate::printed_by(&|run| host.run(run).ok(), program, arguments, succeeded)
    };
    let session = (SESSION_VARIABLES.iter())
        .filter_map(|name| variable(name))
        .chain(variable(BARE_SESSION_VARIABLE).map(|id| format!("local_{id}")))
        .find(|id| board_plugin::shape::session_id(id));
    let remote = match host.caller_remote() {
        crate::Origin::Url(url) => Some(url),
        _ => None,
    };
    json!({
        "machine": crate::machine(&variable, &printed),
        "session": session,
        "remote": remote,
        "root": host.board_root().map(|root| root.to_string_lossy().into_owned()),
    })
}
