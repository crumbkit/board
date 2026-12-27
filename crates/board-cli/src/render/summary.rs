//! `check`'s summary beyond its counts: degraded folders and left-out entries.

use super::{BTreeMap, Checked, Code, LogicalPath, Note, Status, Value, json};

/// The count of degraded entries under each top-level folder, as `/folder`,
/// with `/` for entries at the root, largest first and then by name.
pub(super) fn degraded_folders(entries: &[Checked]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for entry in entries.iter().filter(|entry| entry.status != Status::Ok) {
        // A path too long from the root has none, so it counts under its mount.
        let mount = (entry.detail.as_ref()).and_then(|detail| detail.mount.as_ref());
        let root = mount.map_or("", LogicalPath::as_str);
        let path = (entry.logical.as_ref())
            .map_or_else(|| format!("{root}/{}", entry.path), ToString::to_string);
        let folder = match path.trim_start_matches('/').split_once('/') {
            Some((first, _)) => format!("/{first}"),
            None => "/".to_owned(),
        };
        *counts.entry(folder).or_default() += 1;
    }
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts
}

/// Counts in `value` the entries `leave_out` took out and, when `named`,
/// lists each in `value` and in a note.
pub(super) fn left_out(left: &[(String, Code)], named: bool, value: &mut Value) -> Vec<Note> {
    value["left_out"] = json!(left.len());
    if !named {
        return Vec::new();
    }
    let entry = |(path, code): &(String, Code)| json!({"path": path, "code": code.as_str()});
    value["left_out_entries"] = left.iter().map(entry).collect();
    let note = |(path, code): &(String, Code)| {
        format!("left out: degraded {code} {}", board_model::escaped(path))
    };
    left.iter().map(|each| Note::Text(note(each))).collect()
}
