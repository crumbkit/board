//! `resolve`: what each foreign reference stands for, read live. A
//! reference to a record in another board is found through a mount of that
//! board's repository, by the record's stable id, so a rename or a move of
//! the far record keeps it resolved. Nothing read is written.

use std::collections::BTreeMap;
use std::path::Path;

use board_model::{LogicalPath, ObjectId, RecordId, Source, origin_identity, repo_identity};
use board_ops::{Host, Limit, Origin, PluginError, literal};
use board_plugin::shape::{BoardPath, Prose};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::records::ForeignRef;
use crate::{hinted, read_references, refusal, refused};

/// The most references one call resolves.
pub const MOST_PATHS: usize = 200;

/// The foreign references to resolve.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ResolveInput")]
pub(crate) struct Input {
    /// The foreign references, by their paths, such as /foreign/release.
    #[schemars(with = "Vec<BoardPath>", length(min = 1))]
    paths: Vec<String>,
}

/// One row per reference, in the order asked.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "ResolveOutput")]
pub(crate) struct Output {
    rows: Vec<Row>,
}

/// What a reference reached: `resolved` with the far record's current
/// path, title and status; `unmounted` when no mount of this board reads
/// its repository; `missing` when the mounted board holds no record with
/// its id; `ambiguous` when two records hold the id; `unreadable` when the
/// record, or the repository record the reference names, does not read;
/// `url_only` for a page; `no_target` for a thing that is only named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum State {
    Resolved,
    Unmounted,
    Missing,
    Ambiguous,
    Unreadable,
    UrlOnly,
    NoTarget,
}

/// One reference's row. `read` is the board path it read, or null; `title`
/// and `status` are the far record's `title` and `status` fields, or null.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct Row {
    /// The foreign reference.
    #[schemars(with = "BoardPath")]
    pub path: String,
    pub state: State,
    #[schemars(with = "Option<BoardPath>")]
    pub read: Option<String>,
    #[schemars(with = "Option<Prose>")]
    pub title: Option<String>,
    #[schemars(with = "Option<Prose>")]
    pub status: Option<String>,
}

impl Row {
    fn of(path: &str, state: State) -> Self {
        Self {
            path: path.to_owned(),
            state,
            read: None,
            title: None,
            status: None,
        }
    }
}

pub(crate) fn resolve(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { paths } = PluginError::read_input("foreign", "resolve", input)?;
    if paths.len() > MOST_PATHS {
        return Err(hinted(
            refusal(
                "foreign::resolve::too_many",
                format!(
                    "resolve takes at most {MOST_PATHS} paths in one call, and was given {}",
                    paths.len()
                ),
                &[("given", &paths.len().to_string())],
            ),
            format!("resolve the paths in calls of {MOST_PATHS} or fewer"),
        ));
    }
    let references = read_references(host, &paths)?;
    let rows = rows(host, &references)?;
    Ok(serde_json::to_value(Output { rows }).expect("a row is strings"))
}

/// The row of each of `references`, by path and record, in order, read in
/// one pass: one query for the mounts, one lookup per mounted board and one
/// query for the records found.
pub fn rows(host: &dyn Host, references: &[(String, ForeignRef)]) -> Result<Vec<Row>, PluginError> {
    let remotes = remotes(host, references)?;
    let mounted = if remotes.values().any(Option::is_some) {
        mounted(host)?
    } else {
        BTreeMap::new()
    };
    let mut wanted: BTreeMap<String, Vec<RecordId>> = BTreeMap::new();
    for (_, reference) in references {
        let (Some(board), Some(id)) = (&reference.board, &reference.id) else {
            continue;
        };
        let source = remotes.get(board).cloned().flatten();
        if let (Some(source), Ok(id)) = (source.and_then(|remote| mounted.get(&remote)), id.parse())
        {
            wanted.entry(source.clone()).or_default().push(id);
        }
    }
    let mut found: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for (source, ids) in &wanted {
        let commit = ObjectId::from_hex(source).map_or(Source::WorkingTree, Source::Commit);
        let located =
            (host.locate(ids, &commit)).map_err(|error| refused("id find", &error.refusal()))?;
        for one in located {
            found.insert((source.clone(), one.id.as_str().to_owned()), one.paths);
        }
    }
    let read: Vec<(&String, &String)> = (found.iter())
        .filter(|(_, paths)| paths.len() == 1)
        .map(|((source, _), paths)| (source, &paths[0]))
        .collect();
    let fields = fields(host, &read)?;
    Ok((references.iter())
        .map(|(path, reference)| {
            let (Some(board), Some(id)) = (&reference.board, &reference.id) else {
                let state = if reference.url.is_some() {
                    State::UrlOnly
                } else {
                    State::NoTarget
                };
                return Row::of(path, state);
            };
            let Some(Some(remote)) = remotes.get(board) else {
                let mut row = Row::of(path, State::Unreadable);
                row.read = Some(board.clone());
                return row;
            };
            let Some(source) = mounted.get(remote) else {
                return Row::of(path, State::Unmounted);
            };
            let paths = found.get(&(source.clone(), id.clone()));
            match paths.map(Vec::as_slice) {
                None | Some([]) => Row::of(path, State::Missing),
                Some([one]) => {
                    let mut row = match fields.get(&(source.clone(), one.clone())) {
                        Some(Fields {
                            ok: true,
                            title,
                            status,
                        }) => Row {
                            path: path.clone(),
                            state: State::Resolved,
                            read: None,
                            title: title.clone(),
                            status: status.clone(),
                        },
                        _ => Row::of(path, State::Unreadable),
                    };
                    row.read = Some(one.clone());
                    row
                }
                Some(_) => Row::of(path, State::Ambiguous),
            }
        })
        .collect())
}

/// The remote each `board` of `references` names, in its identity form, or
/// none when its repository record does not read.
fn remotes(
    host: &dyn Host,
    references: &[(String, ForeignRef)],
) -> Result<BTreeMap<String, Option<String>>, PluginError> {
    let boards: Vec<String> = (references.iter())
        .filter_map(|(_, reference)| reference.board.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let paths: Vec<Option<LogicalPath>> = boards.iter().map(|board| board.parse().ok()).collect();
    let asked: Vec<LogicalPath> = paths.iter().flatten().cloned().collect();
    let mut answers = if asked.is_empty() {
        Vec::new()
    } else {
        (host.get_each(&asked)).map_err(|error| refused("get", &error.refusal("get")))?
    }
    .into_iter();
    Ok((boards.into_iter().zip(paths))
        .map(|(board, path)| {
            let remote = path.and_then(|_| answers.next()).and_then(|answer| {
                let record = answer.ok()?.record.ok()?;
                let remote = record.get("remote")?.as_str()?;
                Some(repo_identity(remote).ok()?.as_str().to_owned())
            });
            (board, remote)
        })
        .collect())
}

/// The source of each repository this board mounts, by its remote in
/// identity form: the first mount by path when several read one
/// repository. A mount's origin is the one the index stored when it opened
/// the mounted repository, or, when the index stored none, as a Board
/// that keeps no decisions leaves it, the origin read from the clone.
fn mounted(host: &dyn Host) -> Result<BTreeMap<String, String>, PluginError> {
    let sql = "SELECT DISTINCT m.target, s.repository, p.origin, \
               m.source = 'worktree' AS top, m.path FROM mounts AS m \
               JOIN sources AS s ON s.source = m.target \
               LEFT JOIN probes AS p ON p.path = s.repository \
               WHERE m.target IN (SELECT source FROM temp.reached) \
               ORDER BY top DESC, m.path";
    let rows = (host.query(sql, Limit::ALL))
        .map_err(|error| refused("query", &error.refusal()))?
        .rows;
    let mut mounted = BTreeMap::new();
    for row in rows {
        let [Value::String(source), Value::String(repository), origin, ..] = row.as_slice() else {
            continue;
        };
        let remote = match origin.as_str() {
            Some(origin) => repo_identity(origin).ok(),
            None => match host.clone_origin(Path::new(repository)) {
                Origin::Url(url) => origin_identity(&url).ok(),
                _ => None,
            },
        };
        if let Some(remote) = remote {
            mounted
                .entry(remote.as_str().to_owned())
                .or_insert_with(|| source.clone());
        }
    }
    Ok(mounted)
}

/// What a found record holds: whether it is whole, and its `title` and
/// `status` when they are strings.
struct Fields {
    ok: bool,
    title: Option<String>,
    status: Option<String>,
}

/// The fields of each record of `read`, by its source and path.
fn fields(
    host: &dyn Host,
    read: &[(&String, &String)],
) -> Result<BTreeMap<(String, String), Fields>, PluginError> {
    if read.is_empty() {
        return Ok(BTreeMap::new());
    }
    let wanted: Vec<String> = (read.iter())
        .map(|(source, path)| {
            format!(
                "(source = {} AND coalesce(logical, path) = {})",
                literal(source),
                literal(path)
            )
        })
        .collect();
    let sql = format!(
        "SELECT source, coalesce(logical, path), status, json_extract(body, '$.title'), \
         json_extract(body, '$.status') FROM records WHERE {}",
        wanted.join(" OR ")
    );
    let rows = (host.query(&sql, Limit::ALL))
        .map_err(|error| refused("query", &error.refusal()))?
        .rows;
    let text = |value: &Value| value.as_str().map(str::to_owned);
    Ok((rows.iter())
        .filter_map(|row| match row.as_slice() {
            [
                Value::String(source),
                Value::String(path),
                status,
                title,
                held,
            ] => Some((
                (source.clone(), path.clone()),
                Fields {
                    ok: status.as_str() == Some("ok"),
                    title: text(title),
                    status: text(held),
                },
            )),
            _ => None,
        })
        .collect())
}
