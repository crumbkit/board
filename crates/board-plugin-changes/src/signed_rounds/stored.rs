//! The owner's `changes.signed-rounds` effects, read from the files under
//! `effects/answered/` and `effects/pending/` in the personal board's
//! folder. Board's index is not used for this read: it lives in the run's
//! cache folder, which `XDG_CACHE_HOME` moves, so a caller could edit it to
//! hide an approval. `Host::decided` reads the owner's answer from the same
//! files.

use std::io::ErrorKind;
use std::path::Path;

use board_model::{Effect, MAX_DECIDE_BYTES};
use serde_json::Value;

use super::CAPABILITY;
use crate::round::root_of;

/// The most `<id>.json` files the two folders may hold together, every
/// plugin's counted, since an answered file of any plugin may hide an
/// approval. Past it the read fails, so every board reads on; reading
/// every file on each run costs time in proportion to their number.
pub(crate) const MOST_FILES: usize = 100_000;

/// The most bytes one effect file may hold: eight times the most a decide
/// may show, above the largest effect Board writes, whose shown text JSON
/// escapes to at most six bytes for each byte, plus the effect's other
/// fields. A larger answered file is read as one Board cannot read; a
/// larger pending file is passed over.
pub(crate) const MOST_BYTES: u64 = 8 * MAX_DECIDE_BYTES as u64;

/// The folders `stored` reads, which must be folders and not symbolic
/// links, as `Host::decided` reads them.
const FOLDERS: [&str; 3] = ["effects", "effects/answered", "effects/pending"];

/// The type every effect file holds.
const EFFECT: &str = "board/effect/v1";

/// One file under `effects/answered/` or `effects/pending/` that matters to
/// the setting.
#[derive(Debug)]
pub(crate) enum Stored {
    /// A `board/effect/v1` for [`CAPABILITY`]: its logical path, such as
    /// `/effects/answered/<id>`, and its JSON.
    Ours { logical: String, body: Value },
    /// An answered file that is not an effect Board can read, which may be
    /// the owner's approval of `on` for any board: its id and why.
    Broken { id: String, why: String },
}

/// Every effect file in the personal board whose folder is `root` that
/// matters to the setting: each effect for [`CAPABILITY`], pending or
/// answered, and each answered file that is not an effect Board can read.
/// A file that is not named `<id>.json` is left out, as Board's index
/// leaves it out. `Err` says why the folders could not be read.
pub(crate) fn stored(root: &Path) -> Result<Vec<Stored>, String> {
    stored_within(root, MOST_FILES, MOST_BYTES)
}

/// [`stored`] with at most `most_files` files and `most_bytes` in each.
pub(super) fn stored_within(
    root: &Path,
    most_files: usize,
    most_bytes: u64,
) -> Result<Vec<Stored>, String> {
    for folder in FOLDERS {
        let linked = std::fs::symlink_metadata(root.join(folder))
            .is_ok_and(|meta| meta.file_type().is_symlink());
        if linked {
            return Err(format!(
                "{folder} in the personal board's folder is a symbolic link, which Board does \
                 not follow to the owner's answers"
            ));
        }
    }
    let mut found = Vec::new();
    let mut files = 0;
    for folder in ["answered", "pending"] {
        let directory = root.join("effects").join(folder);
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{}: {error}", directory.display())),
        };
        for entry in entries {
            let path = entry
                .map_err(|error| format!("{}: {error}", directory.display()))?
                .path();
            let Some(id) = (path.file_name().and_then(|name| name.to_str()))
                .and_then(|name| name.strip_suffix(".json"))
            else {
                continue;
            };
            files += 1;
            if files > most_files {
                return Err(format!(
                    "the personal board holds more than {most_files} answered and pending \
                     effect files"
                ));
            }
            let logical = format!("/effects/{folder}/{id}");
            match read(&path, most_bytes)? {
                Ok(body) if body.get("op").and_then(Value::as_str) == Some(CAPABILITY) => {
                    found.push(Stored::Ours { logical, body });
                }
                Err(why) if folder == "answered" => found.push(Stored::Broken {
                    id: id.to_owned(),
                    why: format!("its file is not an effect Board can read: {why}"),
                }),
                // Another capability's effect, or a pending file Board
                // cannot read, which never counts.
                Ok(_) | Err(_) => {}
            }
        }
    }
    Ok(found)
}

/// The effect file at `path`: its JSON when it is a `board/effect/v1`
/// Board can read, or why not. An effect for [`CAPABILITY`] is returned
/// whole even when it does not parse as one, for the caller to judge. The
/// outer `Err` is a file Board found but could not read.
fn read(path: &Path, most_bytes: u64) -> Result<Result<Value, String>, String> {
    let meta =
        std::fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if !meta.is_file() {
        return Ok(Err("it is not a plain file".to_owned()));
    }
    if meta.len() > most_bytes {
        return Ok(Err(format!("it holds more than {most_bytes} bytes")));
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let Ok(body) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(Err("it is not valid JSON".to_owned()));
    };
    let kind = body.get("$type").and_then(Value::as_str);
    if kind != Some(EFFECT) {
        return Ok(Err(format!(
            "it holds a {} record, not a {EFFECT}",
            kind.unwrap_or("typeless")
        )));
    }
    if body.get("op").and_then(Value::as_str) == Some(CAPABILITY) {
        return Ok(Ok(body));
    }
    Ok(Effect::from_value(&body)
        .map(|_| body)
        .map_err(|error| format!("it is not a valid {EFFECT}: {error}")))
}

/// Whether an effect's board and this board are the same directory.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Same {
    Yes,
    No,
    /// Board cannot read one of them, so it cannot tell.
    Unknown,
}

/// Whether the board root `named` is the directory `root`, by its device
/// and inode, so the same directory reached by another path, such as
/// macOS's `/System/Volumes/Data` firmlink, which canonicalizing keeps,
/// still matches. When either cannot be read, equal canonical paths match
/// and anything else is unknown.
pub(super) fn same_directory(named: &str, root: &str) -> Same {
    use std::os::unix::fs::MetadataExt as _;
    let identity = |path: &str| {
        std::fs::metadata(path)
            .ok()
            .map(|meta| (meta.dev(), meta.ino()))
    };
    match (identity(named), identity(root)) {
        (Some(named), Some(root)) if named == root => Same::Yes,
        (Some(_), Some(_)) => Same::No,
        _ if root_of(Path::new(named)) == root => Same::Yes,
        _ => Same::Unknown,
    }
}
