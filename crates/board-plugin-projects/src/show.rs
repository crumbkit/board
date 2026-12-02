//! `show`: one project with everything that belongs to it, in sections. A
//! section that another plugin fills is `{unavailable: <code>}` when that
//! plugin's call is refused, and the other sections still return.

mod answers;
mod mounts;
pub(crate) mod tasks;

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Absent, Host, PluginError};
use board_plugin::shape::{Actor, BoardPath, Prose, Ref, Timestamp};
use board_tree::Status as Resolved;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::list::Counts;
use crate::members::{Member, last_activity, members};
use crate::read::{Found, Held, find, projects, question_paths, waiting};
use crate::records::{Project, Status};
use crate::refused;
use answers::AnswerRow;
use mounts::Mount;
use tasks::{TaskRow, details, listed_roots, tally, trees};

/// The project to show.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ShowInput")]
pub(crate) struct Input {
    /// The project's record, such as /projects/board.md; `.md` may be left
    /// out.
    #[schemars(with = "BoardPath")]
    path: String,
}

/// A section's items, or the code of why it could not be filled.
#[derive(Serialize, JsonSchema)]
#[serde(untagged)]
pub(crate) enum Section<T> {
    Items(Vec<T>),
    Unavailable { unavailable: String },
}

impl<T> Section<T> {
    fn from(read: Result<Vec<T>, String>) -> Self {
        read.map_or_else(|unavailable| Self::Unavailable { unavailable }, Self::Items)
    }

    fn items(&self) -> Option<&[T]> {
        match self {
            Self::Items(items) => Some(items),
            Self::Unavailable { .. } => None,
        }
    }
}

/// The project and each section. `changes` and `evals` are unavailable
/// until changes and evals name their project. `workspaces` holds the
/// project joins `places.list` gives, and none for a mounted board's
/// project, which places joins no workspace to.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ShowOutput")]
pub(crate) struct Output {
    project: Shown,
    children: Vec<Named>,
    repositories: Vec<Repository>,
    tasks: Section<TaskRow>,
    /// Each waiting question as `plans.open` gives it.
    questions: Section<Value>,
    decisions: Vec<DecisionRow>,
    answers: Vec<AnswerRow>,
    records: Vec<Other>,
    /// Each project join as `places.list` gives it.
    workspaces: Section<Value>,
    changes: Section<Value>,
    evals: Section<Value>,
    counts: Counts,
    #[schemars(with = "Option<Timestamp>")]
    last_activity: Option<String>,
}

/// The project's stored fields, with each path as a logical path in this
/// board, and what Board reads from its path and its parents: its name, its
/// board, its realm, its ancestors realm first, and its brief.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Shown {
    #[schemars(with = "Ref<Project>")]
    path: String,
    name: String,
    #[schemars(with = "BoardPath")]
    board: String,
    #[schemars(with = "Ref<Project>")]
    realm: String,
    ancestors: Vec<Ancestor>,
    #[schemars(with = "Prose")]
    title: String,
    status: Status,
    #[schemars(with = "Option<Prose>")]
    reason: Option<String>,
    #[schemars(with = "Option<Ref<Project>>")]
    parent: Option<String>,
    #[schemars(with = "Vec<Ref>")]
    repositories: Vec<String>,
    #[schemars(with = "Vec<Ref>")]
    tasks: Vec<String>,
    /// The Markdown after the frontmatter.
    #[schemars(with = "Prose")]
    body: String,
}

/// An enclosing project.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Ancestor {
    #[schemars(with = "Ref<Project>")]
    path: String,
    name: String,
    #[schemars(with = "Prose")]
    title: String,
}

/// A child project, with its open tasks and its waiting questions, each
/// null when the call that counts it is refused.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Named {
    #[schemars(with = "Ref<Project>")]
    path: String,
    name: String,
    #[schemars(with = "Prose")]
    title: String,
    status: Status,
    tasks_open: Option<usize>,
    questions: Option<usize>,
}

/// A repository the project changes: its record and the remote it holds,
/// or null with the reference's code when the record cannot be read, and
/// this board's mounts whose clone follows it.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Repository {
    #[schemars(with = "Ref")]
    path: String,
    remote: Option<String>,
    code: Option<String>,
    mounts: Vec<Mount>,
}

/// A decision in the project's folder, and who decided.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DecisionRow {
    #[schemars(with = "Ref")]
    path: String,
    #[schemars(with = "Option<Prose>")]
    decision: Option<String>,
    decided: Option<String>,
    by: Option<Actor>,
}

/// Another record or Markdown file in the project's folder, with its type,
/// null for Markdown that is no record.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Other {
    #[schemars(with = "Ref")]
    path: String,
    #[serde(rename = "type")]
    kind: Option<String>,
}

/// Where each reference the project makes resolved, by its JSON pointer:
/// its logical path and the code of a reference that is broken.
type Targets = BTreeMap<String, (String, Option<String>)>;

pub(crate) fn show(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { path } = PluginError::read_input("projects", "show", input)?;
    let found = projects(host)?;
    let held = find(&found, &path)?;
    let (ancestors, realm) = found.lineage(&held.path);
    let ancestors = (ancestors.iter())
        .filter_map(|each| found.projects.get(each))
        .map(|each| Ancestor {
            path: each.path.clone(),
            name: each.name.clone(),
            title: each.record.title.clone(),
        })
        .collect();
    let children = named(host, &found, held);
    let (targets, body, remotes) = resolved(host, held)?;
    let mounted = if held.record.repositories.is_empty() {
        Vec::new()
    } else {
        mounts::mounts(host)?
    };
    let at = |field: &str, index: usize, stored: &str| {
        (targets.get(&format!("/{field}/{index}")).cloned())
            .unwrap_or_else(|| (held.logical(stored), None))
    };
    let repositories: Vec<Repository> = (held.record.repositories.iter().enumerate())
        .map(|(index, stored)| {
            let (path, code) = at("repositories", index, stored);
            let remote = remotes.get(&format!("/repositories/{index}")).cloned();
            let mounts = mounts::of(&mounted, remote.as_deref());
            Repository {
                path,
                remote,
                code,
                mounts,
            }
        })
        .collect();
    let roots: Vec<(String, Option<String>)> = (held.record.tasks.iter().enumerate())
        .map(|(index, stored)| at("tasks", index, stored))
        .collect();
    let tasks = Section::from(trees(host, &roots).map(|mut rows| {
        details(host, &mut rows);
        rows
    }));
    let questions = Section::from(waiting(host, held.folder()));
    let waiting_paths = questions.items().map_or_default(question_paths);
    let Folder {
        decisions,
        answers,
        records,
        activity,
    } = folder(host, held, &waiting_paths)?;
    let tallied = tasks.items().map(tally);
    let counts = Counts {
        children: children.len(),
        tasks: roots.len(),
        tasks_open: tallied.map(|(open, _)| open),
        tasks_done: tallied.map(|(_, done)| done),
        questions: questions.items().map(<[Value]>::len),
        decisions: decisions.len(),
        answers: answers.len(),
        records: records.len(),
    };
    let record = &held.record;
    let output = Output {
        project: Shown {
            path: held.path.clone(),
            name: held.name.clone(),
            board: held.board.clone(),
            realm,
            ancestors,
            title: record.title.clone(),
            status: record.status,
            reason: record.reason.clone(),
            parent: held.parent(),
            repositories: repositories.iter().map(|each| each.path.clone()).collect(),
            tasks: roots.iter().map(|(path, _)| path.clone()).collect(),
            body,
        },
        children,
        repositories,
        tasks,
        questions,
        decisions,
        answers,
        records,
        workspaces: workspaces(host, held),
        changes: Section::Unavailable {
            unavailable: "projects::changes::unlinked".to_owned(),
        },
        evals: Section::Unavailable {
            unavailable: "projects::evals::unlinked".to_owned(),
        },
        counts,
        last_activity: activity,
    };
    Ok(serde_json::to_value(output).expect("a shown project is strings, numbers and values"))
}

/// The projects whose parent is `held`, each with its counts.
fn named(host: &dyn Host, found: &Found, held: &Held) -> Vec<Named> {
    (found.children(&held.path).into_iter())
        .map(|child| Named {
            path: child.path.clone(),
            name: child.name.clone(),
            title: child.record.title.clone(),
            status: child.record.status,
            tasks_open: (trees(host, &listed_roots(child)).ok()).map(|rows| tally(&rows).0),
            questions: waiting(host, child.folder()).ok().map(|each| each.len()),
        })
        .collect()
}

/// The project joins of `held` that `places.list` gives, or the code it
/// was refused with. A mounted board's project has none, since places
/// joins a workspace only to a project of this board.
fn workspaces(host: &dyn Host, held: &Held) -> Section<Value> {
    if held.board != "/" {
        return Section::Items(Vec::new());
    }
    let target: board_plugin::Target = "places.list"
        .parse()
        .expect("places.list is <plugin>.<capability>");
    let listed = host.call(&target, &json!({"project": held.name, "all": true}));
    Section::from(
        listed
            .map(|report| (report.output["projects"].as_array().cloned()).unwrap_or_default())
            .map_err(|refusal| refusal.code.as_str().to_owned()),
    )
}

/// The decisions in the project's folder, newest first; its answers,
/// newest first; its other records but the waiting questions, which
/// `waiting` names; and its last activity.
fn folder(host: &dyn Host, held: &Held, waiting: &BTreeSet<String>) -> Result<Folder, PluginError> {
    let mut held_members = members(host, &[held.folder()])?
        .remove(held.folder())
        .unwrap_or_default();
    let activity = last_activity(&held_members);
    held_members.retain(|member| !waiting.contains(&member.path));
    let (mut decided, others): (Vec<Member>, Vec<Member>) =
        held_members.into_iter().partition(Member::is_decision);
    decided.sort_by(|a, b| (&b.utc, &a.path).cmp(&(&a.utc, &b.path)));
    let decisions = (decided.into_iter())
        .map(|member| DecisionRow {
            path: member.path,
            decision: member.decision,
            decided: member.stamp,
            by: member.by,
        })
        .collect();
    let (answers, others) = answers::answers(host, held, others)?;
    let records = (others.into_iter())
        .map(|member| Other {
            path: member.path,
            kind: member.kind,
        })
        .collect();
    Ok(Folder {
        decisions,
        answers,
        records,
        activity,
    })
}

/// What `show` reads of a project's folder.
struct Folder {
    decisions: Vec<DecisionRow>,
    answers: Vec<AnswerRow>,
    records: Vec<Other>,
    activity: Option<String>,
}

/// Where each reference of the project resolved, through one `refs` that
/// also reads each target's `remote`; the project's brief, read through
/// one `get`; and each repository's remote, by pointer.
fn resolved(
    host: &dyn Host,
    held: &Held,
) -> Result<(Targets, String, BTreeMap<String, String>), PluginError> {
    let path: LogicalPath = (held.path.parse())
        .map_err(|_| crate::refusal("projects::project::not_found", held.path.clone(), &[]))?;
    let fields = ["/remote".to_owned()];
    let answers = (host.refs(std::slice::from_ref(&path), Absent::Refuse, &fields))
        .map_err(|error| refused("refs", &error.refusal()))?;
    let mut targets = Targets::new();
    let mut remotes = BTreeMap::new();
    if let Some(Ok(report)) = answers.into_iter().next() {
        for outgoing in report.from.into_iter().filter(|each| !each.link) {
            let code = match &outgoing.status {
                Resolved::Ok => None,
                Resolved::Degraded(code) => Some(code.as_str().to_owned()),
            };
            let remote = (outgoing.fields.and_then(|fielded| fielded.values))
                .and_then(|values| values.into_iter().next())
                .and_then(|(_, value)| value?.as_str().map(str::to_owned));
            if let Some(remote) = remote.filter(|_| code.is_none()) {
                remotes.insert(outgoing.pointer.clone(), remote);
            }
            // `refs` reports each target as the record writes it, within the
            // record's own board, so a mounted board's project gets the
            // mount prefixed to read the target in this board.
            let target = held.logical(outgoing.target.as_str());
            targets.insert(outgoing.pointer, (target, code));
        }
    }
    let read = (host.get_each(std::slice::from_ref(&path)))
        .map_err(|error| refused("get", &error.refusal("get")))?;
    let body = match read.into_iter().next() {
        Some(Ok(report)) => crate::frontmatter::body(&String::from_utf8_lossy(&report.bytes)),
        _ => String::new(),
    };
    Ok((targets, body, remotes))
}
