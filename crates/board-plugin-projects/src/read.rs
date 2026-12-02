//! What `list` and `show` both read: every project in this board and the
//! boards it mounts, each with its name, board and realm, and the members
//! of each project's folder.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::{Host, Limit, PluginError, literal};
use board_plugin::shape::{Record, Ref, TREE_CODES};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};

use crate::records::Project;
use crate::{refusal, refused};

/// The types of the plans records whose times say when a project was last
/// active, and of the decisions `show` lists.
const DECISION: &str = "plans/decision/v1";
const STAMPED: [&str; 5] = [
    "plans/question/v1",
    "plans/question/v2",
    "plans/answer/v1",
    "plans/answer/v2",
    DECISION,
];

/// A project the index reads whole: where it is and what it holds.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    /// Its logical path, such as /repos/notes/projects/team.md.
    pub(crate) path: String,
    /// The slug its file is named for.
    pub(crate) name: String,
    /// The mount of the board that holds it, `/` for this board.
    pub(crate) board: String,
    pub(crate) record: Project,
}

impl Held {
    /// A path the record stores, which names a record in its own board, as
    /// a logical path in this board.
    pub(crate) fn logical(&self, stored: &str) -> String {
        if self.board == "/" {
            stored.to_owned()
        } else {
            format!("{}{stored}", self.board)
        }
    }

    /// The parent's logical path, if the record names one.
    pub(crate) fn parent(&self) -> Option<String> {
        (self.record.parent.as_deref()).map(|parent| self.logical(parent))
    }

    /// The logical path of the folder that holds its members, without a
    /// trailing `/`.
    pub(crate) fn folder(&self) -> &str {
        self.path.strip_suffix(".md").unwrap_or(&self.path)
    }
}

/// A record of the project type that cannot be listed, with Board's code
/// for it, or the plugin's own when Board finds nothing wrong.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unreadable {
    #[schemars(with = "Ref<Project>")]
    pub(crate) path: String,
    pub(crate) code: String,
}

/// Every project, by logical path, and those that cannot be read, with
/// each project's parent and children worked out once.
#[derive(Default)]
pub(crate) struct Found {
    pub(crate) projects: BTreeMap<String, Held>,
    pub(crate) unreadable: Vec<Unreadable>,
    /// Each project's parent, when it names one, by path.
    parents: BTreeMap<String, Option<String>>,
    /// The paths of the projects whose parent is each path.
    children: BTreeMap<String, Vec<String>>,
}

impl Found {
    /// Works out each project's parent and children from `projects`.
    fn indexed(mut self) -> Self {
        self.parents = (self.projects.iter())
            .map(|(path, held)| (path.clone(), held.parent()))
            .collect();
        for (path, parent) in &self.parents {
            if let Some(parent) = parent {
                (self.children.entry(parent.clone()).or_default()).push(path.clone());
            }
        }
        self
    }

    /// The ancestors of the project at `path`, realm first, and its realm.
    pub(crate) fn lineage(&self, path: &str) -> (Vec<String>, String) {
        lineage(&self.parents, path)
    }

    /// The projects whose parent is the one at `path`, by path.
    pub(crate) fn children(&self, path: &str) -> Vec<&Held> {
        (self.children.get(path).into_iter().flatten())
            .filter_map(|child| self.projects.get(child))
            .collect()
    }
}

/// Reads every record of the project type in this board and the boards it
/// mounts, through one query.
pub(crate) fn projects(host: &dyn Host) -> Result<Found, PluginError> {
    let sql = format!(
        "SELECT logical, path, code, body FROM records WHERE type = {} \
         AND logical IS NOT NULL ORDER BY logical",
        literal(Project::TYPE)
    );
    let rows = (host.query(&sql, Limit::ALL))
        .map_err(|error| refused("query", &error.refusal()))?
        .rows;
    let mut found = Found::default();
    for row in &rows {
        let [Value::String(logical), Value::String(path), code, body] = row.as_slice() else {
            continue;
        };
        let code = code.as_str();
        let readable = code.is_none_or(|code| TREE_CODES.contains(&code));
        let record = (body.as_str()).and_then(Project::from_body);
        let place = name_of(path);
        match (place, record) {
            (Some(name), Some(record)) if readable => {
                let held = Held {
                    path: logical.clone(),
                    name: name.to_owned(),
                    board: board_of(logical, path),
                    record,
                };
                found.projects.insert(logical.clone(), held);
            }
            (place, _) => {
                let code = match (code, place) {
                    (Some(code), _) if !readable => code,
                    (_, None) => "projects::project::misplaced",
                    _ => "projects::project::unreadable",
                };
                found.unreadable.push(Unreadable {
                    path: logical.clone(),
                    code: code.to_owned(),
                });
            }
        }
    }
    Ok(found.indexed())
}

/// The project at `path`, or at `path` with `.md` added, else
/// `projects::project::invalid` when Board cannot read it, else
/// `projects::project::not_found`.
pub(crate) fn find<'a>(found: &'a Found, path: &str) -> Result<&'a Held, PluginError> {
    let marked = format!("{path}.md");
    let candidates = [path, marked.as_str()];
    if let Some(held) = (candidates.iter()).find_map(|each| found.projects.get(*each)) {
        return Ok(held);
    }
    if let Some(broken) =
        (found.unreadable.iter()).find(|each| candidates.contains(&each.path.as_str()))
    {
        let mut refused = refusal(
            "projects::project::invalid",
            format!(
                "{} is a project that Board cannot read: {}",
                broken.path, broken.code
            ),
            &[("path", &broken.path), ("code", &broken.code)],
        );
        refused.hint = Some(format!(
            "run `board check {}` to see what is wrong",
            broken.path
        ));
        return Err(refused);
    }
    let mut refused = refusal(
        "projects::project::not_found",
        format!("no project is at {path}"),
        &[("path", path)],
    );
    refused.hint = Some("run `board projects list` for the projects there are".to_owned());
    Err(refused)
}

/// The slug of a project's file, `projects/<name>.md` in its board, or
/// none for a file anywhere else.
pub(crate) fn name_of(path: &str) -> Option<&str> {
    let name = path.strip_prefix("projects/")?.strip_suffix(".md")?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

/// The mount of the board whose file at `path` has the logical path
/// `logical`, `/` for this board.
pub(crate) fn board_of(logical: &str, path: &str) -> String {
    let mount = (logical.strip_suffix(path)).map_or("", |head| head.trim_end_matches('/'));
    if mount.is_empty() {
        "/".to_owned()
    } else {
        mount.to_owned()
    }
}

/// The ancestors of the project at `path` that `parents` reaches, realm
/// first, and its realm: the top of the chain, or the project itself when
/// it names no parent that is a project. A loop of parents is cut at its
/// first path, which is then the realm of every project in or under it.
pub(crate) fn lineage(
    parents: &BTreeMap<String, Option<String>>,
    path: &str,
) -> (Vec<String>, String) {
    let mut chain: Vec<String> = Vec::new();
    let mut at = parents.get(path).cloned().flatten();
    while let Some(parent) = at.take() {
        if !parents.contains_key(&parent) {
            break;
        }
        if parent == path || chain.contains(&parent) {
            // The loop runs from `parent` round to the project that names
            // it, or to `path` itself; it is cut at its first path.
            let from = chain.iter().position(|each| *each == parent);
            let looped = from.map_or(&chain[..], |from| &chain[from..]);
            let first = (looped.iter().map(String::as_str))
                .chain((from.is_none()).then_some(path))
                .min()
                .unwrap_or(path)
                .to_owned();
            chain.reverse();
            return (chain, first);
        }
        at = parents.get(&parent).cloned().flatten();
        chain.push(parent);
    }
    chain.reverse();
    let realm = chain.first().cloned().unwrap_or_else(|| path.to_owned());
    (chain, realm)
}

/// One entry in a project's folder: its path, its type, and the fields
/// `show` and the counts read of it.
#[derive(Clone, Debug)]
pub(crate) struct Member {
    pub(crate) path: String,
    pub(crate) kind: Option<String>,
    pub(crate) decision: Option<String>,
    /// Its `decided`, `answered` or `asked` time, as written.
    pub(crate) stamp: Option<String>,
    /// That time in UTC, to the second.
    pub(crate) utc: Option<String>,
}

/// A plans record's `decision`, its time as written, and that time in UTC.
type Stamped = (Option<String>, Option<String>, Option<String>);

impl Member {
    pub(crate) fn is_decision(&self) -> bool {
        self.kind.as_deref() == Some(DECISION)
    }
}

/// The records and Markdown files in each of `folders`, by folder, read in
/// two queries whatever the number of folders.
pub(crate) fn members(
    host: &dyn Host,
    folders: &[&str],
) -> Result<BTreeMap<String, Vec<Member>>, PluginError> {
    let mut by_folder: BTreeMap<String, Vec<Member>> = (folders.iter())
        .map(|folder| ((*folder).to_owned(), Vec::new()))
        .collect();
    if folders.is_empty() {
        return Ok(by_folder);
    }
    let ranges: Vec<String> = (folders.iter())
        .map(|folder| {
            format!(
                "(logical >= {} AND logical < {})",
                literal(&format!("{folder}/")),
                literal(&format!("{folder}0"))
            )
        })
        .collect();
    let within = ranges.join(" OR ");
    let stamped: Vec<String> = STAMPED.iter().map(|each| literal(each)).collect();
    let entries = format!(
        "SELECT logical, type FROM entries WHERE ({within}) AND logical IS NOT NULL \
         AND (kind = 'record' OR logical GLOB '*.md') ORDER BY logical"
    );
    // SQLite's strftime reads the time with its offset and writes it in
    // UTC to the second, or gives null for text that is no time, so the
    // latest time is the greatest text.
    let fields = format!(
        "SELECT logical, json_extract(body, '$.decision'), stamp, \
         strftime('%Y-%m-%dT%H:%M:%SZ', stamp) FROM (SELECT logical, body, \
         COALESCE(json_extract(body, '$.decided'), json_extract(body, '$.answered'), \
         json_extract(body, '$.asked')) AS stamp FROM records WHERE ({within}) \
         AND type IN ({}) AND logical IS NOT NULL)",
        stamped.join(", ")
    );
    let read = |sql: &str| {
        (host.query(sql, Limit::ALL))
            .map(|report| report.rows)
            .map_err(|error| refused("query", &error.refusal()))
    };
    let mut extra: BTreeMap<String, Stamped> = BTreeMap::new();
    for row in read(&fields)? {
        if let [Value::String(logical), decision, stamp, utc] = row.as_slice() {
            let text = |value: &Value| value.as_str().map(str::to_owned);
            extra.insert(logical.clone(), (text(decision), text(stamp), text(utc)));
        }
    }
    for row in read(&entries)? {
        let [Value::String(logical), kind] = row.as_slice() else {
            continue;
        };
        let Some(folder) = (folders.iter()).find(|folder| {
            (logical.strip_prefix(**folder)).is_some_and(|rest| rest.starts_with('/'))
        }) else {
            continue;
        };
        let (decision, stamp, utc) = extra.remove(logical).unwrap_or_default();
        let member = Member {
            path: logical.clone(),
            kind: kind.as_str().map(str::to_owned),
            decision,
            stamp,
            utc,
        };
        (by_folder.entry((*folder).to_owned()).or_default()).push(member);
    }
    Ok(by_folder)
}

/// The latest of the times the plans records among `members` state, in
/// UTC, or none when none states one that reads as a time.
pub(crate) fn last_activity(members: &[Member]) -> Option<String> {
    members.iter().filter_map(|member| member.utc.clone()).max()
}

/// The most questions `waiting` asks `plans.open` for, its own limit.
const WAITING_LIMIT: usize = 10_000;

/// The code that leaves the questions unavailable when `plans.open` left
/// some out at [`WAITING_LIMIT`].
const TRUNCATED: &str = "projects::questions::truncated";

/// The waiting questions of `plans.open` under `path`, or the code it was
/// refused with, which leaves the questions unavailable.
pub(crate) fn waiting(host: &dyn Host, path: &str) -> Result<Vec<Value>, String> {
    let target: board_plugin::Target = "plans.open"
        .parse()
        .expect("plans.open is <plugin>.<capability>");
    let report = (host.call(&target, &json!({"path": path, "limit": WAITING_LIMIT})))
        .map_err(|refusal| refusal.code.as_str().to_owned())?;
    questions(&report.output)
}

/// The questions of a `plans.open` answer, or [`TRUNCATED`] when it left
/// some out, so a count never reads a part as the whole.
pub(crate) fn questions(output: &Value) -> Result<Vec<Value>, String> {
    if output.get("truncated").and_then(Value::as_bool) == Some(true) {
        return Err(TRUNCATED.to_owned());
    }
    Ok((output.get("questions").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default())
}

/// How many of `questions` sit anywhere under `folder`, as `plans.open`
/// with `folder` as its path counts them.
pub(crate) fn questions_under(questions: &[Value], folder: &str) -> usize {
    let prefix = format!("{folder}/");
    (questions.iter())
        .filter_map(|question| question.get("path").and_then(Value::as_str))
        .filter(|path| path.starts_with(&prefix))
        .count()
}

/// The paths of `questions`.
pub(crate) fn question_paths(questions: &[Value]) -> BTreeSet<String> {
    (questions.iter())
        .filter_map(|question| question.get("path").and_then(Value::as_str))
        .map(str::to_owned)
        .collect()
}
