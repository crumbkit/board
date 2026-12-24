//! A file of a write scan read as it is, with each quoted string decoded
//! once, and as each layer of [`decoded_layers`], and the lines still
//! escaped after the last layer
//! (docs/architecture/writes/credentials/scan.md).

use std::collections::HashSet;

use super::{Holds, Input, Scanning};
use crate::gitleaks::{decoded_layers, decoded_strings};

impl Input {
    /// Adds the file at index `at` of a scan: as it is, with each quoted
    /// string decoded once, and as each layer of [`decoded_layers`], each
    /// against HEAD's blob read the same way. Returns each line, from 1,
    /// still escaped after the last layer that HEAD's blob does not hold,
    /// and records each such line, held or not, as unsettled.
    pub(in crate::put) fn add_file(&mut self, at: usize, file: &Scanning<'_>) -> Vec<u64> {
        let text = String::from_utf8_lossy(file.bytes);
        let old = file.old.as_deref().map(String::from_utf8_lossy);
        self.add(Holds::File(at), &text, old.as_deref());
        // The file again with each quoted string decoded, which keeps every
        // line in its place, against HEAD's blob decoded the same way.
        if let Some((decoded, _)) = decoded_strings(&text) {
            let old = (old.as_deref())
                .map(|old| decoded_strings(old).map_or_else(|| old.to_owned(), |(old, _)| old));
            self.add(Holds::File(at), &decoded, old.as_deref());
        }
        let Some(layers) = decoded_layers(&text) else {
            return Vec::new();
        };
        // Each layer of the file decoded line by line, against the same
        // layer of HEAD's blob.
        let old_layers = (old.as_deref()).and_then(decoded_layers);
        for (depth, layer) in layers.layers.iter().enumerate() {
            let held = old.as_ref().map(|_| {
                (old_layers.as_ref())
                    .and_then(|old| old.layers.get(depth))
                    .map_or("", String::as_str)
            });
            self.add(Holds::File(at), layer, held);
        }
        // HEAD's lines as a set, so each check takes the same time however
        // many lines HEAD's blob holds.
        let old_lines: HashSet<&str> =
            (old.as_deref()).map_or_else(HashSet::new, |old| old.split('\n').collect());
        let lines: Vec<&str> = text.split('\n').collect();
        let mut refused = Vec::new();
        for line in layers.unsettled {
            let number = u64::try_from(line + 1).unwrap_or(u64::MAX);
            self.unsettled.insert((at, number));
            if !old_lines.contains(lines[line]) {
                refused.push(number);
            }
        }
        refused
    }
}
