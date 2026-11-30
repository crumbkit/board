//! `adopt`: give plain Markdown files the handoff frontmatter where they
//! lie, one commit per file, keeping each body byte for byte. What a flag
//! leaves out comes from frontmatter the file already has, then from where
//! the file lies, then from its first heading. The newest handoff or role
//! state per subject and role becomes current and the rest are superseded
//! by it.

use std::collections::BTreeMap;

use board_ops::{Host, PluginError};
use board_plugin::shape::{BoardPath, Person, Prose, SessionId, Slug, Timestamp};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::doc::{
    Front, GIVEN, Key, actor, carried, held, named, now, order, read, split, superseded,
    unknown_actor,
};
use crate::records::{Kind, Role, Status};
use crate::warn;
use crate::write::{raced, settle};

/// The files to adopt and what to give them.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AdoptInput")]
pub(crate) struct Input {
    /// Each Markdown file to adopt, such as /projects/lead/handoff.md.
    #[schemars(with = "Vec<BoardPath>", length(min = 1))]
    path: Vec<String>,
    /// The kind, when where the files lie does not say it.
    kind: Option<Kind>,
    /// The subject, when where the files lie does not say it.
    #[schemars(with = "Option<BoardPath>")]
    subject: Option<String>,
    /// The role whose handoff or state the files hold.
    role: Option<Role>,
    /// The title, in place of each file's first heading.
    #[schemars(with = "Option<Prose>", length(min = 1))]
    title: Option<String>,
    /// When the files were written, in place of a date in their paths.
    #[schemars(with = "Option<Timestamp>")]
    written: Option<String>,
    /// Print what adopt would write, and write nothing.
    dry_run: Option<bool>,
    /// The session that wrote the files, by its local_ id; an unknown agent
    /// when nothing names the writer.
    #[schemars(with = "Option<SessionId>")]
    session: Option<String>,
    /// The program that wrote the files, such as claude-code.
    #[schemars(with = "Option<Slug>")]
    program: Option<String>,
    /// The person who wrote the files.
    #[schemars(with = "Option<Person>")]
    person: Option<String>,
    /// The name the agent that wrote the files was given.
    #[schemars(with = "Option<Prose>")]
    agent: Option<String>,
}

/// What adopt did, or would do, with each file.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AdoptOutput")]
pub(crate) struct Output {
    dry_run: bool,
    files: Vec<File>,
}

/// One file: its outcome, the frontmatter it gains, and the records its
/// commit marks superseded.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct File {
    path: String,
    outcome: Outcome,
    /// Why the file was skipped; null when it was adopted.
    why: Option<String>,
    /// The frontmatter the file gains; null when it was skipped.
    frontmatter: Option<Map<String, Value>>,
    /// The typed records the file's commit marks superseded by it.
    supersedes: Vec<String>,
    /// What the owner should check before adopting the file: fields moved
    /// into the body, a role only --role gave to a file whose name names a
    /// topic, and a file dated by the call.
    notes: Vec<String>,
    /// The commit that holds the file, or null for a dry run, a skipped
    /// file, or a board that does not commit each put.
    commit: Option<String>,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Outcome {
    Adopted,
    WouldAdopt,
    Skipped,
}

/// A file to adopt and what it gains.
struct Planned {
    path: String,
    blob: String,
    text: String,
    body_at: usize,
    /// The block of frontmatter fields the type has no place for, which
    /// opens the new body.
    carried: String,
    notes: Vec<String>,
    front: Front,
    supersedes: Vec<(String, String)>,
}

/// What a file's path says about it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Inferred {
    pub(crate) kind: Option<Kind>,
    pub(crate) subject: Option<String>,
    pub(crate) role: Option<Role>,
}

pub(crate) fn adopt(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let given: Input = PluginError::read_input("handoff", "adopt", input)?;
    let dry_run = given.dry_run.unwrap_or(false);
    let by = actor(
        host,
        given.session.clone(),
        given.program.clone(),
        given.person.clone(),
        given.agent.clone(),
    )
    .unwrap_or_else(unknown_actor);
    let mut files = Vec::new();
    let mut planned = Vec::new();
    let mut paths = given.path.clone();
    paths.dedup();
    for path in paths {
        match plan(host, &given, &by, &path) {
            Ok(plan) => planned.push(plan),
            Err(why) => {
                warn(
                    host,
                    "handoff::adopt::skipped",
                    format!("adopt skipped {path}: {why}"),
                    &[("path", json!(path))],
                );
                files.push(File {
                    path,
                    outcome: Outcome::Skipped,
                    why: Some(why),
                    frontmatter: None,
                    supersedes: Vec::new(),
                    notes: Vec::new(),
                    commit: None,
                });
            }
        }
    }
    rank(host, &mut planned)?;
    // The current file of each group goes first, so a superseded file never
    // names a record not written yet.
    planned.sort_by_key(|plan| plan.front.status != Status::Current);
    for mut plan in planned {
        let mut commit = None;
        let mut supersedes: Vec<String> = plan
            .supersedes
            .iter()
            .map(|(path, _)| path.clone())
            .collect();
        if !dry_run {
            let text = plan
                .front
                .text(&(plan.carried.clone() + &plan.text[plan.body_at..]));
            let mut lines = vec![json!({"path": plan.path, "expect": plan.blob, "text": text})];
            for (old, _) in &plan.supersedes {
                let (held_text, blob) = read(host, old)?;
                let marked = superseded(&held_text, &plan.path, old)?;
                lines.push(json!({"path": old, "expect": blob, "text": marked}));
            }
            let report = host.put(&lines).map_err(|error| raced(&error, "adopt"))?;
            commit = report.commit.map(|commit| commit.to_string());
            // A write for the same subject and role that committed after
            // this adopt read the records finished its own settling first,
            // so the adopt settles the group too.
            if plan.front.kind.supersedes_by_itself() {
                let settled = settle(host, &plan.front, &plan.path, "adopt")?;
                if let Some(winner) = settled
                    .winner
                    .filter(|_| plan.front.status == Status::Current)
                {
                    plan.notes.push(format!(
                        "another write for its subject and role committed {winner} while adopt \
                         ran, which was newer, so adopt marked this file superseded by it"
                    ));
                }
                supersedes.extend(settled.superseded);
                commit = settled.commit.or(commit);
            }
        }
        files.push(File {
            outcome: if dry_run {
                Outcome::WouldAdopt
            } else {
                Outcome::Adopted
            },
            why: None,
            frontmatter: Some(plan.front.fields()),
            supersedes,
            notes: plan.notes,
            commit,
            path: plan.path,
        });
    }
    let output = Output { dry_run, files };
    Ok(serde_json::to_value(output).expect("the output is plain strings"))
}

/// The fields of `path`'s frontmatter the type has no place for, which
/// adopt moves into the body, warning and noting that it does.
fn moved(
    host: &dyn Host,
    path: &str,
    fields: &Map<String, Value>,
    notes: &mut Vec<String>,
) -> Vec<String> {
    let dropped: Vec<String> = (fields.keys())
        .filter(|key| !GIVEN.contains(&key.as_str()) && key.as_str() != "written")
        .cloned()
        .collect();
    if !dropped.is_empty() {
        let message = format!(
            "its frontmatter held {}, which the type has no field for, so adopt moves them \
             into the body, as written, under the new frontmatter",
            dropped.join(", ")
        );
        warn(
            host,
            "handoff::frontmatter::carried",
            format!("{path}: {message}"),
            &[("path", json!(path)), ("fields", json!(dropped))],
        );
        notes.push(message);
    }
    dropped
}

/// The subject a flag or the file's frontmatter `named`, else the folder
/// where the file lies says, `inferred`. A folder beside a task file, such
/// as /tasks/fix/ beside /tasks/fix.md, is about the file, so the record
/// names the file when the board holds it.
fn subject_for(
    host: &dyn Host,
    named: Option<String>,
    inferred: Option<String>,
) -> Result<String, String> {
    if let Some(subject) = named {
        return Ok(subject);
    }
    let folder = inferred.ok_or("where it lies does not say its subject; pass --subject")?;
    let file = format!("{folder}.md");
    Ok(if read(host, &file).is_ok() {
        file
    } else {
        folder
    })
}

/// What `path` gains, or why it is skipped.
fn plan(
    host: &dyn Host,
    given: &Input,
    by: &board_plugin::shape::Actor,
    path: &str,
) -> Result<Planned, String> {
    let (text, blob) = read(host, path).map_err(|error| error.message)?;
    if !std::path::Path::new(path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
    {
        return Err("it is not a Markdown file".to_owned());
    }
    let parts = split(&text, path).map_err(|error| error.message)?;
    if let Some(typed) = parts.typed {
        return Err(format!("it already has frontmatter of type {typed}"));
    }
    let body_at = text.len() - parts.body.len();
    let fields = parts.fields.clone().unwrap_or_default();
    let mut notes = Vec::new();
    let dropped = moved(host, path, &fields, &mut notes);
    let text_of = |key: &str| fields.get(key).and_then(Value::as_str).map(str::to_owned);
    let inferred = infer(path);
    let kind = (given.kind)
        .or_else(|| text_of("kind").and_then(|kind: String| named(&kind, &Kind::ALL, Kind::name)))
        .or(inferred.kind)
        .ok_or("where it lies does not say its kind; pass --kind")?;
    let subject = subject_for(
        host,
        (given.subject.clone()).or_else(|| text_of("subject")),
        inferred.subject,
    )?;
    let held_role = text_of("role").and_then(|role: String| named(&role, &Role::ALL, Role::name));
    let role = (given.role).or(held_role).or(inferred.role);
    if let Some(flagged) = given
        .role
        .filter(|_| held_role.is_none() && inferred.role.is_none())
        && topical(stem(path))
    {
        notes.push(format!(
            "its role {0} comes from --role {0} alone, and its name {1} may name a topic; \
             check that it is the {0}'s handoff and not a handoff about {1}",
            flagged.name(),
            stem(path)
        ));
    }
    if kind == Kind::RoleState && role.is_none() {
        return Err("a role-state record needs a role; pass --role".to_owned());
    }
    let title = (given.title.clone())
        .or_else(|| text_of("title"))
        .or_else(|| heading(parts.body))
        .unwrap_or_else(|| stem(path).to_owned());
    let written = (given.written.clone())
        .or_else(|| {
            ["written", "updated", "date"]
                .iter()
                .find_map(|key| moment_of(&text_of(key)?))
        })
        .or_else(|| date_in(path));
    let written = written.unwrap_or_else(|| {
        let newest = if kind.supersedes_by_itself() {
            ", which makes it the newest of its subject and role"
        } else {
            ""
        };
        notes.push(format!(
            "it names no date, so adopt dates it by the call{newest}; pass --written to say \
             when it was written"
        ));
        warn(
            host,
            "handoff::adopt::undated",
            format!("{path} names no date, so adopt records it as written now; pass --written to say when"),
            &[("path", json!(path))],
        );
        now(host)
    });
    Ok(Planned {
        path: path.to_owned(),
        blob,
        carried: carried(
            &parts,
            &dropped.iter().map(String::as_str).collect::<Vec<_>>(),
        ),
        notes,
        text,
        body_at,
        front: Front {
            title,
            kind,
            subject,
            role,
            by: by.clone(),
            written,
            status: Status::Current,
            superseded_by: None,
        },
        supersedes: Vec::new(),
    })
}

// When the newest was written, its path, and its place in `planned`
// when it is one of them.
type Newest = (Option<std::time::SystemTime>, String, Option<usize>);
/// Keeps in `newest` the later of what it holds for `key` and this record.
fn consider(
    newest: &mut BTreeMap<Key, Newest>,
    key: Key,
    written: &str,
    path: &str,
    at: Option<usize>,
) {
    let candidate = (order(written), path.to_owned(), at);
    let entry = newest.entry(key).or_insert_with(|| candidate.clone());
    if (&candidate.0, &candidate.1) > (&entry.0, &entry.1) {
        *entry = candidate;
    }
}

/// Makes the newest handoff or role state of each subject and role
/// current, among `planned` and the records the board already holds, and
/// supersedes the rest by it.
fn rank(host: &dyn Host, planned: &mut [Planned]) -> Result<(), PluginError> {
    let holdings = held(host)?;
    // Each record is grouped with the others of the board that holds it,
    // so an adopt never ranks or supersedes a mounted board's record.
    let keys: Vec<Key> = (planned.iter())
        .map(|plan| plan.front.key(&holdings.board_of(&plan.path)))
        .collect();
    let held = holdings.records;
    let mut newest: BTreeMap<Key, Newest> = BTreeMap::new();
    for (at, plan) in planned.iter().enumerate() {
        if plan.front.kind.supersedes_by_itself() {
            consider(
                &mut newest,
                keys[at].clone(),
                &plan.front.written,
                &plan.path,
                Some(at),
            );
        }
    }
    for record in held.iter().filter(|record| record.current()) {
        if let Some(kind) = record.kind.filter(|kind| kind.supersedes_by_itself()) {
            let key = (
                kind,
                record.group.clone(),
                record.role,
                record.board.clone(),
            );
            if newest.contains_key(&key) {
                consider(&mut newest, key, &record.written, &record.path, None);
            }
        }
    }
    for (key, (_, path, at)) in &newest {
        for (plan, planned_key) in planned.iter_mut().zip(&keys) {
            if plan.front.kind.supersedes_by_itself() && planned_key == key && &plan.path != path {
                plan.front.status = Status::Superseded;
                plan.front.superseded_by = Some(path.clone());
            }
        }
        if let Some(at) = at {
            let marked: Vec<(String, String)> = (held.iter())
                .filter(|record| record.current_in(key) && &record.path != path)
                .map(|record| (record.path.clone(), record.blob.clone()))
                .collect();
            planned[*at].supersedes = marked;
        }
    }
    Ok(())
}

/// What where `path` lies says: below a `handoffs/`, `handoff-archive/`,
/// `research/` or `retros/` folder, its kind and the subject above that
/// folder; below `roles/<role>/`, role state; a file named `handoff.md` or
/// `handoff-<date>.md`, a handoff about its folder; a file named for a role,
/// such as `orchestrator.md`, that role's state. A name after `handoff-`
/// that is not a date, such as `handoff-efficiency-20261124.md`, may be a
/// study or a topic, so it says nothing.
pub(crate) fn infer(path: &str) -> Inferred {
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let Some((file, folders)) = segments.split_last() else {
        return Inferred::default();
    };
    let above =
        |at: usize| -> Option<String> { (at > 0).then(|| format!("/{}", folders[..at].join("/"))) };
    for (at, folder) in folders.iter().enumerate().rev() {
        let kind = match *folder {
            "handoffs" | "handoff-archive" => Kind::Handoff,
            "research" => Kind::Research,
            "retros" => Kind::Retro,
            "roles" => {
                let role =
                    (folders.get(at + 1)).and_then(|role| named(role, &Role::ALL, Role::name));
                return Inferred {
                    kind: Some(Kind::RoleState),
                    subject: above(at),
                    role,
                };
            }
            _ => continue,
        };
        return Inferred {
            kind: Some(kind),
            subject: above(at),
            role: None,
        };
    }
    let stem = file.strip_suffix(".md").unwrap_or(file);
    let parent = above(folders.len());
    let dated = |rest: &str| {
        rest.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | 'T' | 'Z'))
            && date_in(rest).is_some()
    };
    if stem == "handoff" || stem.strip_prefix("handoff-").is_some_and(dated) {
        return Inferred {
            kind: Some(Kind::Handoff),
            subject: parent,
            role: None,
        };
    }
    if let Some(role) = named(stem, &Role::ALL, Role::name) {
        return Inferred {
            kind: Some(Kind::RoleState),
            subject: parent,
            role: Some(role),
        };
    }
    Inferred::default()
}

/// Whether a file's name, `stem`, names a topic: a word in it, between
/// `-` or `_`, holds a letter and is no compact time such as
/// `20261125T0047Z`; `handoff` names none.
fn topical(stem: &str) -> bool {
    let stamp = |word: &str| {
        word.strip_suffix('Z')
            .and_then(|word| word.split_once('T'))
            .is_some_and(|(day, time)| {
                [day, time]
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            })
    };
    stem != "handoff"
        && (stem.split(['-', '_']))
            .any(|word| word.chars().any(char::is_alphabetic) && !stamp(word))
}

/// The file's name without its folder or `.md`.
fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name)
}

/// The text of the first `# ` heading in `body`.
pub(crate) fn heading(body: &str) -> Option<String> {
    (body.lines())
        .find_map(|line| line.strip_prefix("# "))
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_owned)
}

/// The moment a frontmatter value such as `updated: 2026-11-20` names, in
/// UTC to the second: an RFC 3339 time at any offset, or a day as
/// [`date_in`] reads one.
pub(crate) fn moment_of(text: &str) -> Option<String> {
    order(text)
        .map(board_model::utc_seconds)
        .or_else(|| date_in(text))
}

/// The last moment `path` names, as `written` holds it: a compact UTC time
/// such as `20261125T0047Z` or `20261125T004748Z`, a day followed by
/// `-HHMM`, such as `2026-11-22-0320`, read as that time in UTC, or a day
/// such as `2026-11-25` or `20261125`, read as its midnight in UTC.
pub(crate) fn date_in(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let digits = |from: usize, count: usize| {
        (from + count <= bytes.len()) && bytes[from..from + count].iter().all(u8::is_ascii_digit)
    };
    let text = |from: usize, count: usize| &path[from..from + count];
    let mut found = None;
    let mut at = 0;
    while at < bytes.len() {
        let boundary = at == 0 || !bytes[at - 1].is_ascii_digit();
        if !boundary {
            at += 1;
            continue;
        }
        let day = if digits(at, 8) && !digits(at + 8, 1) {
            Some((text(at, 4), text(at + 4, 2), text(at + 6, 2), at + 8))
        } else if digits(at, 4)
            && bytes.get(at + 4) == Some(&b'-')
            && digits(at + 5, 2)
            && bytes.get(at + 7) == Some(&b'-')
            && digits(at + 8, 2)
            && !digits(at + 10, 1)
        {
            Some((text(at, 4), text(at + 5, 2), text(at + 8, 2), at + 10))
        } else {
            None
        };
        let Some((year, month, date, end)) = day else {
            at += 1;
            continue;
        };
        let mut clock = ("00", "00", "00");
        let mut next = end;
        let of_day = |from: usize| {
            text(from, 2).parse::<u8>().is_ok_and(|hour| hour < 24)
                && text(from + 2, 2)
                    .parse::<u8>()
                    .is_ok_and(|minute| minute < 60)
        };
        if bytes.get(end) == Some(&b'-') && digits(end + 1, 4) && !digits(end + 5, 1) {
            // A day then `-HHMM`, such as `2026-11-22-0320`.
            if of_day(end + 1) {
                clock = (text(end + 1, 2), text(end + 3, 2), "00");
                next = end + 5;
            }
        } else if bytes.get(end) == Some(&b'T') {
            if digits(end + 1, 6) && bytes.get(end + 7) == Some(&b'Z') {
                clock = (text(end + 1, 2), text(end + 3, 2), text(end + 5, 2));
                next = end + 8;
            } else if digits(end + 1, 4) && bytes.get(end + 5) == Some(&b'Z') {
                clock = (text(end + 1, 2), text(end + 3, 2), "00");
                next = end + 6;
            }
        }
        let moment = format!("{year}-{month}-{date}T{}:{}:{}Z", clock.0, clock.1, clock.2);
        if order(&moment).is_some() {
            found = Some(moment);
        }
        at = next;
    }
    found
}
