//! What every capability shares: a record's frontmatter as the plugin
//! writes it, the line edit that marks one superseded, where a record goes,
//! and the records the board holds now.

use std::time::SystemTime;

use board_model::{Code, LogicalPath, Object, frontmatter};
use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::{Actor, Record, session_id};
use serde_json::{Map, Value, json};

use crate::records::{HandoffDoc, Kind, Role, Status};
use crate::{SESSION_VARIABLES, refusal, refused};

/// The most characters of a title a file name keeps.
const SLUG_CHARS: usize = 60;

/// The fields a writer gives, which Board does not fill.
pub(crate) const GIVEN: [&str; 4] = ["title", "kind", "subject", "role"];

/// One record's frontmatter, as the plugin writes it.
#[derive(Clone, Debug)]
pub(crate) struct Front {
    pub(crate) title: String,
    pub(crate) kind: Kind,
    pub(crate) subject: String,
    pub(crate) role: Option<Role>,
    pub(crate) by: Actor,
    pub(crate) written: String,
    pub(crate) status: Status,
    pub(crate) superseded_by: Option<String>,
}

impl Front {
    /// The fields as JSON, in the order the type lists them, leaving out
    /// what is none.
    pub(crate) fn ordered(&self) -> Vec<(&'static str, Value)> {
        let mut fields = vec![
            ("$type", json!(HandoffDoc::TYPE)),
            ("title", json!(self.title)),
            ("kind", json!(self.kind.name())),
            ("subject", json!(self.subject)),
        ];
        if let Some(role) = self.role {
            fields.push(("role", json!(role.name())));
        }
        fields.extend([
            ("by", json!(self.by)),
            ("written", json!(self.written)),
            ("status", json!(self.status.name())),
        ]);
        if let Some(by) = &self.superseded_by {
            fields.push(("superseded_by", json!(by)));
        }
        fields
    }

    /// [`Self::ordered`] as a JSON object, whose keys sort.
    pub(crate) fn fields(&self) -> Map<String, Value> {
        (self.ordered().into_iter())
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
    }

    /// The Markdown file: the frontmatter, one field per line in the order
    /// the type lists them, with its value as JSON, which is YAML, then
    /// `body` as given.
    pub(crate) fn text(&self, body: &str) -> String {
        let mut text = "---\n".to_owned();
        for (key, value) in self.ordered() {
            text.extend([key, ": ", value.to_string().as_str(), "\n"]);
        }
        text += "---\n";
        text += body;
        text
    }

    /// The key a later handoff or role state replaces this one under:
    /// its kind, its subject as [`subject_of`] gives it, its role, and
    /// `board`, the board that holds it as [`board_of`] names it.
    pub(crate) fn key(&self, board: &str) -> Key {
        (
            self.kind,
            subject_of(&self.subject),
            self.role,
            board.to_owned(),
        )
    }
}

/// A Markdown file split at its frontmatter: the block's fields as JSON,
/// none when the file opens with no block, and the text after it, byte
/// for byte.
pub(crate) struct Split<'a> {
    pub(crate) fields: Option<Map<String, Value>>,
    /// The block's text between its `---` lines, byte for byte.
    pub(crate) yaml: &'a str,
    pub(crate) typed: Option<String>,
    pub(crate) body: &'a str,
}

/// `text` split at the frontmatter block a first line `---` opens. A block
/// with no `$type` is read as YAML all the same, so its fields can be kept;
/// `typed` names the `$type` of a block that has one.
pub(crate) fn split<'a>(text: &'a str, path: &str) -> Result<Split<'a>, PluginError> {
    let unmarked = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = (unmarked.strip_prefix("---\n")).or_else(|| unmarked.strip_prefix("---\r\n"))
    else {
        return Ok(Split {
            fields: None,
            yaml: "",
            typed: None,
            body: text,
        });
    };
    let mut at = 0;
    let mut close = None;
    for line in rest.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if bare == "---" || bare == "..." {
            close = Some((at, at + line.len()));
            break;
        }
        at += line.len();
    }
    let Some((end, after)) = close else {
        return Ok(Split {
            fields: None,
            yaml: "",
            typed: None,
            body: text,
        });
    };
    let yaml = &rest[..end];
    let typed = yaml.lines().any(|line| line.starts_with("$type:"));
    // Board reads only a block that claims a `$type`, so a block without
    // one is read under a stand-in type and the stand-in dropped.
    let wrapped = if typed {
        format!("---\n{yaml}---\n")
    } else {
        format!("---\n$type: x\n{yaml}---\n")
    };
    let read = frontmatter(wrapped.as_bytes()).map_err(|error| {
        refusal(
            "handoff::frontmatter::unreadable",
            format!("{path} opens with frontmatter that is not YAML this plugin reads: {error}"),
            &[("path", json!(path))],
        )
    })?;
    let mut fields = match read {
        Some(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    let typed = if typed {
        fields.get("$type").map(|kind| {
            kind.as_str()
                .map_or_else(|| kind.to_string(), str::to_owned)
        })
    } else {
        fields.remove("$type");
        None
    };
    Ok(Split {
        fields: Some(fields),
        yaml,
        typed,
        body: &rest[after..],
    })
}

/// The lines of `parts`' frontmatter that hold `keys`, each with the
/// indented lines below it, as the file held them, in a block that opens
/// the body; empty when `keys` is.
pub(crate) fn carried(parts: &Split<'_>, keys: &[&str]) -> String {
    if keys.is_empty() {
        return String::new();
    }
    let mut kept = String::new();
    let mut keeping = false;
    for line in parts.yaml.split_inclusive('\n') {
        if !line.starts_with([' ', '\t', '#', '-', '\r', '\n']) {
            let key = line.split(':').next().unwrap_or_default().trim();
            keeping = keys.contains(&key.trim_matches(['\'', '"']));
        }
        if keeping {
            kept += line;
        }
    }
    if !kept.ends_with('\n') {
        kept.push('\n');
    }
    format!(
        "The frontmatter held these fields, which {} has no place for:\n\n```yaml\n{kept}```\n\n",
        HandoffDoc::TYPE
    )
}

/// `text`, a record the plugin wrote or adopted, marked superseded by
/// `by`: its `status` line says so and a `superseded_by` line names `by`.
/// Every other byte stays as it was.
pub(crate) fn superseded(text: &str, by: &str, path: &str) -> Result<String, PluginError> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let not_plain = || {
        refusal(
            "handoff::record::not_plain",
            format!(
                "{path} has no frontmatter with one `status:` line, so it cannot be marked \
                 superseded; run `board check {path}` and give it `status: current` on one line"
            ),
            &[("path", json!(path))],
        )
    };
    let first = lines
        .first()
        .map_or("", |line| line.trim_start_matches('\u{feff}'));
    if first.trim_end_matches(['\r', '\n']) != "---" {
        return Err(not_plain());
    }
    let end = (1..lines.len())
        .find(|&at| matches!(lines[at].trim_end_matches(['\r', '\n']), "---" | "..."))
        .ok_or_else(not_plain)?;
    let keyed = |line: &str, key: &str| {
        line.strip_prefix(key)
            .is_some_and(|rest| rest.trim_start_matches([' ', '\t']).starts_with(':'))
    };
    let status: Vec<usize> = (1..end).filter(|&at| keyed(lines[at], "status")).collect();
    let [status] = status[..] else {
        return Err(not_plain());
    };
    let newline = if lines[status].ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut out: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
    out[status] = format!("status: {}{newline}", json!(Status::Superseded.name()));
    let named = format!("superseded_by: {}{newline}", json!(by));
    match (1..end).find(|&at| keyed(lines[at], "superseded_by")) {
        Some(at) => out[at] = named,
        None => out.insert(end, named),
    }
    Ok(out.concat())
}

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

/// `subject` as the plugin groups and finds records by it: with no `/` at
/// its end, and a file named without its `.md` or `.json`, as the folder
/// beside it is, so `/tasks/fix.md` and `/tasks/fix` are one subject. A
/// record keeps the subject as it was given, so it references the task.
pub(crate) fn subject_of(subject: &str) -> String {
    let trimmed = subject.trim_end_matches('/');
    let base = [".md", ".json"]
        .iter()
        .find_map(|extension| trimmed.strip_suffix(extension))
        .unwrap_or(trimmed);
    if base.is_empty() {
        "/".to_owned()
    } else {
        base.to_owned()
    }
}

/// The folder a record of `kind` about `subject` goes in, ending in `/`: a
/// folder beside the subject, which for a file is named as the file
/// without its extension.
pub(crate) fn folder(subject: &str, kind: Kind, role: Option<Role>) -> String {
    let subject = subject_of(subject);
    let base = subject.trim_end_matches('/');
    match kind {
        Kind::Handoff => format!("{base}/handoffs/"),
        Kind::Research => format!("{base}/research/"),
        Kind::Retro => format!("{base}/retros/"),
        Kind::RoleState => format!("{base}/roles/{}/", role.map_or("unknown", Role::name)),
    }
}

/// The file name of a record titled `title` written at `written`:
/// `<UTC time>-<slug>.md`, such as `20261125T004748Z-lead-handoff.md`.
pub(crate) fn file_name(written: &str, title: &str) -> String {
    let stamp: String = written
        .chars()
        .filter(|c| !matches!(c, '-' | ':'))
        .collect();
    format!("{stamp}-{}.md", slug(title))
}

/// The path in `folder` of a record titled `title` written at `written`,
/// named as [`file_name`] names it, or with `-2`, `-3` and so on after its
/// slug when `taken` says another record already holds that path, as when
/// two writes of one title land in the same second.
pub(crate) fn free_path(
    folder: &str,
    written: &str,
    title: &str,
    taken: &dyn Fn(&str) -> bool,
) -> String {
    let first = format!("{folder}{}", file_name(written, title));
    let stem = first.strip_suffix(".md").unwrap_or(&first).to_owned();
    let mut path = first;
    let mut suffix = 2;
    while taken(&path) {
        path = format!("{stem}-{suffix}.md");
        suffix += 1;
    }
    path
}

/// `title` in lowercase ASCII letters and digits joined by `-`, at most
/// [`SLUG_CHARS`] characters; `untitled` when nothing is left.
pub(crate) fn slug(title: &str) -> String {
    let mut slug = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let capped: String = slug.chars().take(SLUG_CHARS).collect();
    let capped = capped.trim_matches('-');
    if capped.is_empty() {
        "untitled".to_owned()
    } else {
        capped.to_owned()
    }
}

/// The time the call started, in UTC to the second.
pub(crate) fn now(host: &dyn Host) -> String {
    board_model::utc_seconds(host.settings().now)
}

/// The actor the inputs name, or else the session the environment names,
/// or none.
pub(crate) fn actor(
    host: &dyn Host,
    session: Option<String>,
    program: Option<String>,
    person: Option<String>,
    agent: Option<String>,
) -> Option<Actor> {
    let session = session.or_else(|| {
        let environment = &host.settings().environment;
        (SESSION_VARIABLES.iter())
            .filter_map(|name| environment.get(name).and_then(|value| value.to_str()))
            .find(|id| session_id(id))
            .map(str::to_owned)
    });
    Actor::of(session, program, person, agent)
}

/// The actor of a record whose writer nobody named.
pub(crate) fn unknown_actor() -> Actor {
    Actor {
        agent: Some("unknown".to_owned()),
        ..Actor::default()
    }
}

/// A moment's text as `written` holds it, comparable with another's.
pub(crate) fn order(written: &str) -> Option<SystemTime> {
    board_model::moment(written)
}
