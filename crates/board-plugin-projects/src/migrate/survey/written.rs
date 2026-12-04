//! Which project in this board's own tree a run of migrate wrote for each
//! far project task before it stopped short of the notes repository's
//! commit, and which project of the owner's shares a far task's name or
//! title. A project holds no far id, so the evidence is what apply writes:
//! a project whose name is the task's file name as a slug, alone or with a
//! `-<n>` suffix, whose title is the task's, which lists no root task and
//! whose brief is the task's body.

use std::collections::{BTreeMap, BTreeSet};

use board_ops::{Host, PluginError};

use super::ProjectTask;
use crate::migrate::propose::{slug, stem};
use crate::write::project_path;

/// For each far task by path, the project migrate wrote for it, and the
/// project of the owner's that shares its name or title.
#[derive(Debug, Default)]
pub(super) struct Written {
    pub(super) recorded: BTreeMap<String, String>,
    pub(super) collides: BTreeMap<String, String>,
}

/// What `tasks`' far tasks have in this board's own projects, whose root
/// tasks `listed` and titles `titles` give by name.
pub(super) fn written(
    host: &dyn Host,
    tasks: &[ProjectTask],
    listed: &BTreeMap<String, Vec<String>>,
    titles: &BTreeMap<String, String>,
) -> Result<Written, PluginError> {
    let same_title = |name: &str, task: &ProjectTask| {
        task.text("title")
            .is_some_and(|title| titles.get(name).map(String::as_str) == Some(title))
    };
    // Each far task with the projects that share its name, alone or with a
    // number, or its title.
    let candidates: Vec<(&ProjectTask, String, Vec<&str>)> = (tasks.iter())
        .filter(|task| task.repo != "/")
        .filter_map(|task| {
            let stem = slug(stem(&task.path));
            let names: Vec<&str> = (listed.keys())
                .filter(|name| numbered(name, &stem) || same_title(name, task))
                .map(String::as_str)
                .collect();
            (!names.is_empty()).then_some((task, stem, names))
        })
        .collect();
    let mut paths: BTreeSet<String> = BTreeSet::new();
    for (task, _, names) in &candidates {
        paths.insert(task.path.clone());
        paths.extend(names.iter().map(|name| project_path(name)));
    }
    let bodies = bodies(host, &paths.iter().map(String::as_str).collect())?;
    let mut written = Written::default();
    for (task, stem, names) in &candidates {
        let brief = brief(task, bodies.get(&task.path));
        let wrote = names.iter().find(|name| {
            numbered(name, stem)
                && same_title(name, task)
                && listed.get(**name).is_some_and(Vec::is_empty)
                && (bodies.get(&project_path(name))).is_some_and(|body| body.trim() == brief.trim())
        });
        if let Some(name) = wrote {
            written
                .recorded
                .insert(task.path.clone(), (*name).to_owned());
        }
    }
    // A project migrate wrote for another far task is not the owner's.
    let theirs: BTreeSet<&str> = written.recorded.values().map(String::as_str).collect();
    for (task, stem, names) in &candidates {
        if written.recorded.contains_key(&task.path) {
            continue;
        }
        let shared = names.iter().find(|name| {
            !theirs.contains(**name) && (**name == stem.as_str() || same_title(name, task))
        });
        if let Some(name) = shared {
            written
                .collides
                .insert(task.path.clone(), (*name).to_owned());
        }
    }
    Ok(written)
}

/// Whether `name` is `stem`, alone or with a `-<n>` suffix.
fn numbered(name: &str, stem: &str) -> bool {
    name == stem
        || (name.strip_prefix(stem))
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// The brief apply writes for the far task `task` whose body is `body`:
/// the body, or `# <title>` when it is empty.
fn brief(task: &ProjectTask, body: Option<&String>) -> String {
    match body {
        Some(body) if !body.trim().is_empty() => body.clone(),
        _ => format!("\n# {}\n", task.text("title").unwrap_or_default()),
    }
}

/// The Markdown body of each record in `paths`, by path; a path Board
/// cannot read is left out.
pub(crate) fn bodies(
    host: &dyn Host,
    paths: &BTreeSet<&str>,
) -> Result<BTreeMap<String, String>, PluginError> {
    let parsed: Vec<board_model::LogicalPath> =
        paths.iter().filter_map(|path| path.parse().ok()).collect();
    if parsed.is_empty() {
        return Ok(BTreeMap::new());
    }
    let answers =
        (host.get_each(&parsed)).map_err(|error| crate::refused("get", &error.refusal("get")))?;
    Ok((parsed.iter().zip(answers))
        .filter_map(|(path, answer)| {
            let report = answer.ok()?;
            Some((
                path.to_string(),
                crate::frontmatter::body(&String::from_utf8_lossy(&report.bytes)),
            ))
        })
        .collect())
}
