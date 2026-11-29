//! The newest Board release, which `board upgrade check` finds with
//! `git ls-remote` and keeps in `$XDG_CACHE_HOME/board/release.json`
//! (docs/architecture/released/upgrading.md).

use std::path::Path;

use board_model::canonical_json;
use serde_json::Value;

use super::UpgradeError;
use crate::version::Version;

/// The repository whose tags name Board's releases, which `check` asks
/// with `git ls-remote --tags --refs`.
pub const RELEASES_URL: &str = "https://github.com/crumbkit/board";

/// How long a release `check` found answers without asking again.
const FRESH_SECONDS: i64 = 24 * 60 * 60;

/// How long a release `check` found answers when asking fails.
const KEPT_SECONDS: i64 = 7 * 24 * 60 * 60;

/// The newest release, and when Board last asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// When `git ls-remote` answered, as an RFC 3339 timestamp.
    pub checked: String,
    /// Whether the cache answered, without asking.
    pub cached: bool,
}

/// The newest release: the cache in `cache_home` when it was checked less
/// than 24 hours before `now`, otherwise the greatest `vX.Y.Z` tag that
/// `ask` gives, cached for next time. When `ask` fails, a cache under 7
/// days old answers, and an older or missing one is
/// `board::upgrade::release_unreachable`.
pub fn newest_release(
    cache_home: Option<&Path>,
    now: jiff::Timestamp,
    ask: &dyn Fn() -> Result<Vec<String>, String>,
) -> Result<Release, UpgradeError> {
    let file = cache_home.map(|home| home.join("board/release.json"));
    let cached = file.as_deref().and_then(read_cache);
    let age = |release: &Release| {
        (release.checked.parse::<jiff::Timestamp>())
            .map_or(i64::MAX, |checked| now.as_second() - checked.as_second())
    };
    if let Some(release) = cached
        .as_ref()
        .filter(|release| age(release) < FRESH_SECONDS)
    {
        return Ok(release.clone());
    }
    match ask() {
        Ok(tags) => {
            let newest = (tags.iter())
                .filter_map(|tag| tag.strip_prefix('v')?.parse::<Version>().ok())
                .filter(Version::is_release)
                .max()
                .ok_or_else(|| UpgradeError::Unreachable {
                    reason: format!("{RELEASES_URL} has no tag that names a release"),
                })?;
            let release = Release {
                version: newest.to_string(),
                checked: now.to_string(),
                cached: false,
            };
            if let Some(file) = &file {
                // A cache that cannot be written costs the next check one
                // more ask.
                let _ = write_cache(file, &release);
            }
            Ok(release)
        }
        Err(reason) => match cached.filter(|release| age(release) < KEPT_SECONDS) {
            Some(release) => Ok(release),
            None => Err(UpgradeError::Unreachable { reason }),
        },
    }
}

fn read_cache(file: &Path) -> Option<Release> {
    let value: Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    Some(Release {
        version: value
            .get("release")?
            .as_str()?
            .parse::<Version>()
            .ok()?
            .to_string(),
        checked: value.get("checked")?.as_str()?.to_owned(),
        cached: true,
    })
}

fn write_cache(file: &Path, release: &Release) -> std::io::Result<()> {
    let value = serde_json::json!({"release": release.version, "checked": release.checked});
    board_index::write_state(file, &canonical_json(&value).into_bytes())
}
