//! The facets of the session that called: the id of the board it reads,
//! the repository it is in, that repository's owner, and the logical paths
//! of its directory. A preference's `when` matches against them.

use std::path::Path;

use board_model::Refusal;
use board_model::github_remote;
use board_ops::{Elsewhere, Host, Origin};
use schemars::JsonSchema;
use serde::Serialize;

use crate::records::When;

/// The name the output shows for the personal board.
pub(crate) const PERSONAL: &str = "personal";

/// What a preference's `when` is matched against.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facets {
    /// The name the block shows for the board the session reads: personal,
    /// or the last part of its root directory. None when no board holds
    /// the session's directory, as when a session outside every board
    /// loads the personal board's preferences. No preference matches it.
    pub(crate) name: Option<String>,
    /// The id of the board the session reads, which `when.board` matches.
    /// None when no board holds the session's directory or the board holds
    /// no id, so that no preference that names a board applies.
    pub(crate) board: Option<String>,
    /// The repository the session is in, as owner/name; none outside a
    /// GitHub repository.
    pub(crate) repo: Option<String>,
    /// The repository's owner, lowercase.
    pub(crate) org: Option<String>,
    /// The logical paths of the session's directory in its board.
    pub(crate) paths: Vec<String>,
}

/// The name the output shows for a board other than the personal board:
/// the last part of its root directory, lowercase, with every run of other characters than
/// letters and digits made one `-`, such as `studio` for `~/Code/studio`.
pub(crate) fn board_name(root: Option<&Path>) -> String {
    let base = (root.and_then(Path::file_name))
        .map_or_default(|name| name.to_string_lossy().to_lowercase());
    let mut name = String::new();
    for part in base
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
    {
        if !name.is_empty() {
            name.push('-');
        }
        name.push_str(part);
    }
    if name.is_empty() {
        "board".to_owned()
    } else {
        name
    }
}

/// Whether two board roots are one directory.
fn same(a: Option<&Path>, b: Option<&Path>) -> bool {
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    match (a, b) {
        (Some(a), Some(b)) => canonical(a) == canonical(b),
        _ => false,
    }
}

/// The personal board, unless `host` is it; its refusal when it cannot be
/// opened. `Ok(None)` means `host` is the personal board.
pub(crate) fn personal(host: &dyn Host) -> Result<Option<Box<dyn Host + '_>>, Box<Refusal>> {
    let opened = host.board(&Elsewhere::Personal)?;
    if same(opened.board_root(), host.board_root()) {
        Ok(None)
    } else {
        Ok(Some(opened))
    }
}

/// The name the output shows for the board `host` acts on, when
/// `is_personal` says whether it is the personal board. Two boards can
/// share it, so nothing matches on it; `when.board` matches the board's id.
pub(crate) fn own_name(host: &dyn Host, is_personal: bool) -> String {
    if is_personal {
        PERSONAL.to_owned()
    } else {
        board_name(host.board_root())
    }
}

/// The session's facets, when `is_personal` says whether `host` is the
/// personal board. A caller whose directory is neither in the board's
/// tree nor in a repository it mounts has no board.
pub(crate) fn facets(host: &dyn Host, is_personal: bool) -> Facets {
    let paths = paths(host);
    let outside = host.settings().caller.is_some() && paths.is_empty();
    let name = (!outside).then(|| own_name(host, is_personal));
    let board = (!outside)
        .then(|| host.board_id())
        .flatten()
        .map(|id| id.as_str().to_owned());
    let (repo, org) = match host.caller_remote() {
        Origin::Url(url) => match github_remote(&url) {
            Some((owner, name)) => (Some(format!("{owner}/{name}")), Some(owner.to_lowercase())),
            None => (None, None),
        },
        Origin::Outside | Origin::Unread(_) => (None, None),
    };
    Facets {
        name,
        board,
        repo,
        org,
        paths,
    }
}

/// The logical paths of the caller's directory: under the board's own
/// tree, and at each mount whose repository holds it.
fn paths(host: &dyn Host) -> Vec<String> {
    let Some(given) = host.settings().caller.clone() else {
        return Vec::new();
    };
    let caller = given.canonicalize().unwrap_or_else(|_| given.clone());
    let mut found = Vec::new();
    if let Some(root) = host.board_root()
        && let Ok(inside) =
            caller.strip_prefix(root.canonicalize().unwrap_or_else(|_| root.to_path_buf()))
    {
        let inside = inside.to_string_lossy();
        found.push(format!("/{}", inside.trim_matches('/')));
    }
    // A mount names its repository as its record spells it, so the
    // directory is asked for as given and as the file system spells it.
    for directory in [&given, &caller] {
        found.extend(
            (host.places(directory).unwrap_or_default().iter())
                .map(|place| place.as_str().to_owned()),
        );
    }
    for path in &mut found {
        if path.len() > 1 && path.ends_with('/') {
            path.pop();
        }
    }
    found.sort();
    found.dedup();
    found
}

/// Whether `path` is `prefix` or under it.
fn under(path: &str, prefix: &str) -> bool {
    let prefix = prefix.trim_end_matches('/');
    prefix.is_empty()
        || path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

impl When {
    /// Whether every facet this sets matches `facets`.
    pub(crate) fn applies(&self, facets: &Facets) -> bool {
        let any = |values: &[String], value: Option<&str>| {
            values.is_empty()
                || value
                    .is_some_and(|value| values.iter().any(|one| one.eq_ignore_ascii_case(value)))
        };
        any(&self.board.0, facets.board.as_deref())
            && any(&self.repo.0, facets.repo.as_deref())
            && any(&self.org.0, facets.org.as_deref())
            && (self.path.is_empty()
                || (self.path.0.iter())
                    .any(|prefix| facets.paths.iter().any(|path| under(path, prefix))))
    }

    /// Why this does not narrow `parent`, or none when it does: it sets
    /// every facet `parent` sets, each to a subset, and sets at least one
    /// facet more narrowly or that `parent` leaves out.
    pub(crate) fn not_narrowing(&self, parent: &Self) -> Option<String> {
        let facets: [(&str, &[String], &[String], bool); 4] = [
            ("board", &self.board.0, &parent.board.0, false),
            ("repo", &self.repo.0, &parent.repo.0, false),
            ("org", &self.org.0, &parent.org.0, false),
            ("path", &self.path.0, &parent.path.0, true),
        ];
        let mut narrower = false;
        for (name, mine, theirs, paths) in facets {
            let within = |value: &String| {
                (theirs.iter()).any(|wider| {
                    if paths {
                        under(value, wider)
                    } else {
                        wider.eq_ignore_ascii_case(value)
                    }
                })
            };
            match (mine.is_empty(), theirs.is_empty()) {
                (true, true) => {}
                (false, true) => narrower = true,
                (true, false) => {
                    return Some(format!(
                        "it leaves out {name}, which the preference it refines sets"
                    ));
                }
                (false, false) => {
                    if let Some(wider) = mine.iter().find(|value| !within(value)) {
                        return Some(format!(
                            "its {name} {wider} is not within the {name} of the preference it refines"
                        ));
                    }
                    let back = |value: &String| {
                        (mine.iter()).any(|narrow| {
                            if paths {
                                under(value, narrow)
                            } else {
                                narrow.eq_ignore_ascii_case(value)
                            }
                        })
                    };
                    if !theirs.iter().all(back) {
                        narrower = true;
                    }
                }
            }
        }
        (!narrower)
            .then(|| "it sets no facet more narrowly than the preference it refines".to_owned())
    }
}
