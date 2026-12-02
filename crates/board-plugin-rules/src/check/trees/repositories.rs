//! The repositories of a tree or exists rule: where each file lies, which
//! repositories a rule's paths name, and a doc's level from its
//! repository's root.

use std::collections::{BTreeMap, BTreeSet};

use board_model::LogicalPath;
use board_ops::{Host, PluginError};

use super::{is_exists, reads};
use crate::check::under;
use crate::glob;
use crate::index::{self, Control};

/// Each mount's display path, or none when no control among `controls`
/// is a tree, exists or contains rule, so no query is made for them.
pub(crate) fn mounts(
    host: &dyn Host,
    controls: &BTreeMap<String, Control>,
) -> Result<Vec<LogicalPath>, PluginError> {
    if !controls
        .values()
        .any(|control| reads(control) || holds(control))
    {
        return Ok(Vec::new());
    }
    let pairs: Vec<(String, String)> = index::string_pairs(host, index::MOUNTS)?;
    Ok((pairs.into_iter())
        .filter_map(|(path, _)| path.parse().ok())
        .collect())
}

/// The repository `path` lies in: the deepest of `mounts` it lies beneath,
/// or the board's own tree.
pub(crate) fn repository_of(path: &LogicalPath, mounts: &[LogicalPath]) -> LogicalPath {
    (mounts.iter())
        .filter(|mount| under(path, mount))
        .max_by_key(|mount| mount.segments().count())
        .cloned()
        .unwrap_or_else(LogicalPath::root)
}

/// The repositories the control's `paths` name: for each pattern, the
/// deepest of `mounts` its literal prefix lies beneath, or the board's own
/// tree.
pub(crate) fn named(control: &Control, mounts: &[LogicalPath]) -> BTreeSet<LogicalPath> {
    (control.paths.iter().flatten())
        .map(|pattern| {
            let prefix = format!("/{}", glob::prefix(pattern));
            (mounts.iter())
                .filter(|mount| prefix.starts_with(&format!("{}/", mount.as_str())))
                .max_by_key(|mount| mount.segments().count())
                .cloned()
                .unwrap_or_else(LogicalPath::root)
        })
        .collect()
}

/// Whether the control applies to each repository its paths name even when
/// it reaches no file there: an exists rule, or a contains rule, which then
/// reads missing.
pub(crate) fn holds(control: &Control) -> bool {
    is_exists(control) || crate::check::contains::reads(control)
}

/// Adds to `applying` each exists or contains rule among `controls` that
/// names a repository under `scope`, which applies there even when it
/// reaches no file, keeping `applying` sorted.
pub(crate) fn add_holding(
    applying: &mut Vec<String>,
    controls: &BTreeMap<String, Control>,
    mounts: &[LogicalPath],
    scope: &LogicalPath,
) {
    let holding = (controls.iter()).filter(|(logical, control)| {
        holds(control)
            && !applying.contains(logical)
            && (named(control, mounts).iter()).any(|repository| under(repository, scope))
    });
    let holding: Vec<String> = holding.map(|(logical, _)| logical.clone()).collect();
    applying.extend(holding);
    applying.sort();
}

/// `path` from its repository's root, without a leading `/`.
pub(super) fn within(path: &LogicalPath, repository: &LogicalPath) -> String {
    let skip = repository.segments().count();
    path.segments().skip(skip).collect::<Vec<_>>().join("/")
}

/// The level of the doc at `relative`, from its repository's root: its
/// number of path segments, and one fewer for a README.md, which counts at
/// its folder's level, but never below 1.
pub(super) fn level(relative: &str) -> usize {
    let segments = relative.split('/').count();
    let readme =
        (relative.rsplit('/').next()).is_some_and(|name| name.eq_ignore_ascii_case("README.md"));
    if readme {
        segments.saturating_sub(1).max(1)
    } else {
        segments
    }
}
