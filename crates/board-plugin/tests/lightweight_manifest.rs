//! Lightweight `plugin.json` defaults: `version`, `description`, and capability
//! `description`/`inputSchema`/`outputSchema` may be omitted while invalid
//! values remain refused.

use board_model::Code;
use board_plugin::{Manifest, ManifestError, Side};
use board_validate::Schema;
use serde_json::json;

#[test]
fn minimal_five_line_manifest_uses_lightweight_defaults() {
    let raw = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "my-view",
        "capabilities": [{"name": "summary"}]
    });
    let manifest = Manifest::built_in(raw, Schema::compile).unwrap();
    assert_eq!(manifest.name.as_str(), "my-view");
    assert_eq!(manifest.version.as_str(), "0.0.0");
    assert_eq!(manifest.description, "");
    assert_eq!(manifest.capabilities.len(), 1);
    let cap = &manifest.capabilities[0];
    assert_eq!(cap.name.as_str(), "summary");
    assert_eq!(cap.description, "");
    assert_eq!(cap.input.document(), &json!({"type": "object"}));
    assert_eq!(cap.output.document(), &json!({"type": "object"}));
}

#[test]
fn minimal_manifest_without_run_is_still_refused_by_from_value() {
    let raw = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "my-view",
        "capabilities": [{"name": "summary"}]
    });
    let error = Manifest::from_value(raw).unwrap_err();
    assert!(matches!(error, ManifestError::EmptyRun));
    assert_eq!(error.code(), Code::PluginBadManifest);
}

#[test]
fn explicit_invalid_fields_are_still_refused_with_defaults_available() {
    let bad_version = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "my-view",
        "version": "not-a-version",
        "capabilities": [{"name": "summary"}]
    });
    assert!(matches!(
        Manifest::built_in(bad_version, Schema::compile).unwrap_err(),
        ManifestError::Shape { .. }
    ));

    let bad_input = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "my-view",
        "capabilities": [{"name": "summary", "inputSchema": {"type": "string"}}]
    });
    assert!(matches!(
        Manifest::built_in(bad_input, Schema::compile).unwrap_err(),
        ManifestError::NotObject {
            side: Side::Input,
            ..
        }
    ));

    let bad_output = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "my-view",
        "capabilities": [{
            "name": "summary",
            "outputSchema": {"type": "object", "$ref": "https://example.com/x.json"}
        }]
    });
    assert!(matches!(
        Manifest::built_in(bad_output, Schema::compile).unwrap_err(),
        ManifestError::Schema {
            side: Side::Output,
            ..
        }
    ));
}

#[test]
fn board_plugins_dir_is_propagated_and_refused_in_manifest_env() {
    use std::ffi::OsString;
    use std::path::Path;

    use board_model::PluginName;
    use board_plugin::{Environment, VariableName, passed_as};

    // Manifest `env` may not declare BOARD_PLUGINS_DIR because Board passes it.
    let err = "BOARD_PLUGINS_DIR".parse::<VariableName>().unwrap_err();
    assert!(
        err.to_string()
            .contains("a variable Board sets for every plugin"),
        "{err}"
    );

    let plugin: PluginName = "tasks".parse().unwrap();

    // Non-empty BOARD_PLUGINS_DIR propagates through passed_as and nested_as.
    let set_env = Environment {
        inherited: [(
            OsString::from("BOARD_PLUGINS_DIR"),
            OsString::from("/custom/plugins"),
        )]
        .into_iter()
        .collect(),
        ..Environment::default()
    };
    let passed = passed_as(&[], &plugin, &set_env).unwrap();
    assert!(passed.contains(&(
        "BOARD_PLUGINS_DIR".to_owned(),
        OsString::from("/custom/plugins")
    )));
    let nested = set_env
        .nested_as(&[], &plugin, Path::new("/board"))
        .unwrap();
    assert_eq!(
        nested.inherited.get("BOARD_PLUGINS_DIR"),
        Some(&OsString::from("/custom/plugins"))
    );

    // Empty BOARD_PLUGINS_DIR="" (which disables user-global plugins) also propagates.
    let empty_env = Environment {
        inherited: [(OsString::from("BOARD_PLUGINS_DIR"), OsString::from(""))]
            .into_iter()
            .collect(),
        ..Environment::default()
    };
    let passed_empty = passed_as(&[], &plugin, &empty_env).unwrap();
    assert!(passed_empty.contains(&("BOARD_PLUGINS_DIR".to_owned(), OsString::from(""))));

    // Unset BOARD_PLUGINS_DIR is omitted.
    let unset = passed_as(&[], &plugin, &Environment::default()).unwrap();
    assert!(!unset.iter().any(|(key, _)| key == "BOARD_PLUGINS_DIR"));
}
