//! Every plugin this build has built in reads: its manifest, which Board
//! reads as a built-in plugin's, and the schema of each type it lists.
#![cfg(test)]

use board_plugins::BUILT_IN;

#[test]
fn every_built_in_plugin_has_a_manifest_board_reads_and_a_schema_for_each_type() {
    for plugin in BUILT_IN.0 {
        let manifest = plugin.manifest();
        let shipped: Vec<String> = (plugin.schemas().into_iter())
            .map(|(record_type, _)| record_type.to_string())
            .collect();
        for record_type in &manifest.types {
            assert!(
                shipped.contains(&record_type.to_string()),
                "{} ships no schema for {record_type}",
                manifest.name
            );
        }
    }
}
