//! `board where`: the folder a kind of record goes in, and the one command
//! that writes it in this board (docs/commands/where.md).

use std::path::Path;

use board_model::{LogicalPath, RecordType, parse_json};
use board_plugin::DiscoveryError;
use board_search::fields::TYPES;
use serde_json::Value;

use crate::board::Board;
use crate::query::{QueryError, retried};
use crate::search::literal;

/// The placeholder a project fills.
const PROJECT: &str = "project";

/// Where a kind of record goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placed {
    /// The kind names no type, such as `handoff`, or none whose schema this
    /// board holds, which `prefix` then names.
    Untyped {
        prefix: Option<String>,
        /// The search that finds records of the kind by its name.
        search: String,
    },
    /// The kind's newest type in this board.
    Typed {
        record_type: RecordType,
        /// The type's `x-board-folder`, with each placeholder filled that
        /// could be; none when the schema declares no folder.
        folder: Option<String>,
        /// The placeholders `folder` still holds, such as `project`.
        unfilled: Vec<String>,
        /// The nearest project folders, when `{project}` is unfilled.
        projects: Vec<String>,
        /// The enabled plugin and capability that write the type, when one
        /// declares it in its `_meta.writes`.
        writer: Option<(String, String)>,
        /// The one command that writes it.
        command: String,
    },
}

/// What `where` found for a kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhereReport {
    pub kind: String,
    pub placed: Placed,
}

/// Why `where` could not answer.
#[derive(Debug, thiserror::Error)]
pub enum WhereError {
    #[error(transparent)]
    Query(#[from] QueryError),
    #[error(transparent)]
    Plugins(#[from] DiscoveryError),
}

impl WhereError {
    pub fn refusal(&self) -> board_model::Refusal {
        match self {
            Self::Query(error) => error.refusal(),
            Self::Plugins(error) => {
                board_model::Refusal::new(error.code(), error, &board_model::Fields::default())
            }
        }
    }
}

impl Board {
    /// Where a record of `kind` goes: a short type name such as `decision`,
    /// a type such as `plans/decision/v1`, or a type without its version.
    /// `{project}` is filled from `project`, or else from the checkout this
    /// run started in when `/projects/<its mount's name>` holds anything.
    /// The command is the enabled plugin capability whose `_meta.writes`
    /// names the type, from the plugins built in and those in `plugins`.
    ///
    /// # Errors
    ///
    /// Fails when the index or the plugins cannot be read.
    pub fn place(
        &self,
        kind: &str,
        project: Option<&str>,
        plugins: Option<&Path>,
        cache: Option<&Path>,
    ) -> Result<WhereReport, WhereError> {
        let report = |placed| WhereReport {
            kind: kind.to_owned(),
            placed,
        };
        let untyped = |prefix: Option<String>| Placed::Untyped {
            prefix,
            search: format!("board search '{}'", kind.replace('\'', r"'\''")),
        };
        let Some(prefix) = prefix_of(kind) else {
            return Ok(report(untyped(None)));
        };
        let (view, newest, held) = retried(|| {
            let (view, _) = self.decided(cache)?;
            let newest = self.newest(&view, &prefix)?;
            let held = match project {
                Some(_) => None,
                None => self.checkout_project(&view)?,
            };
            Ok((view, newest, held))
        })?;
        let Some(record_type) = newest else {
            return Ok(report(untyped(Some(prefix))));
        };
        let declared = self.declared_by(&record_type);
        let project = project.map(str::to_owned).or(held);
        let (folder, unfilled) = match &declared {
            Some(declared) => {
                let (folder, unfilled) = fill(declared, project.as_deref());
                (Some(folder), unfilled)
            }
            None => (None, Vec::new()),
        };
        let projects = if unfilled.iter().any(|name| name == PROJECT) {
            let hint = self.started_in().map(|started| {
                let mount = started.mount.to_string();
                mount.rsplit('/').next().unwrap_or_default().to_owned()
            });
            self.nearest_projects(&view, hint.as_deref().unwrap_or_default())?
        } else {
            Vec::new()
        };
        let writer = self.writer(&record_type, plugins)?;
        let command = command(writer.as_ref(), folder.as_deref(), &unfilled);
        Ok(report(Placed::Typed {
            record_type,
            folder,
            unfilled,
            projects,
            writer,
            command,
        }))
    }

    /// The newest version of the types `prefix` starts, such as
    /// `plans/decision/`, whose schema this board holds.
    fn newest(
        &self,
        view: &board_index::View,
        prefix: &str,
    ) -> Result<Option<RecordType>, QueryError> {
        let pattern = format!(".board/types/{prefix}v%");
        let sql = format!(
            "SELECT path FROM entries WHERE source = 'worktree' AND kind = 'schema' \
             AND path LIKE {}",
            literal(&pattern)
        );
        let report = self.run(view, None, &sql, crate::query::MAX_LIMIT, None)?;
        let newest = (report.rows.iter())
            .filter_map(|row| RecordType::of_schema(row.first()?.as_str()?))
            .filter(|record_type| record_type.as_str().starts_with(prefix))
            .max_by_key(version);
        Ok(newest)
    }

    /// The name of the mount the run started in, when `/projects/<name>`
    /// holds anything.
    fn checkout_project(&self, view: &board_index::View) -> Result<Option<String>, QueryError> {
        let Some(started) = self.started_in() else {
            return Ok(None);
        };
        let mount = started.mount.to_string();
        let name = mount.rsplit('/').next().unwrap_or_default().to_owned();
        let held = self.children(view, "/projects")?.contains(&name);
        Ok(held.then_some(name))
    }

    /// The three project folders whose names are fewest edits from `hint`.
    fn nearest_projects(
        &self,
        view: &board_index::View,
        hint: &str,
    ) -> Result<Vec<String>, QueryError> {
        let mut names = self.children(view, "/projects")?;
        names.sort_by_cached_key(|name| (strsim::levenshtein(hint, name), name.clone()));
        Ok((names.into_iter().take(crate::about::NEAREST))
            .map(|name| format!("/projects/{name}"))
            .collect())
    }

    /// The `x-board-folder` `record_type`'s schema declares in this board.
    fn declared_by(&self, record_type: &RecordType) -> Option<String> {
        let path = LogicalPath::of_physical(&record_type.schema_path()).ok()?;
        let read = self.get(&path).ok()?;
        let schema: Value = parse_json(&read.bytes).ok()?;
        Some(schema.get("x-board-folder")?.as_str()?.to_owned())
    }

    /// The first enabled plugin, in name order, with a capability that
    /// declares it writes `record_type`.
    fn writer(
        &self,
        record_type: &RecordType,
        plugins: Option<&Path>,
    ) -> Result<Option<(String, String)>, DiscoveryError> {
        let found = self.plugin_find(plugins, None, &[])?;
        Ok((found.plugins.iter())
            .filter(|plugin| plugin.enabled)
            .find_map(|plugin| {
                let capability = (plugin.manifest.capabilities.iter())
                    .find(|capability| capability.writes().any(|t| t == record_type.as_str()))?;
                Some((
                    plugin.manifest.name.as_str().to_owned(),
                    capability.name.as_str().to_owned(),
                ))
            }))
    }
}

/// The type prefix `kind` names: a short type's, a type's without its
/// version, or a whole type's with it; none for any other word.
fn prefix_of(kind: &str) -> Option<String> {
    if let Some(short) = TYPES.iter().find(|short| short.name == kind) {
        return Some(short.prefix.to_owned());
    }
    if kind.parse::<RecordType>().is_ok() {
        let (prefix, _) = kind.rsplit_once('/')?;
        return Some(format!("{prefix}/"));
    }
    let named = |part: &str| {
        !part.is_empty()
            && (part.bytes()).all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    match kind.split_once('/') {
        Some((namespace, name)) if named(namespace) && named(name) => Some(format!("{kind}/")),
        _ => None,
    }
}

/// The version number of `record_type`.
fn version(record_type: &RecordType) -> u64 {
    (record_type.as_str().rsplit_once("/v"))
        .and_then(|(_, number)| number.parse().ok())
        .unwrap_or(0)
}

/// `declared` with `{project}` filled from `project`, and the names of the
/// placeholders it still holds.
fn fill(declared: &str, project: Option<&str>) -> (String, Vec<String>) {
    let (mut text, mut rest, mut unfilled) = (String::new(), declared, Vec::new());
    while let Some((before, after)) = rest.split_once('{')
        && let Some((name, after)) = after.split_once('}')
    {
        text.push_str(before);
        if let Some(value) = project.filter(|_| name == PROJECT) {
            text.push_str(value);
        } else {
            text.push('{');
            text.push_str(name);
            text.push('}');
            unfilled.push(name.to_owned());
        }
        rest = after;
    }
    text.push_str(rest);
    (text, unfilled)
}

/// The command that writes the type: its writer's, or else a put.
fn command(writer: Option<&(String, String)>, folder: Option<&str>, unfilled: &[String]) -> String {
    match (writer, folder) {
        (Some((plugin, capability)), _) => format!("board {plugin} {capability}"),
        (None, Some(folder)) if unfilled.is_empty() => format!("board put --new {folder}"),
        (None, Some(_)) => {
            let vars: Vec<String> = (unfilled.iter())
                .map(|name| format!("--var {name}=<{name}>"))
                .collect();
            format!("board put --new {}", vars.join(" "))
        }
        (None, None) => "board put <path>".to_owned(),
    }
}

#[cfg(test)]
mod tests;
