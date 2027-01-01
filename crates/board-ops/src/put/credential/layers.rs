//! An attachment scan read as it is, with each quoted string decoded once,
//! and as each layer of [`decoded_layers`], returning lines still escaped
//! after the last layer (docs/architecture/writes/credentials/scan.md).

use super::{Holds, Input, Scanning};
use crate::gitleaks::{decoded_layers, decoded_strings};

impl Input {
    /// Adds `file` as it is, with each quoted string decoded once, and as
    /// each layer of [`decoded_layers`]. Returns each line, from 1, still
    /// escaped after the last layer.
    pub(in crate::put) fn add_file(&mut self, file: &Scanning<'_>) -> Vec<u64> {
        let text = String::from_utf8_lossy(file.bytes).replace('\0', " ");
        self.add_layered(Holds::File, &text)
    }

    /// Adds `text` under `holds` as it is, with each quoted string decoded
    /// once, and as each layer of [`decoded_layers`]. Returns each line,
    /// from 1, still escaped after the last layer.
    pub(in crate::put) fn add_layered(&mut self, holds: Holds, text: &str) -> Vec<u64> {
        self.add(holds, text);
        if let Some((decoded, _)) = decoded_strings(text) {
            self.add(holds, &decoded);
        }
        let Some(layers) = decoded_layers(text) else {
            return Vec::new();
        };
        for layer in &layers.layers {
            self.add(holds, layer);
        }
        layers
            .unsettled
            .into_iter()
            .map(|line| u64::try_from(line + 1).unwrap_or(u64::MAX))
            .collect()
    }
}
