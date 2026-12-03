//! The mounts of each repository `show` lists: this board's mounts whose
//! clone follows that repository, as the clone's origin in git's config
//! says, read without starting a process.

use board_model::{LogicalPath, Source};
use board_ops::{Absent, Host, PluginError, literal};
use board_plugin::shape::BoardPath;
use board_repos::{followed, stored};
use schemars::JsonSchema;
use serde::Serialize;

use crate::refused;

/// A mount of this board: its path, the directory of its clone on this
/// machine, and the ref it follows.
#[derive(Clone, Debug, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Mount {
    #[schemars(with = "BoardPath")]
    path: String,
    checkout: String,
    follow: Option<String>,
}

/// Each of this board's mounts with the repository its clone follows, in
/// the stored form of its origin. A mount Board cannot resolve, or whose
/// clone's origin git does not give, follows no repository and is left
/// out.
pub(crate) fn mounts(host: &dyn Host) -> Result<Vec<(String, Mount)>, PluginError> {
    let sql = format!(
        "SELECT logical FROM entries WHERE source = 'worktree' AND type = {} \
         AND logical IS NOT NULL ORDER BY logical",
        literal("board/mount/v1")
    );
    let rows = (host.query(&sql, board_ops::Limit::ALL))
        .map_err(|error| refused("query", &error.refusal()))?
        .rows;
    let paths: Vec<LogicalPath> = (rows.iter())
        .filter_map(|row| row.first()?.as_str()?.parse().ok())
        .collect();
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let answers = (host.refs(&paths, Absent::Refuse, &[]))
        .map_err(|error| refused("refs", &error.refusal()))?;
    let mut found = Vec::new();
    for (path, answer) in paths.iter().zip(answers) {
        // A link reads this board itself, so only a pointer into a
        // commit of another repository is a mount.
        let Ok(report) = answer else { continue };
        let location = &report.location;
        if !matches!(location.board.source, Source::Commit(_)) {
            continue;
        }
        let repository = followed(host, &location.board.repository);
        if repository.unread.is_some() {
            continue;
        }
        let follow = (location.pointers.iter().rev()).find_map(|pointer| pointer.follow.clone());
        let mount = Mount {
            path: path.as_str().to_owned(),
            checkout: location.board.repository.display().to_string(),
            follow,
        };
        found.push((repository.key, mount));
    }
    Ok(found)
}

/// The mounts among `mounts` whose clone follows the repository whose
/// record holds `remote`.
pub(crate) fn of(mounts: &[(String, Mount)], remote: Option<&str>) -> Vec<Mount> {
    let Some(key) = remote.map(stored) else {
        return Vec::new();
    };
    (mounts.iter())
        .filter(|(each, _)| *each == key)
        .map(|(_, mount)| mount.clone())
        .collect()
}
