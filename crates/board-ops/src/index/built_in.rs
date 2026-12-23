//! The manifests of the plugins built into the Board reading the index,
//! which leave `run` out.

use board_model::{Code, MANIFEST_TYPE, Source};
use board_tree::Reader;

use super::{Facts, Kept, known};
use crate::verdict::built_in_manifest;

/// Admits in `facts` each manifest of a plugin built into the Board reading
/// them. The index holds a manifest's fact as a Board with no plugin built
/// in judges it, so that every Board reads the same fact; only these
/// manifests, which leave `run` out, are read again.
pub(super) fn admit(facts: &mut Facts, kept: &Kept, reader: &mut Reader<'_>, source: &Source) {
    if kept.built_in.is_empty() {
        return;
    }
    for (path, indexed) in facts.iter_mut() {
        let fact = &mut indexed.fact;
        let manifest = (fact.record_type.as_ref()).is_some_and(|t| t.as_str() == MANIFEST_TYPE);
        if !manifest || fact.code != Some(Code::PluginBadManifest) {
            continue;
        }
        let read = (path.as_str(), indexed.blob, &indexed.reading);
        let Some(value) = known(&kept.values, reader, source, read) else {
            continue;
        };
        if built_in_manifest(&value, &kept.built_in) {
            fact.code = None;
            fact.reason = None;
        }
    }
}
