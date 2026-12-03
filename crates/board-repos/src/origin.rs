//! The repository a clone follows, read from its git config without
//! starting a process: its origin in a stored form, so two clones of one
//! repository compare equal. The changes plugin keys its WIP limit by it,
//! and the projects plugin matches a repository record to the mounts whose
//! clone follows it.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use board_ops::{Host, Origin};
use regex::Regex;

/// How many local clones an origin is followed through to the origin they
/// follow.
const HOPS: usize = 3;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("each pattern is a constant; the origin tests compile it")
}

/// A GitHub origin in a form `shown_remote` does not reduce, with any
/// scheme, case, www or port; its path.
static GITHUB_URL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)^[a-z][a-z0-9+.-]*://(?:[^@/]+@)?(?:www\.)?github\.com(?::\d+)?/(.+)$")
});
static GITHUB_SCP: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)^[^@/:]+@(?:www\.)?github\.com:(.+)$"));

/// The repository a clone follows: its key, and why git gave no origin for
/// it, in which case the key is the clone's path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub key: String,
    pub unread: Option<String>,
}

/// `origin` as a repository is keyed by, in lower case: `owner/name` for
/// GitHub, else as written.
pub fn stored(origin: &str) -> String {
    let matched = (GITHUB_URL.captures(origin))
        .or_else(|| GITHUB_SCP.captures(origin))
        .and_then(|captures| captures.get(1));
    let origin = matched.map_or_else(
        || origin.to_owned(),
        |path| format!("https://github.com/{}", path.as_str()),
    );
    board_model::shown_remote(&origin).to_lowercase()
}

/// The clone a local origin names, as an absolute path or a file:// URL;
/// else none.
fn local(origin: &str) -> Option<&str> {
    let path = origin.strip_prefix("file://").unwrap_or(origin);
    path.starts_with('/').then_some(path)
}

/// The repository `clone` follows: its origin's stored form, through up to
/// `HOPS` local clones. Each origin is read at the clone itself, so a
/// directory that is not a repository never gives the origin of one around
/// it.
pub fn followed(host: &dyn Host, clone: &Path) -> Repository {
    let mut clone = clone.to_path_buf();
    for hop in 0..=HOPS {
        let shown = clone.display().to_string();
        let unread = |why: String| Repository {
            key: shown.clone(),
            unread: Some(why),
        };
        let url = match host.clone_origin(&clone) {
            Origin::Url(url) if !url.trim().is_empty() => url.trim().to_owned(),
            Origin::Url(_) => return unread(format!("git gave {shown} an empty origin")),
            Origin::Outside => {
                return unread(format!(
                    "git gave no origin for {shown}: it is not a git repository"
                ));
            }
            Origin::Unread(why) => return unread(format!("git gave no origin for {shown}: {why}")),
        };
        let Some(nearer) = local(&url) else {
            return Repository {
                key: stored(&url),
                unread: None,
            };
        };
        if hop == HOPS {
            return Repository {
                key: nearer.to_owned(),
                unread: Some(format!(
                    "followed {HOPS} local clones to {nearer}, whose origin was not read"
                )),
            };
        }
        clone = PathBuf::from(nearer);
    }
    unreachable!("the loop returns on its last hop")
}
