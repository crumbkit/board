//! What `new`, `edit` and `migrate` check before they write a project:
//! its name is free, its parent is a project of this board's own tree
//! that is not under it, its repositories are repository records, its
//! root tasks are this board's unclaimed v3 tasks without a parent, and a
//! reason comes with paused and dropped alone.

use std::collections::BTreeMap;

use board_model::REPOSITORY_TYPE;
use board_ops::{Host, Limit, PluginError, PutReport, literal};
use board_plugin::shape::Record;
use serde_json::{Value, json};

use crate::read::Found;
use crate::records::{FOLDER, Project, Status, TASK_TYPE};
use crate::{refusal, refused};

/// The folders `new` gives a placeholder file each.
pub(crate) const PLACEHOLDERS: [&str; 5] = ["tasks", "decisions", "questions", "evals", "skills"];

/// A record in this board's own tree: its type and frontmatter.
#[derive(Clone, Debug)]
pub(crate) struct Own {
    pub(crate) kind: Option<String>,
    pub(crate) body: Option<Value>,
}

/// The records of this board's own tree at each of `logicals`, by path.
pub(crate) fn own_records(
    host: &dyn Host,
    logicals: &[String],
) -> Result<BTreeMap<String, Own>, PluginError> {
    if logicals.is_empty() {
        return Ok(BTreeMap::new());
    }
    let listed: Vec<String> = logicals.iter().map(|each| literal(each)).collect();
    let sql = format!(
        "SELECT logical, type, body FROM records WHERE source = 'worktree' \
         AND logical IN ({})",
        listed.join(", ")
    );
    let rows = query(host, &sql)?;
    Ok((rows.into_iter())
        .filter_map(|row| match row.as_slice() {
            [Value::String(logical), kind, body] => Some((
                logical.clone(),
                Own {
                    kind: kind.as_str().map(str::to_owned),
                    body: (body.as_str()).and_then(|body| serde_json::from_str(body).ok()),
                },
            )),
            _ => None,
        })
        .collect())
}

/// Runs `sql` on the index, every row.
pub(crate) fn query(host: &dyn Host, sql: &str) -> Result<Vec<Vec<Value>>, PluginError> {
    (host.query(sql, Limit::ALL))
        .map(|report| report.rows)
        .map_err(|error| refused("query", &error.refusal()))
}

/// The record path of the project `name`.
pub(crate) fn project_path(name: &str) -> String {
    format!("{FOLDER}{name}.md")
}

/// Refuses `name` when this board's own tree holds a project file or a
/// pointer at `/projects/<name>`.
pub(crate) fn free(host: &dyn Host, name: &str) -> Result<(), PluginError> {
    let sql = format!(
        "SELECT path FROM entries WHERE source = 'worktree' AND path IN ({}, {})",
        literal(&format!("projects/{name}.md")),
        literal(&format!("projects/{name}.json"))
    );
    match query(host, &sql)?.first().and_then(|row| row.first()) {
        None => Ok(()),
        Some(held) => {
            let held = format!("/{}", held.as_str().unwrap_or_default());
            let mut refused = refusal(
                "projects::name::taken",
                format!("the project name {name} is taken: {held} is already there"),
                &[("name", name), ("path", &held)],
            );
            refused.hint = Some(format!(
                "choose another name, or look at it with `board get {held}`"
            ));
            Err(refused)
        }
    }
}

/// `given`, a project's name or record path, as the record path of a
/// project in this board's own tree; refused as `projects::parent::not_found`
/// when no such project is there, and as `projects::parent::cycle` when it
/// is `under` or lies under it.
pub(crate) fn parent(
    found: &Found,
    given: &str,
    under: Option<&str>,
) -> Result<String, PluginError> {
    let path = if given.contains('/') {
        format!("{}.md", given.strip_suffix(".md").unwrap_or(given))
    } else {
        project_path(given)
    };
    let held = found.projects.get(&path).filter(|held| held.board == "/");
    if held.is_none() {
        let mut refused = refusal(
            "projects::parent::not_found",
            format!("{given} is not a project in this board's own tree"),
            &[("parent", given)],
        );
        refused.hint = Some("run `board projects list` for the projects there are".to_owned());
        return Err(refused);
    }
    if let Some(under) = under {
        let (ancestors, _) = found.lineage(&path);
        if path == under || ancestors.iter().any(|each| each == under) {
            return Err(refusal(
                "projects::parent::cycle",
                format!("{path} is {under} or a project under it, so it cannot be its parent"),
                &[("parent", &path), ("path", under)],
            ));
        }
    }
    Ok(path)
}

/// Refuses each of `paths` that is not a repository record in this
/// board's own tree.
pub(crate) fn repositories(host: &dyn Host, paths: &[String]) -> Result<(), PluginError> {
    let held = own_records(host, paths)?;
    for path in paths {
        let kind = held.get(path).and_then(|own| own.kind.as_deref());
        if kind != Some(REPOSITORY_TYPE) {
            let mut refused = refusal(
                "projects::repository::wrong_type",
                format!(
                    "{path} is not a {REPOSITORY_TYPE} record in this board's own tree; it is {}",
                    kind.unwrap_or("no record")
                ),
                &[("path", path)],
            );
            refused.hint = Some(
                "name a record under /repositories/, such as /repositories/crumbkit/board"
                    .to_owned(),
            );
            return Err(refused);
        }
    }
    Ok(())
}

/// Refuses each of `paths` that is not a root task a project can list: a
/// `tasks/task/v3` task in this board's own tree with no `parent`, which
/// no project but `owner` lists.
pub(crate) fn root_tasks(
    host: &dyn Host,
    found: &Found,
    paths: &[String],
    owner: Option<&str>,
) -> Result<(), PluginError> {
    let held = own_records(host, paths)?;
    for path in paths {
        let own = held.get(path);
        let why = match own {
            None => Some("it is no record in this board's own tree".to_owned()),
            Some(own) if own.kind.as_deref() != Some(TASK_TYPE) => Some(format!(
                "it is {}, not {TASK_TYPE}",
                own.kind.as_deref().unwrap_or("no record")
            )),
            Some(own) if (own.body.as_ref()).is_some_and(|body| body.get("parent").is_some()) => {
                Some("it has a parent, so it is not the root of a tree".to_owned())
            }
            Some(_) => (found.projects.values())
                .find(|held| {
                    held.board == "/"
                        && Some(held.path.as_str()) != owner
                        && held.record.tasks.contains(path)
                })
                .map(|held| format!("{} already lists it", held.path)),
        };
        if let Some(why) = why {
            let mut refused = refusal(
                "projects::task::unfit",
                format!("{path} cannot be a root task of this project: {why}"),
                &[("path", path), ("why", &why)],
            );
            refused.hint = Some(
                "name a tasks/task/v3 task in this board's own tree with no parent that no \
                 other project lists"
                    .to_owned(),
            );
            return Err(refused);
        }
    }
    Ok(())
}

/// The reason a project with `status` keeps: `reason`, which paused and
/// dropped require and the others refuse, as `projects::status::reason`.
pub(crate) fn reason(
    status: Status,
    reason: Option<String>,
) -> Result<Option<String>, PluginError> {
    let needs = matches!(status, Status::Paused | Status::Dropped);
    let reason = reason.filter(|reason| !reason.trim().is_empty());
    let named = serde_json::to_value(status).expect("a status is a string");
    let named = named.as_str().unwrap_or_default();
    match (needs, reason) {
        (true, None) => {
            let mut refused = refusal(
                "projects::status::reason",
                format!("a {named} project needs a reason"),
                &[("status", named)],
            );
            refused.hint = Some(format!(
                "give it with --reason, such as --status {named} --reason '<why>'"
            ));
            Err(refused)
        }
        (false, Some(_)) => {
            let mut refused = refusal(
                "projects::status::reason",
                format!("a {named} project takes no reason; only paused and dropped do"),
                &[("status", named)],
            );
            refused.hint = Some("leave out --reason".to_owned());
            Err(refused)
        }
        (_, reason) => Ok(reason),
    }
}

/// Writes `lines` in one commit, or refuses with Board's code.
pub(crate) fn put(host: &dyn Host, lines: &[Value]) -> Result<PutReport, PluginError> {
    (host.put(lines)).map_err(|error| refused("put --batch", &error.refusal()))
}

/// The line that writes `text` at `path`, which must hold `expect`, a blob,
/// or nothing.
pub(crate) fn text_line(path: &str, expect: Option<&str>, text: &str) -> Value {
    json!({"path": path, "expect": expect.unwrap_or("none"), "text": text})
}

/// The frontmatter fields of a project record, in the order it writes
/// them.
pub(crate) fn fields(
    title: &str,
    status: Status,
    reason: Option<&str>,
    parent: Option<&str>,
    repositories: &[String],
    tasks: &[String],
) -> Vec<(&'static str, Value)> {
    let mut fields = vec![
        ("$type", json!(Project::TYPE)),
        ("title", json!(title)),
        ("status", json!(status)),
    ];
    let optional = [
        ("reason", reason.map(|reason| json!(reason))),
        ("parent", parent.map(|parent| json!(parent))),
        (
            "repositories",
            (!repositories.is_empty()).then(|| json!(repositories)),
        ),
        ("tasks", (!tasks.is_empty()).then(|| json!(tasks))),
    ];
    fields.extend(
        optional
            .into_iter()
            .filter_map(|(key, value)| Some((key, value?))),
    );
    fields
}
