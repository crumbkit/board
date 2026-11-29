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
    pub(crate) fn fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        fields.insert("$type".to_owned(), json!(HandoffDoc::TYPE));
        fields.insert("title".to_owned(), json!(self.title));
        fields.insert("kind".to_owned(), json!(self.kind.name()));
        fields.insert("subject".to_owned(), json!(self.subject));
        if let Some(role) = self.role {
            fields.insert("role".to_owned(), json!(role.name()));
        }
        fields.insert("by".to_owned(), json!(self.by));
        fields.insert("written".to_owned(), json!(self.written));
        fields.insert("status".to_owned(), json!(self.status.name()));
        if let Some(by) = &self.superseded_by {
            fields.insert("superseded_by".to_owned(), json!(by));
        }
        fields
    }

    /// The Markdown file: the frontmatter, one field per line with its
    /// value as JSON, which is YAML, then `body` as given.
    pub(crate) fn text(&self, body: &str) -> String {
        let mut text = "---\n".to_owned();
        for (key, value) in self.fields() {
            text.extend([key.as_str(), ": ", value.to_string().as_str(), "\n"]);
        }
        text += "---\n";
        text += body;
        text
    }

    /// The key a later handoff or role state replaces this one under.
    pub(crate) fn key(&self) -> (Kind, String, Option<Role>) {
        (self.kind, self.subject.clone(), self.role)
    }
}

/// A Markdown file split at its frontmatter: the block's fields as JSON,
/// none when the file opens with no block, and the text after it, byte
/// for byte.
pub(crate) struct Split<'a> {
    pub(crate) fields: Option<Map<String, Value>>,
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
        typed,
        body: &rest[after..],
    })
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

/// A record the board holds now.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    pub(crate) path: String,
    pub(crate) blob: String,
    pub(crate) kind: Option<Kind>,
    pub(crate) subject: String,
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
}

/// Every `handoff/doc/v1` record in the board and its mounts, by path.
pub(crate) fn held(host: &dyn Host) -> Result<Vec<Held>, PluginError> {
    let sql = format!(
        "SELECT logical, blob, body FROM records WHERE type = {} ORDER BY logical",
        literal(HandoffDoc::TYPE)
    );
    let report =
        (host.query(&sql, Limit::ALL)).map_err(|error| refused("query", &error.refusal()))?;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    Ok((report.rows.iter())
        .map(|row| {
            let body: Value = (row[2].as_str())
                .and_then(|body| serde_json::from_str(body).ok())
                .unwrap_or(Value::Null);
            let read = |key: &str| body[key].as_str().map(str::to_owned);
            Held {
                path: text(&row[0]),
                blob: text(&row[1]),
                kind: read("kind").and_then(|kind| named(&kind, &Kind::ALL, Kind::name)),
                subject: read("subject").unwrap_or_default(),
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
        .collect())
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

/// The folder a record of `kind` about `subject` goes in, ending in `/`: a
/// folder beside the subject, which for a file is named as the file
/// without its extension.
pub(crate) fn folder(subject: &str, kind: Kind, role: Option<Role>) -> String {
    let trimmed = subject.trim_end_matches('/');
    let base = [".md", ".json"]
        .iter()
        .find_map(|extension| trimmed.strip_suffix(extension))
        .unwrap_or(trimmed);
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
