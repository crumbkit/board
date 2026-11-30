//! `publish`: read each repository's needs and provides with `mxv needs`
//! and write them as records, replacing that repository's records in one
//! commit. A repository it does not read keeps its records.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use board_model::LogicalPath;
use board_ops::{Absent, Host, PluginError, literal};
use board_plugin::shape::Record;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::board::{self, refusal, refused, warn};
use crate::mxv::{self, Row};
use crate::paths::{self, Side};
use crate::records::{Need, Provide};

mod build;

/// Which checkouts to read.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[schemars(rename = "PublishInput")]
pub(crate) struct Input {
    /// A directory inside a checkout to read, given once for each; a relative one is read from the caller's directory.
    repo: Vec<String>,
    /// true to read the checkout of every repository the board mounts under /repos.
    mounted: bool,
}

/// What the call published: each repository it read, by its remote in identity form, and
/// each directory it could not read, with the commit it wrote, if any.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PublishOutput")]
pub(crate) struct Output {
    repos: Vec<Published>,
    unread: Vec<Unread>,
    commit: Option<String>,
}

/// One repository: its remote in identity form, the directory mxv read, how many needs
/// and provides it now has, and how many records this call wrote and
/// removed.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Published {
    origin: String,
    dir: String,
    needs: usize,
    provides: usize,
    written: usize,
    removed: usize,
}

/// A directory that was not read, with the code that says why. `dir` is
/// null when mxv's failure names no directory, a failure of the run.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unread {
    dir: Option<String>,
    code: String,
    message: String,
}

/// The record types a publish replaces.
const TYPES: [&str; 2] = [Need::TYPE, Provide::TYPE];

/// Reads the directories, runs mxv once for all of them and writes every
/// repository it read in one put.
pub(crate) fn publish(host: &dyn Host, input: &Value) -> Result<Value, PluginError> {
    let Input { repo, mounted } = PluginError::read_input("service-map", "publish", input)?;
    let mut directories = named(host, &repo, mounted)?;
    if mounted {
        directories.extend(checkouts(host)?);
    }
    let mut seen = BTreeSet::new();
    directories.retain(|directory| seen.insert(directory.clone()));
    if directories.is_empty() {
        return Ok(finished(Vec::new(), Vec::new(), None));
    }
    let document = mxv::needs(host, &directories)?;
    let unread: Vec<Unread> = (document.failures.iter())
        .map(|failure| {
            let dir = failure.key.clone();
            let message = match &dir {
                Some(dir) => format!(
                    "mxv could not read {dir} ({}): {}; its records are unchanged",
                    failure.code, failure.message
                ),
                None => format!(
                    "mxv reported a failure of its run that names no directory ({}): {}",
                    failure.code, failure.message
                ),
            };
            warn(
                host,
                &refusal(
                    "service-map::mxv::unread",
                    message,
                    &[("dir", json!(dir)), ("code", json!(failure.code))],
                ),
            );
            Unread {
                dir,
                code: failure.code.clone(),
                message: failure.message.clone(),
            }
        })
        .collect();
    let mut lines = Vec::new();
    let mut repos = Vec::new();
    let mut origins = BTreeSet::new();
    for row in &document.data {
        let Some(row) = &build::identified(host, row) else {
            continue;
        };
        for warning in &row.warnings {
            let place = warning.line.map_or_else(
                || warning.file.clone(),
                |line| format!("{}:{line}", warning.file),
            );
            warn(
                host,
                &refusal(
                    "service-map::mxv::warned",
                    format!(
                        "mxv warns of {place} in {} ({}): {}",
                        row.origin, warning.code, warning.message
                    ),
                    &[
                        ("origin", json!(row.origin)),
                        ("code", json!(warning.code)),
                        ("file", json!(warning.file)),
                        ("line", json!(warning.line)),
                    ],
                ),
            );
        }
        if !origins.insert(row.origin.clone()) {
            warn(
                host,
                &refusal(
                    "service-map::repo::twice",
                    format!(
                        "{} is the checkout of {}, which an earlier directory already gave, so \
                         publish reads the earlier one",
                        row.dir, row.origin
                    ),
                    &[("origin", json!(row.origin)), ("dir", json!(row.dir))],
                ),
            );
            continue;
        }
        let wanted = build::records(host, row);
        let (mut replaced, published) = replace(host, row, &wanted)?;
        lines.append(&mut replaced);
        repos.push(published);
    }
    let commit = if lines.is_empty() {
        None
    } else {
        board::put(host, &lines)?
            .commit
            .map(|commit| commit.to_string())
    };
    Ok(finished(repos, unread, commit))
}

fn finished(repos: Vec<Published>, unread: Vec<Unread>, commit: Option<String>) -> Value {
    let output = Output {
        repos,
        unread,
        commit,
    };
    serde_json::to_value(output).expect("the output is plain strings, numbers and lists")
}

/// Each `--repo` directory made absolute from the caller's, or the
/// caller's own when none is named and `mounted` is false.
fn named(host: &dyn Host, repos: &[String], mounted: bool) -> Result<Vec<PathBuf>, PluginError> {
    let caller = host.settings().caller.as_deref();
    let no_directory = |why: &str| {
        refusal(
            "service-map::publish::no_directory",
            format!("{why}; pass --repo with an absolute directory, or --mounted"),
            &[],
        )
    };
    if repos.is_empty() && !mounted {
        return caller
            .map(|caller| vec![caller.to_path_buf()])
            .ok_or_else(|| {
                no_directory("no --repo is given and board was started in no directory to read")
            });
    }
    (repos.iter())
        .map(|repo| {
            let path = Path::new(repo);
            if path.is_absolute() {
                Ok(path.to_path_buf())
            } else {
                caller.map(|caller| caller.join(path)).ok_or_else(|| {
                    no_directory(&format!(
                        "--repo {repo} is relative and board was started in no directory"
                    ))
                })
            }
        })
        .collect()
}

/// The checkout of each repository the board mounts at `/repos/<name>`, in
/// path order. A mount whose checkout is not on this machine is skipped
/// with a warning; a link inside the board is no repository.
fn checkouts(host: &dyn Host) -> Result<Vec<PathBuf>, PluginError> {
    let sql = format!(
        "SELECT logical FROM entries WHERE source = 'worktree' AND type = {} AND \
         substr(logical, 1, 7) = '/repos/' ORDER BY logical",
        literal("board/mount/v1")
    );
    let mounts: Vec<LogicalPath> = (board::rows(host, &sql)?.iter())
        .filter_map(|row| row.first()?.as_str()?.parse().ok())
        .filter(|mount: &LogicalPath| mount.segments().count() == 2)
        .collect();
    if mounts.is_empty() {
        return Ok(Vec::new());
    }
    let root: LogicalPath = "/".parse().expect("/ is a logical path");
    let asked: Vec<LogicalPath> = std::iter::once(root)
        .chain(mounts.iter().cloned())
        .collect();
    let mut answers = (host.refs(&asked, Absent::Refuse, &[]))
        .map_err(|error| refused("refs", &error.refusal()))?
        .into_iter();
    let own = answers
        .next()
        .and_then(Result::ok)
        .map(|report| report.location.board.repository);
    let mut found = Vec::new();
    for (mount, answer) in mounts.iter().zip(answers) {
        let repository = answer.ok().map(|report| report.location.board.repository);
        match repository {
            Some(repository) if Some(&repository) == own.as_ref() => {}
            Some(repository) if repository.is_dir() => found.push(repository),
            _ => warn(
                host,
                &refusal(
                    "service-map::mount::no_checkout",
                    format!(
                        "{mount} has no checkout on this machine, so publish skips it; run \
                         `board refs {mount}` to see why"
                    ),
                    &[("mount", json!(mount.as_str()))],
                ),
            ),
        }
    }
    Ok(found)
}

/// The put lines that make `row`'s repository hold exactly `wanted`: a
/// write of each new or changed record and a removal of each record it no
/// longer declares, each expecting what the board holds now.
fn replace(
    host: &dyn Host,
    row: &Row,
    wanted: &BTreeMap<String, Value>,
) -> Result<(Vec<Value>, Published), PluginError> {
    let held = board::held(host, &TYPES, &paths::repository(&row.origin))?;
    let held: BTreeMap<&str, &board::Held> = (held.iter())
        .filter(|each| paths::read(&each.path).is_some_and(|(origin, ..)| origin == row.origin))
        .map(|each| (each.path.as_str(), each))
        .collect();
    let mut lines = Vec::new();
    let mut written = 0;
    for (path, record) in wanted {
        let line = match held.get(path.as_str()) {
            Some(each) if each.body.as_ref() == Some(record) => continue,
            Some(each) => json!({"path": path, "expect": each.blob, "record": record}),
            None => json!({"path": path, "expect": "none", "record": record}),
        };
        lines.push(line);
        written += 1;
    }
    let mut removed = 0;
    for (path, each) in &held {
        if !wanted.contains_key(*path) {
            lines.push(json!({"path": path, "expect": each.blob, "remove": true}));
            removed += 1;
        }
    }
    let count = |side: Side| {
        (wanted.keys())
            .filter(|path| paths::read(path).is_some_and(|(_, held, _)| held == side))
            .count()
    };
    let published = Published {
        origin: row.origin.clone(),
        dir: row.dir.clone(),
        needs: count(Side::Needs),
        provides: count(Side::Provides),
        written,
        removed,
    };
    Ok((lines, published))
}
