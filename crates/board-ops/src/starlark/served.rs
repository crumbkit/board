//! The host's answers to a plugin's `board` builtins: records through one
//! query, reads and references through one snapshot each, and calls as the
//! plugin's own `board call` makes them.

use std::fmt::Write as _;

use board_model::{
    Code, FOREIGN_TYPE, LogicalPath, Object, ObjectId, PluginName, Refusal as BoardRefusal,
    parse_json,
};
use board_plugin::{Programs, Target};
use board_plugin_runtime::{Ask, Dangling, Folder, Refusal, Serve};
use serde_json::{Value, json};

use crate::foreign::Reading;
use crate::{Absent, Host, Limit, literal};

/// Answers a plugin's asks through `host`. A call the code makes is
/// traced as `traced`'s plugin and the blob of its code manifest, when its
/// name is a plugin name, so each commit the call causes carries the code's
/// trailer.
pub(crate) struct Served<'a> {
    pub(crate) host: &'a dyn Host,
    pub(crate) traced: Option<(PluginName, ObjectId)>,
    /// The plugin the code runs as, which names an agent's refusals.
    pub(crate) plugin: &'a str,
    /// The programs its manifest declares, which `board.run` starts.
    pub(crate) programs: Option<&'a Programs>,
}

/// Board's refusal as the plugin's code sees it.
pub(super) fn refusal(refused: &BoardRefusal) -> Refusal {
    Refusal {
        code: refused.code.as_str().to_owned(),
        message: refused.message.clone(),
        hint: refused.hint.clone(),
        ..Refusal::default()
    }
}

/// A path the code named that is no logical path.
fn malformed(path: &str) -> Refusal {
    Refusal {
        code: Code::PathMalformed.as_str().to_owned(),
        message: format!("{path:?} is not a logical path, such as /tasks/a"),
        hint: Some("name a path that starts with / and has no empty segment".to_owned()),
        ..Refusal::default()
    }
}

fn logical(path: &str) -> Result<LogicalPath, Refusal> {
    path.parse().map_err(|_| malformed(path))
}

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
pub(crate) fn records_sql(
    record_type: Option<&str>,
    under: Option<&str>,
    glob: Option<&str>,
    paths: Option<&[String]>,
) -> String {
    let mut sql = if record_type == Some(MOUNT_TYPE) {
        "SELECT logical, type, source, code, \
         CASE WHEN (source, path) IN (SELECT source, path FROM mounts) THEN NULL ELSE '{}' END, \
         blob, path FROM entries WHERE kind = 'pointer' AND logical IS NOT NULL"
            .to_owned()
    } else {
        "SELECT logical, type, source, code, body, blob, path FROM records WHERE logical IS NOT NULL"
            .to_owned()
    };
    if let Some(record_type) = record_type.filter(|each| *each != MOUNT_TYPE) {
        let _ = write!(sql, " AND type = {}", literal(record_type));
    }
    if let Some(under) = under {
        let folder = under.trim_end_matches('/');
        let glob = format!("logical GLOB {}", literal(&format!("{folder}/*")));
        if holds_many(folder) {
            let _ = write!(sql, " AND {glob}");
        } else {
            let _ = write!(sql, " AND likelihood({glob}, 0.0001)");
        }
    }
    if let Some(glob) = glob {
        let _ = write!(sql, " AND logical GLOB {}", literal(glob));
    }
    if let Some(paths) = paths {
        let quoted: Vec<String> = paths.iter().map(|path| literal(path)).collect();
        let _ = write!(sql, " AND logical IN ({})", quoted.join(", "));
    }
    sql.push_str(" ORDER BY logical");
    sql
}

/// Whether `folder`, without its trailing `/`, is the board's root,
/// `/repos` or one whole mount at `/repos/<name>`.
fn holds_many(folder: &str) -> bool {
    match folder.strip_prefix("/repos") {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix('/')
            .is_some_and(|name| !name.is_empty() && !name.contains('/')),
        None => folder.is_empty(),
    }
}

/// One `records` row as the code sees it.
pub(crate) fn row(row: &[Value]) -> Value {
    let body = (row.get(4).and_then(Value::as_str))
        .and_then(|text| parse_json(text.as_bytes()).ok())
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

/// The row `get` gives for a file or folder at `at` that holds no record,
/// with Board's `code` for it as its `degraded` and every other field null.
fn degraded(at: &LogicalPath, code: Code) -> Value {
    json!({
        "path": at.to_string(),
        "type": null,
        "repo": null,
        "degraded": code.as_str(),
        "body": null,
        "blob": null,
        "text": null,
        "prose": null,
    })
}

/// A Markdown record's whole text and the prose after the frontmatter
/// that claims its `$type`, or none for a JSON record or text that is not
/// UTF-8.
fn markdown(path: &str, bytes: &[u8]) -> (Option<String>, Option<String>) {
    let markdown = std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension == "md");
    let text = markdown.then(|| std::str::from_utf8(bytes).ok()).flatten();
    let prose = text.and_then(board_model::frontmatter_prose);
    (text.map(str::to_owned), prose.map(str::to_owned))
}

impl Served<'_> {
    /// What [`Served::read`] gives. A call with [`Folder::Answer`] also says
    /// in `board` which other board that enables the plugin holds the path,
    /// so only such a call costs that resolution.
    fn get(&self, path: &str, dangling: Dangling, folder: Folder) -> Result<Value, Refusal> {
        let at = logical(path)?;
        let mut row = self.read(&at, dangling, folder)?;
        if folder == Folder::Answer && !row.is_null() {
            row["board"] = (self.host.elsewhere(&at, self.plugin)).map_or(
                Value::Null,
                |(root, path)| json!({"root": root.to_string_lossy(), "path": path.to_string()}),
            );
        }
        Ok(row)
    }

    fn read(&self, at: &LogicalPath, dangling: Dangling, folder: Folder) -> Result<Value, Refusal> {
        let mut read = (self.host.get_each(std::slice::from_ref(at)))
            .map_err(|error| refusal(&error.refusal("get")))?;
        match read.pop() {
            Some(Ok(report)) => {
                let (body, degraded) = match report.record {
                    Ok(body) => (body, Value::Null),
                    Err(refused) => (Value::Null, json!(refused.code.as_str())),
                };
                let blob = match &report.location.object {
                    Object::Blob(blob) => Some(blob.to_string()),
                    Object::Directory => None,
                };
                let (text, prose) = markdown(&report.display.to_string(), &report.bytes);
                let mut record = json!({
                    "path": report.display.to_string(),
                    "type": body.get("$type").cloned().unwrap_or(Value::Null),
                    "repo": null,
                    "degraded": degraded,
                    "body": body,
                    "blob": blob,
                    "text": text,
                    "prose": prose,
                });
                if record["type"] == FOREIGN_TYPE
                    && let Some(reading) =
                        (self.host.foreign()).and_then(|mut foreign| foreign.of_value(&body))
                {
                    record["foreign"] = reading_value(&reading);
                }
                Ok(record)
            }
            // A folder holds no record, such as a schedule whose record is
            // gone but whose runs remain. Code that asks with `folder` is
            // told one is there; for all other code it is as nothing.
            Some(Err(crate::ReadError::NotARecord { .. })) if folder == Folder::Answer => {
                Ok(degraded(at, Code::RecordNotARecord))
            }
            Some(Err(crate::ReadError::NotARecord { .. })) | None => Ok(Value::Null),
            Some(Err(error)) if error.code() == Code::PathNotFound => Ok(Value::Null),
            // A symbolic link to nothing is a file the board holds, which
            // the index marks degraded as it marks a file that does not
            // parse. Code that asks with `dangling` reads on past it; for
            // all other code it ends the call.
            Some(Err(error))
                if dangling == Dangling::Answer && error.code() == Code::SymlinkDangling =>
            {
                Ok(degraded(at, Code::SymlinkDangling))
            }
            Some(Err(error)) => Err(refusal(&error.refusal("get"))),
        }
    }

    fn refs(&self, path: &str) -> Result<Value, Refusal> {
        let at = logical(path)?;
        let mut answered = (self.host.refs(&[at], Absent::Refuse, &[]))
            .map_err(|error| refusal(&error.refusal()))?;
        let report = match answered.pop() {
            Some(Ok(report)) => report,
            Some(Err(error)) => return Err(refusal(&error.refusal())),
            None => return Ok(Value::Null),
        };
        let mut foreign = self.host.foreign();
        let from: Vec<Value> = (report.from.iter())
            .map(|out| {
                let reading = (out.location.as_ref())
                    .zip(foreign.as_mut())
                    .and_then(|(location, foreign)| foreign.at_location(location));
                json!({
                    "pointer": out.pointer,
                    "link": out.link,
                    "target": out.target.to_string(),
                    "resolves": out.location.is_some(),
                    "code": match &out.status {
                        board_tree::Status::Ok => Value::Null,
                        board_tree::Status::Degraded(code) => json!(code.as_str()),
                    },
                    "foreign": reading.as_ref().map(reading_value),
                })
            })
            .collect();
        let to: Vec<Value> = (report.to.iter())
            .map(|incoming| {
                json!({
                    "path": incoming.logical.as_ref().map(ToString::to_string),
                    "pointers": incoming.pointers,
                })
            })
            .collect();
        Ok(json!({"path": report.display.to_string(), "from": from, "to": to}))
    }
}

impl Served<'_> {
    /// What a record at `into` stores to name `target`, and the line of the
    /// foreign ref to write, recorded at the host's clock.
    fn foreign(&self, target: &str, into: &str) -> Result<Value, Refusal> {
        let (target, into) = (logical(target)?, logical(into)?);
        let Some(mut foreign) = self.host.foreign() else {
            return Err(Refusal {
                code: Code::PluginRunFailed.as_str().to_owned(),
                message: "this host reads no board, so it makes no foreign refs".to_owned(),
                ..Refusal::default()
            });
        };
        let seen = self.host.settings().now;
        let planned =
            (foreign.plan(&target, &into, seen)).map_err(|error| refusal(&error.refusal()))?;
        Ok(json!({
            "path": planned.path.to_string(),
            "foreign": planned.foreign,
            "written": planned.written(),
            "line": planned.line(),
        }))
    }
}

/// A foreign ref's target as the code sees it: `state`, `at` and `now`.
fn reading_value(reading: &Reading) -> Value {
    json!({
        "state": reading.state.as_str(),
        "at": reading.at.as_ref().map(ToString::to_string),
        "now": reading.now.map(|blob| blob.to_string()),
    })
}

/// Who runs the code: the machine, as `ran` records it (its variable, else
/// the machine's own name), the session the environment names by a valid
/// `local_` id, else by Claude Code's bare id, the caller's remote, and the
/// board's root as `board -C` takes it.
fn context(host: &dyn Host) -> Value {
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

/// The variables that may name the calling session by its `local_` id, in
/// the order read.
const SESSION_VARIABLES: [&str; 2] = ["BOARD_SESSION", "CLAUDE_CODE_HOST_SESSION_ID"];

/// The variable read after [`SESSION_VARIABLES`]: Claude Code's own session
/// id, set outside the desktop app too, without its `local_` prefix.
pub(crate) const BARE_SESSION_VARIABLE: &str = "CLAUDE_CODE_SESSION_ID";

impl Serve for Served<'_> {
    fn answer(&mut self, ask: Ask) -> Result<Value, Refusal> {
        match ask {
            Ask::Records {
                record_type,
                under,
                glob,
                paths,
            } => {
                let sql = records_sql(
                    record_type.as_deref(),
                    under.as_deref(),
                    glob.as_deref(),
                    paths.as_deref(),
                );
                let report = (self.host.query(&sql, Limit::ALL))
                    .map_err(|error| refusal(&error.refusal()))?;
                Ok(Value::Array(report.rows.iter().map(|r| row(r)).collect()))
            }
            Ask::Get {
                path,
                dangling,
                folder,
            } => self.get(&path, dangling, folder),
            Ask::Context => Ok(context(self.host)),
            Ask::Refs { path } => self.refs(&path),
            Ask::Foreign { target, into } => self.foreign(&target, &into),
            Ask::Call { target, input } => {
                let target: Target = target.parse().map_err(|error| Refusal {
                    code: Code::CliUsage.as_str().to_owned(),
                    message: format!("{error}"),
                    hint: Some("name the capability as <plugin>.<capability>".to_owned()),
                    ..Refusal::default()
                })?;
                let called = match &self.traced {
                    Some((name, code)) => self.host.call_traced(&target, &input, name, code),
                    None => self.host.call(&target, &input),
                };
                called
                    .map(|report| report.output)
                    .map_err(|refused| refusal(&refused))
            }
            Ask::Run {
                program,
                arguments,
                stdin,
            } => super::programs::ran(
                self.host,
                (self.plugin, self.programs),
                (&program, &arguments, stdin.as_deref()),
            ),
            Ask::RunEach { program, inputs } => super::programs::ran_each(
                self.host,
                (self.plugin, self.programs),
                &program,
                &inputs,
            ),
        }
    }
}
