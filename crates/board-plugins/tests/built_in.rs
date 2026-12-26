//! Every plugin this build has built in reads: its manifest, which Board
//! reads as a built-in plugin's, the schema of each type it lists, and that
//! each of those schemas and each capability's input and output schema
//! compiles. Board compiles a built-in schema only when a call first uses it
//! and never checks one, so this test is the check.
#![cfg(test)]

use board_plugins::BUILT_IN;
use board_validate::Schema;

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

#[test]
fn every_schema_a_built_in_plugin_ships_or_a_capability_takes_compiles() {
    for plugin in BUILT_IN.0 {
        let manifest = plugin.manifest();
        for (record_type, schema) in plugin.schemas() {
            if let Err(error) = Schema::compile(schema) {
                panic!("{}: the schema of {record_type}: {error}", manifest.name);
            }
        }
        for capability in &manifest.capabilities {
            for (side, schema) in [("input", &capability.input), ("output", &capability.output)] {
                if let Err(error) = Schema::compile(schema.document().clone()) {
                    panic!(
                        "{}.{}: the {side} schema: {error}",
                        manifest.name, capability.name
                    );
                }
            }
        }
    }
}
