//! The manifests of plugins built into the Board reading the index and of
//! valid board-local folder plugins (`plugins/<name>/plugin.json` paired with
//! `plugins/<name>/main.star`), which leave `run` out.

use board_model::{Code, MANIFEST_TYPE, Source};
use board_tree::{Entry, Reader};

use super::{Facts, Kept, known};
use crate::verdict::{board_local_manifest, built_in_manifest};

/// Extracts `<name>` from `<prefix><name>/plugin.json` (single-segment name).
fn plugin_name_under<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(prefix)?;
    let name = rest.strip_suffix("/plugin.json")?;
    (!name.is_empty() && !name.contains('/')).then_some(name)
}

/// Admits in `facts` each manifest of a plugin built into the Board reading
/// them, each valid board-local folder manifest paired with a real
/// (non-symlink) `plugins/<name>/main.star` in `entries`, and each valid
/// plugin-pack manifest beneath `kept.pack_prefixes`. The index holds a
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
    let is_real_file = |target: &str| {
        entries
            .iter()
            .any(|entry| entry.path == target && entry.link.is_none() && entry.blob.is_some())
    };
    let has_main = |name: &str| is_real_file(&format!("plugins/{name}/main.star"));
    for (path, indexed) in facts.iter_mut() {
        let fact = &mut indexed.fact;
        let manifest = (fact.record_type.as_ref()).is_some_and(|t| t.as_str() == MANIFEST_TYPE);
        if !manifest || fact.code != Some(Code::PluginBadManifest) {
            continue;
        }
        let local = plugin_name_under(path, "plugins/")
            .filter(|name| has_main(name))
            .or_else(|| {
                kept.pack_prefixes
                    .iter()
                    .find_map(|prefix| plugin_name_under(path, prefix))
            })
            .filter(|_| is_real_file(path));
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
