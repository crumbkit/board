//! The manifests of plugins built into the Board reading the index and of
//! valid board-local folder plugins (`plugins/<name>/plugin.json` paired with
//! `plugins/<name>/main.star`), which leave `run` out.

use board_model::{Code, MANIFEST_TYPE, Source};
use board_tree::{Entry, Reader};

use super::{Facts, Kept, known};
use crate::verdict::{board_local_manifest, built_in_manifest};

/// Extracts `<name>` from `plugins/<name>/plugin.json` (single-segment name).
fn board_local_plugin_name(path: &str) -> Option<&str> {
    let rest = path.strip_prefix("plugins/")?;
    let name = rest.strip_suffix("/plugin.json")?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

/// Admits in `facts` each manifest of a plugin built into the Board reading
/// them, and each valid board-local folder manifest paired with a real
/// (non-symlink) `plugins/<name>/main.star` in `entries`. The index holds a
/// manifest's fact as a Board with no plugin built in judges it, so that every
/// Board reads the same fact; only these manifests, which leave `run` out,
/// are read again.
pub(super) fn admit(
    facts: &mut Facts,
    entries: &[Entry],
    kept: &Kept,
    reader: &mut Reader<'_>,
    source: &Source,
) {
    let has_main = |name: &str| {
        let main_path = format!("plugins/{name}/main.star");
        entries
            .iter()
            .any(|entry| entry.path == main_path && entry.link.is_none() && entry.blob.is_some())
    };
    for (path, indexed) in facts.iter_mut() {
        let fact = &mut indexed.fact;
        let manifest = (fact.record_type.as_ref()).is_some_and(|t| t.as_str() == MANIFEST_TYPE);
        if !manifest || fact.code != Some(Code::PluginBadManifest) {
            continue;
        }
        let local = board_local_plugin_name(path).filter(|name| has_main(name));
        if kept.built_in.is_empty() && local.is_none() {
            continue;
        }
        let read = (path.as_str(), indexed.blob, &indexed.reading);
        let Some(value) = known(&kept.values, reader, source, read) else {
            continue;
        };
        let admitted = (!kept.built_in.is_empty() && built_in_manifest(&value, &kept.built_in))
            || local.is_some_and(|name| board_local_manifest(&value, name));
        if admitted {
            fact.code = None;
            fact.reason = None;
        }
    }
}
