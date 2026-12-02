//! What `migrate` reads of the board before it proposes or applies: the
//! v2 project tasks of this board's own tree and of the notes repositories
//! it mounts directly, the folders under /projects/ with no project record,
//! the pointers there, every typed reference those repositories' records
//! make, the keeper map's projects and the stand-in tasks already written.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Absent, Host, PluginError, literal};
use board_repos::Repo;
use serde_json::Value;

use crate::records::FOLDER;
use crate::refused;
use crate::write::query;

/// Where the keeper map's newest reading lives.
pub(crate) const KEEPER_MAP: &str = "/projects/keeper/map/latest";

/// A v2 project task.
#[derive(Clone, Debug)]
pub(crate) struct ProjectTask {
    pub(crate) path: String,
    /// The root of the repository that holds it, `/` for this board's own
    /// tree.
    pub(crate) repo: String,
    pub(crate) blob: String,
    pub(crate) record: Value,
    pub(crate) id: Option<String>,
}

impl ProjectTask {
    pub(crate) fn text(&self, field: &str) -> Option<&str> {
        self.record.get(field).and_then(Value::as_str)
    }

    /// The task's `parent`, as a logical path in this board.
    pub(crate) fn parent(&self) -> Option<String> {
        self.text("parent")
            .map(|parent| logical_in(&self.repo, parent))
    }
}

/// A typed reference: the record that makes it, its type and blob, the
/// JSON pointer it sits at, and its target as a logical path in this
/// board.
#[derive(Clone, Debug)]
pub(crate) struct Reference {
    pub(crate) record: String,
    pub(crate) kind: Option<String>,
    pub(crate) pointer: String,
    pub(crate) target: String,
}

/// A pointer at `/projects/<name>`: its logical path and where it leads.
#[derive(Clone, Debug)]
pub(crate) struct Pointed {
    pub(crate) path: String,
    pub(crate) target: String,
}

/// What `migrate` read.
#[derive(Debug)]
pub(crate) struct Survey {
    /// This board's own tree, then each notes repository it mounts
    /// directly.
    pub(crate) repos: Vec<Repo>,
    pub(crate) tasks: Vec<ProjectTask>,
    /// The folder names under /projects/ in this board's own tree that
    /// hold a record and have no project record and no pointer.
    pub(crate) folders: BTreeSet<String>,
    /// The names of this board's own projects.
    pub(crate) projects: BTreeSet<String>,
    pub(crate) pointers: Vec<Pointed>,
    pub(crate) references: Vec<Reference>,
    /// Each keeper map project's folder name and the tasks it lists.
    pub(crate) keeper: Vec<(String, Vec<String>)>,
    /// The stand-in task in this board's own tree for each far id.
    pub(crate) stand_ins: BTreeMap<String, String>,
    /// The root tasks each of this board's own projects lists, by name.
    pub(crate) listed: BTreeMap<String, Vec<String>>,
    /// Each of this board's own projects' titles, by name.
    pub(crate) titles: BTreeMap<String, String>,
}

impl Survey {
    pub(crate) fn read(host: &dyn Host) -> Result<Self, PluginError> {
        let repos = super::roots(host)?;
        let roots: BTreeSet<String> = repos.iter().map(|repo| repo.root.clone()).collect();
        let listed = listed(host)?;
        let projects = names(
            host,
            "SELECT path FROM entries WHERE source = 'worktree' AND path GLOB 'projects/*.md'",
            ".md",
        )?;
        let pointed = names(
            host,
            "SELECT path FROM entries WHERE source = 'worktree' AND kind = 'pointer' AND path GLOB 'projects/*.json'",
            ".json",
        )?;
        Ok(Self {
            tasks: tasks(host, &roots)?,
            folders: folders(host, &projects, &pointed)?,
            pointers: pointers(host, &pointed)?,
            references: references(host, &roots)?,
            keeper: keeper(host)?,
            stand_ins: stand_ins(host)?,
            listed: listed.0,
            titles: listed.1,
            projects,
            repos,
        })
    }

    /// The stand-in in this board's own tree for the far project task
    /// `task`, when one stands for its id.
    pub(crate) fn stand_in(&self, task: &ProjectTask) -> Option<&str> {
        if task.repo == "/" {
            return None;
        }
        let id = task.id.as_ref()?;
        self.stand_ins.get(id).map(String::as_str)
    }

    /// The project in this board's own tree that lists the far task
    /// `task`'s stand-in, by name, with whether it is the task's own: its
    /// name is the task's file name as a slug, alone or with a `-<n>`
    /// suffix, or its title is the task's. Migrate writes such a project
    /// in a run that stopped before the notes repository's commit; any
    /// other project that lists the stand-in is the owner's.
    fn listing(&self, task: &ProjectTask) -> Option<(&str, bool)> {
        let stand_in = self.stand_in(task)?;
        let (name, _) =
            (self.listed.iter()).find(|(_, tasks)| tasks.iter().any(|each| each == stand_in))?;
        let stem = super::propose::slug(super::propose::stem(&task.path));
        let suffixed = (name.strip_prefix(&stem))
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
        let titled =
            (self.titles.get(name)).is_some_and(|title| Some(title.as_str()) == task.text("title"));
        Some((name.as_str(), *name == stem || suffixed || titled))
    }

    /// The name of the project that a run of migrate wrote for the far
    /// task `task` before it stopped short of the notes repository's
    /// commit. None for any other task.
    pub(crate) fn recorded(&self, task: &ProjectTask) -> Option<&str> {
        self.listing(task)
            .and_then(|(name, own)| own.then_some(name))
    }

    /// The name of a project of the owner's that lists the far task
    /// `task`'s stand-in among its own root tasks.
    pub(crate) fn listed_elsewhere(&self, task: &ProjectTask) -> Option<&str> {
        self.listing(task)
            .and_then(|(name, own)| (!own).then_some(name))
    }

    /// The name of the project in this board's own tree that lists `path`
    /// as a root task.
    pub(crate) fn project_listing(&self, path: &str) -> Option<&str> {
        (self.listed.iter())
            .find(|(_, tasks)| tasks.iter().any(|each| each == path))
            .map(|(name, _)| name.as_str())
    }

    /// The references whose target is `path`, written with or without
    /// its `.md`.
    pub(crate) fn naming<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a Reference> + 'a {
        let bare = path.strip_suffix(".md");
        (self.references.iter())
            .filter(move |each| each.target == path || Some(each.target.as_str()) == bare)
    }
}

/// `stored`, a path a record of the repository at `root` writes, as a
/// logical path in this board.
pub(crate) fn logical_in(root: &str, stored: &str) -> String {
    if root == "/" {
        stored.to_owned()
    } else {
        format!("{root}{stored}")
    }
}

/// The root of the repository whose file at `path` has the logical path
/// `logical`, `/` for this board's own tree.
fn root_of(logical: &str, path: &str) -> String {
    let file = path.strip_suffix(".json").unwrap_or(path);
    let root = logical
        .strip_suffix(&format!("/{file}"))
        .unwrap_or_default();
    if root.is_empty() {
        "/".to_owned()
    } else {
        root.to_owned()
    }
}

/// The slug each path `sql` selects names under projects/, without
/// `suffix`.
fn names(host: &dyn Host, sql: &str, suffix: &str) -> Result<BTreeSet<String>, PluginError> {
    Ok((query(host, sql)?.into_iter())
        .filter_map(|row| row.first()?.as_str().map(str::to_owned))
        .filter_map(|path| {
            let name = path.strip_prefix("projects/")?.strip_suffix(suffix)?;
            (!name.contains('/')).then(|| name.to_owned())
        })
        .collect())
}

fn tasks(host: &dyn Host, roots: &BTreeSet<String>) -> Result<Vec<ProjectTask>, PluginError> {
    let sql = "SELECT logical, path, blob, body, id FROM records WHERE type = 'tasks/task/v2' \
               AND logical IS NOT NULL AND json_extract(body, '$.kind') = 'project' \
               ORDER BY logical";
    Ok((query(host, sql)?.into_iter())
        .filter_map(|row| match row.as_slice() {
            [
                Value::String(logical),
                Value::String(path),
                Value::String(blob),
                Value::String(body),
                id,
            ] => {
                let repo = root_of(logical, path);
                roots.contains(&repo).then(|| ProjectTask {
                    path: logical.clone(),
                    repo,
                    blob: blob.clone(),
                    record: serde_json::from_str(body).unwrap_or(Value::Null),
                    id: id.as_str().map(str::to_owned),
                })
            }
            _ => None,
        })
        .collect())
}

fn folders(
    host: &dyn Host,
    projects: &BTreeSet<String>,
    pointed: &BTreeSet<String>,
) -> Result<BTreeSet<String>, PluginError> {
    let sql = "SELECT DISTINCT logical FROM records WHERE source = 'worktree' \
               AND logical GLOB '/projects/*/*'";
    Ok((query(host, sql)?.into_iter())
        .filter_map(|row| row.first()?.as_str().map(str::to_owned))
        .filter_map(|logical| Some(logical.strip_prefix(FOLDER)?.split('/').next()?.to_owned()))
        .filter(|name| !projects.contains(name) && !pointed.contains(name))
        .collect())
}

/// Each pointer at `/projects/<name>` with where `refs` says it leads.
fn pointers(host: &dyn Host, pointed: &BTreeSet<String>) -> Result<Vec<Pointed>, PluginError> {
    let listed: Vec<String> = (pointed.iter())
        .map(|name| literal(&format!("projects/{name}.json")))
        .collect();
    if listed.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT logical FROM entries WHERE source = 'worktree' AND path IN ({}) \
         ORDER BY logical",
        listed.join(", ")
    );
    let paths: Vec<LogicalPath> = (query(host, &sql)?.into_iter())
        .filter_map(|row| row.first()?.as_str()?.parse().ok())
        .collect();
    let answers = (host.refs(&paths, Absent::Refuse, &[]))
        .map_err(|error| refused("refs", &error.refusal()))?;
    Ok((paths.into_iter().zip(answers))
        .filter_map(|(path, answer)| {
            let path = path.to_string();
            let target = answer.ok()?.display.to_string();
            (target != path).then_some(Pointed { path, target })
        })
        .collect())
}

/// Every typed reference the records of the repositories at `roots` make.
fn references(host: &dyn Host, roots: &BTreeSet<String>) -> Result<Vec<Reference>, PluginError> {
    let sql = "SELECT e.logical, e.path, e.type, f.pointer, f.target FROM entries e \
               JOIN refs f ON f.record = e.blob AND f.schema = e.schema \
               WHERE e.kind = 'record' AND e.logical IS NOT NULL ORDER BY e.logical, f.ordinal";
    Ok((query(host, sql)?.into_iter())
        .filter_map(|row| match row.as_slice() {
            [
                Value::String(logical),
                Value::String(path),
                kind,
                Value::String(pointer),
                Value::String(target),
            ] => {
                let root = root_of(logical, path);
                roots.contains(&root).then(|| Reference {
                    record: logical.clone(),
                    kind: kind.as_str().map(str::to_owned),
                    pointer: pointer.clone(),
                    target: logical_in(&root, target),
                })
            }
            _ => None,
        })
        .collect())
}

/// Each project of the keeper map at [`KEEPER_MAP`]: its `id`, which
/// names its folder under /projects/, and its `task` and `tasks`.
fn keeper(host: &dyn Host) -> Result<Vec<(String, Vec<String>)>, PluginError> {
    let sql = format!(
        "SELECT body FROM records WHERE source = 'worktree' AND logical = {} \
         AND type = 'keeper/map/v1'",
        literal(KEEPER_MAP)
    );
    let Some(body) =
        (query(host, &sql)?.into_iter()).find_map(|row| row.first()?.as_str().map(str::to_owned))
    else {
        return Ok(Vec::new());
    };
    let map: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    Ok((map
        .get("projects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten())
    .filter_map(|project| {
        let id = project.get("id")?.as_str()?.to_owned();
        let named = (project.get("task").into_iter())
            .chain(
                project
                    .get("tasks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten(),
            )
            .filter_map(|task| task.as_str().map(str::to_owned))
            .collect();
        Some((id, named))
    })
    .collect())
}

/// The v3 task in this board's own tree that stands for each far id,
/// through its foreign reference.
fn stand_ins(host: &dyn Host) -> Result<BTreeMap<String, String>, PluginError> {
    let sql = "SELECT t.logical, json_extract(f.body, '$.id') FROM records t \
               JOIN records f ON f.logical = json_extract(t.body, '$.stands_for') \
               WHERE t.source = 'worktree' AND t.type = 'tasks/task/v3' \
               AND f.source = 'worktree' AND f.type = 'foreign/ref/v1' ORDER BY t.logical";
    let mut found = BTreeMap::new();
    for row in query(host, sql)? {
        if let [Value::String(task), Value::String(id)] = row.as_slice() {
            found.entry(id.clone()).or_insert_with(|| task.clone());
        }
    }
    Ok(found)
}

/// The root tasks and the title of each project in this board's own
/// tree, by name.
fn listed(host: &dyn Host) -> Result<Named, PluginError> {
    let sql = "SELECT logical, json_extract(body, '$.tasks'), json_extract(body, '$.title') \
               FROM records WHERE source = 'worktree' AND type = 'projects/project/v1' \
               AND logical GLOB '/projects/*.md'";
    let (mut tasks_by, mut titles) = (BTreeMap::new(), BTreeMap::new());
    for row in query(host, sql)? {
        let [Value::String(logical), tasks, title] = row.as_slice() else {
            continue;
        };
        let Some(name) = (logical.strip_prefix(FOLDER)).and_then(|rest| rest.strip_suffix(".md"))
        else {
            continue;
        };
        let tasks: Vec<String> = (tasks.as_str())
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        tasks_by.insert(name.to_owned(), tasks);
        if let Some(title) = title.as_str() {
            titles.insert(name.to_owned(), title.to_owned());
        }
    }
    Ok((tasks_by, titles))
}

/// Each project's root tasks and each project's title, by name.
type Named = (BTreeMap<String, Vec<String>>, BTreeMap<String, String>);
