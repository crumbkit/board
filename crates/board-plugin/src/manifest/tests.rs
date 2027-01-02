use serde_json::{Value, json};

use super::*;

fn manifest() -> Value {
    json!({
        "$type": "board/plugin-manifest/v1",
        "name": "tasks",
        "version": "0.1.0",
        "description": "Open tasks and their due dates.",
        "run": ["python3", "-m", "board_tasks"],
        "metadata": {"area": "planning"},
        "capabilities": [{
            "name": "due",
            "description": "Open tasks due before a date.",
            "inputSchema": {"type": "object"},
            "outputSchema": {"type": "object"},
            "_meta": {}
        }]
    })
}

fn parse(value: &Value) -> Result<Manifest, ManifestError> {
    Manifest::from_value(value.clone())
}

/// The manifest with `pointer` set to `value`.
fn with(pointer: &str, value: Value) -> Value {
    let mut manifest = manifest();
    *manifest.pointer_mut(pointer).unwrap() = value;
    manifest
}

fn refused(value: &Value) -> ManifestError {
    let error = parse(value).unwrap_err();
    assert_eq!(error.code(), Code::PluginBadManifest);
    error
}

#[test]
fn a_full_manifest_is_admitted_with_its_schemas_compiled() {
    let manifest = parse(&manifest()).unwrap();
    assert_eq!(manifest.name.as_str(), "tasks");
    assert_eq!(manifest.version.as_str(), "0.1.0");
    assert_eq!(manifest.run, ["python3", "-m", "board_tasks"]);
    assert_eq!(manifest.capabilities[0].name.as_str(), "due");
    assert_eq!(
        manifest.capabilities[0].input.document(),
        &json!({"type": "object"})
    );
}

#[test]
fn metadata_and_capabilities_may_be_left_out() {
    let mut value = manifest();
    for key in ["metadata", "capabilities"] {
        value.as_object_mut().unwrap().remove(key);
    }
    let manifest = parse(&value).unwrap();
    assert!(manifest.metadata.is_empty());
    assert!(manifest.capabilities.is_empty());
}

#[test]
fn an_unknown_field_is_refused() {
    let mut value = manifest();
    value["colour"] = json!("blue");
    assert!(matches!(refused(&value), ManifestError::Shape { .. }));
    let mut value = manifest();
    value["capabilities"][0]["colour"] = json!("blue");
    assert!(matches!(refused(&value), ManifestError::Shape { .. }));
    value["capabilities"][0]
        .as_object_mut()
        .unwrap()
        .remove("colour");
    assert!(parse(&value).is_ok());
}

#[test]
fn a_manifest_of_another_type_is_refused() {
    let value = with("/$type", json!("board/plugin-manifest/v2"));
    assert!(matches!(refused(&value), ManifestError::Type { .. }));
}

#[test]
fn a_capability_name_the_manifest_gives_must_be_a_name() {
    assert!(matches!(
        refused(&with("/capabilities/0/name", json!("Due"))),
        ManifestError::Shape { .. }
    ));
    assert!(parse(&with("/capabilities/0/name", json!("due-2"))).is_ok());
}

#[test]
fn a_version_is_three_parts_of_digits() {
    for good in ["0.1.0", "10.20.30", "01.0.0"] {
        assert!(parse(&with("/version", json!(good))).is_ok(), "{good}");
    }
    for bad in ["0.1", "0.1.0.0", "0.1.x", "0..1", "v0.1.0", "0.1.0-rc1", ""] {
        assert!(
            matches!(
                refused(&with("/version", json!(bad))),
                ManifestError::Shape { .. }
            ),
            "{bad}"
        );
    }
}

#[test]
fn an_alias_is_one_lowercase_ascii_word() {
    assert_eq!(parse(&manifest()).unwrap().alias, None);
    let mut value = manifest();
    value["alias"] = json!("tk");
    let alias = parse(&value).unwrap().alias.unwrap();
    assert_eq!(alias.as_str(), "tk");
    for bad in ["Tk", "t-k", "tk2", "t k", ""] {
        value["alias"] = json!(bad);
        let refusal = refused(&value);
        assert!(matches!(refusal, ManifestError::Shape { .. }), "{bad}");
        assert!(
            refusal.to_string().contains("lowercase ASCII letters"),
            "{refusal}"
        );
    }
}

#[test]
fn an_empty_run_is_refused() {
    assert!(matches!(
        refused(&with("/run", json!([]))),
        ManifestError::EmptyRun
    ));
    assert!(parse(&with("/run", json!(["./run"]))).is_ok());
}

#[test]
fn only_a_built_in_manifest_may_leave_run_out() {
    let mut without = manifest();
    without.as_object_mut().unwrap().remove("run");
    assert_eq!(
        Manifest::built_in(without.clone(), board_validate::Schema::compile)
            .unwrap()
            .run,
        Vec::<String>::new()
    );
    let refused = Manifest::from_value(without).unwrap_err();
    assert_eq!(refused.code(), Code::PluginBadManifest);
    assert!(matches!(refused, ManifestError::EmptyRun));
    assert!(Manifest::from_value(manifest()).is_ok());
}

#[test]
fn a_capability_offered_twice_is_refused() {
    let capability = manifest()["capabilities"][0].clone();
    let mut other = capability.clone();
    other["name"] = json!("overdue");
    assert!(parse(&with("/capabilities", json!([capability, other]))).is_ok());
    assert!(matches!(
        refused(&with("/capabilities", json!([capability, capability]))),
        ManifestError::DuplicateCapability { .. }
    ));
}

#[test]
fn a_schema_is_compiled_under_a_mounted_boards_rules() {
    let draft7 = json!({"$schema": "http://json-schema.org/draft-07/schema#", "type": "object"});
    assert!(matches!(
        refused(&with("/capabilities/0/outputSchema", draft7)),
        ManifestError::Schema {
            side: Side::Output,
            ..
        }
    ));
    let remote = json!({"type": "object", "$ref": "https://example.com/schema.json"});
    assert!(matches!(
        refused(&with("/capabilities/0/inputSchema", remote)),
        ManifestError::Schema {
            side: Side::Input,
            ..
        }
    ));
    let local = json!({"type": "object", "$defs": {"a": {"type": "object"}}, "$ref": "#/$defs/a"});
    assert!(parse(&with("/capabilities/0/inputSchema", local)).is_ok());
}

fn offered(value: &Value, capability: Option<&str>, filters: &[&str]) -> Vec<String> {
    let mut manifest = parse(value).unwrap();
    let capability = capability.map(|name| name.parse().unwrap());
    let filters: Vec<MetaFilter> = filters.iter().map(|text| text.parse().unwrap()).collect();
    manifest.retain(capability.as_ref(), &filters);
    manifest
        .capabilities
        .iter()
        .map(|capability| capability.name.to_string())
        .collect()
}

fn two_capabilities() -> Value {
    let due = json!({
        "name": "due", "description": "", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"},
        "_meta": {"area": "deadlines", "level": 2}
    });
    let open = json!({
        "name": "open", "description": "", "inputSchema": {"type": "object"}, "outputSchema": {"type": "object"}
    });
    with("/capabilities", json!([due, open]))
}

#[test]
fn retaining_by_capability_keeps_only_that_capability() {
    let value = two_capabilities();
    assert_eq!(offered(&value, Some("due"), &[]), ["due"]);
    assert_eq!(offered(&value, None, &[]), ["due", "open"]);
    assert_eq!(offered(&value, Some("late"), &[]), Vec::<String>::new());
}

#[test]
fn a_capabilitys_metadata_answers_for_its_keys_and_the_plugins_for_the_rest() {
    let value = two_capabilities();
    assert_eq!(offered(&value, None, &["area=deadlines"]), ["due"]);
    assert_eq!(offered(&value, None, &["area=planning"]), ["open"]);
    assert_eq!(
        offered(&value, None, &["area=planning", "area=deadlines"]),
        Vec::<String>::new()
    );
}

#[test]
fn a_filter_matches_only_a_string_value() {
    let value = two_capabilities();
    assert_eq!(offered(&value, None, &["level=2"]), Vec::<String>::new());
    assert_eq!(offered(&value, None, &["area="]), Vec::<String>::new());
}

#[test]
fn a_filter_is_a_non_empty_key_an_equals_sign_and_a_value() {
    assert!("area=planning".parse::<MetaFilter>().is_ok());
    assert!("area=a=b".parse::<MetaFilter>().is_ok());
    assert!("area=".parse::<MetaFilter>().is_ok());
    assert!("area".parse::<MetaFilter>().is_err());
    assert!("=planning".parse::<MetaFilter>().is_err());
}

#[test]
fn a_schema_whose_root_is_not_an_object_type_is_refused() {
    for side in ["inputSchema", "outputSchema"] {
        let pointer = format!("/capabilities/0/{side}");
        for bad in [
            json!(true),
            json!({}),
            json!({"type": "string"}),
            json!({"type": ["object"]}),
        ] {
            assert!(
                matches!(
                    refused(&with(&pointer, bad.clone())),
                    ManifestError::NotObject { .. }
                ),
                "{side} {bad}"
            );
        }
        assert!(parse(&with(&pointer, json!({"type": "object"}))).is_ok());
    }
}

#[test]
fn a_capability_takes_mcps_title_annotations_and_meta() {
    let mut value = manifest();
    value["capabilities"][0]["title"] = json!("Due tasks");
    value["capabilities"][0]["annotations"] = json!({
        "title": "Due", "readOnlyHint": true, "destructiveHint": false,
        "idempotentHint": true, "openWorldHint": false
    });
    value["capabilities"][0]["_meta"] = json!({"area": "deadlines"});
    let capability = &parse(&value).unwrap().capabilities[0];
    assert_eq!(capability.title.as_deref(), Some("Due tasks"));
    assert_eq!(
        capability.annotations.as_ref().unwrap().read_only_hint,
        Some(true)
    );
    assert_eq!(capability.meta["area"], "deadlines");
}

#[test]
fn an_unknown_annotation_key_is_refused() {
    let mut value = manifest();
    value["capabilities"][0]["annotations"] = json!({"readOnlyHint": true});
    assert!(parse(&value).is_ok());
    value["capabilities"][0]["annotations"]["cacheHint"] = json!(true);
    assert!(matches!(refused(&value), ManifestError::Shape { .. }));
}

#[test]
fn icons_execution_and_snake_case_schema_keys_are_refused() {
    let admitted = manifest();
    assert!(parse(&admitted).is_ok());
    for (key, field) in [
        ("icons", json!([{"src": "https://example.com/a.png"}])),
        ("execution", json!({"taskSupport": "forbidden"})),
        ("metadata", json!({})),
    ] {
        let mut value = admitted.clone();
        value["capabilities"][0][key] = field;
        assert!(
            matches!(refused(&value), ManifestError::Shape { .. }),
            "{key}"
        );
    }
    let mut value = admitted;
    let capability = value["capabilities"][0].as_object_mut().unwrap();
    let schema = capability.remove("inputSchema").unwrap();
    capability.insert("input_schema".to_owned(), schema);
    assert!(matches!(refused(&value), ManifestError::Shape { .. }));
}

#[test]
fn a_manifest_naming_types_to_extract_is_refused_and_its_twin_without_them_is_admitted() {
    let admitted = manifest();
    assert!(parse(&admitted).is_ok());
    let mut value = admitted;
    value["extract"] = json!(["tasks/task/v2"]);
    assert!(matches!(refused(&value), ManifestError::Shape { .. }));
}

#[test]
fn a_shipped_type_outside_the_plugins_namespace_is_refused() {
    let foreign = shipping("tasks", &["lr/task/v1"]);
    assert!(matches!(
        refused(&foreign),
        ManifestError::ForeignType { .. }
    ));
    let own = shipping("tasks", &["tasks/task/v1"]);
    assert_eq!(parse(&own).unwrap().types[0].as_str(), "tasks/task/v1");
}

#[test]
fn only_a_built_in_plugin_ships_a_type_in_a_former_names_namespace() {
    let mut renamed = shipping("tasks", &["tasks/task/v1", "chores/chore/v1"]);
    renamed["former_names"] = json!(["chores"]);
    assert!(matches!(
        refused(&renamed),
        ManifestError::ForeignType { .. }
    ));
    assert!(Manifest::built_in(renamed, board_validate::Schema::compile).is_ok());
}

#[test]
fn a_plugin_named_board_ships_no_board_type() {
    let error = Manifest::from_value(shipping("board", &["board/x/v1"])).unwrap_err();
    assert!(matches!(error, ManifestError::BoardType { .. }));
    assert_eq!(error.code(), Code::PluginBadManifest);
    assert!(Manifest::from_value(shipping("boards", &["boards/x/v1"])).is_ok());
}

#[test]
fn a_type_shipped_twice_is_refused() {
    let twice = shipping("tasks", &["tasks/task/v1", "tasks/task/v1"]);
    assert!(matches!(
        refused(&twice),
        ManifestError::DuplicateType { .. }
    ));
    assert_eq!(refused(&twice).code(), Code::PluginBadManifest);
    let two = shipping("tasks", &["tasks/task/v1", "tasks/task/v2"]);
    assert_eq!(parse(&two).unwrap().types.len(), 2);
}

/// The manifest renamed `name`, shipping `types`.
fn shipping(name: &str, types: &[&str]) -> Value {
    let mut manifest = with("/name", json!(name));
    manifest["types"] = json!(types);
    manifest
}

/// The manifest with its capability's `key` set to `value`.
fn capability_with(key: &str, value: Value) -> Value {
    let mut manifest = manifest();
    manifest["capabilities"][0]
        .as_object_mut()
        .unwrap()
        .insert(key.to_owned(), value);
    manifest
}

#[test]
fn a_capability_without_a_timeout_or_variables_has_neither() {
    let manifest = parse(&manifest()).unwrap();
    assert_eq!(manifest.capabilities[0].timeout, None);
    assert_eq!(manifest.capabilities[0].env, Vec::new());
}

#[test]
fn a_timeout_outside_one_second_to_an_hour_is_refused_and_one_at_either_end_admitted() {
    for seconds in [json!(0), json!(1.5)] {
        let error = refused(&capability_with("timeout", seconds.clone()));
        assert!(matches!(error, ManifestError::Shape { .. }), "{seconds}");
        assert_eq!(error.code().as_str(), "board::plugin::bad_manifest");
    }
    let over = refused(&capability_with("timeout", json!(3601)));
    assert_eq!(over.code().as_str(), "board::plugin::bad_manifest");
    assert!(
        over.to_string()
            .contains("outside 1 to 3600; set one in that range"),
        "{over}"
    );
    for seconds in [1, 3600] {
        let manifest = parse(&capability_with("timeout", json!(seconds))).unwrap();
        assert_eq!(
            manifest.capabilities[0].timeout,
            Some(std::time::Duration::from_secs(seconds))
        );
    }
}

#[test]
fn a_variable_name_that_is_not_a_shell_name_is_refused_and_one_that_is_admitted() {
    for name in ["", "1TOKEN", "A-B", "A B", "A=B"] {
        let error = refused(&capability_with("env", json!([name])));
        assert!(matches!(error, ManifestError::Shape { .. }), "{name:?}");
        assert_eq!(error.code().as_str(), "board::plugin::bad_manifest");
    }
    let manifest = parse(&capability_with("env", json!(["ANTHROPIC_API_KEY", "_x1"]))).unwrap();
    let names: Vec<&str> = manifest.capabilities[0]
        .env
        .iter()
        .map(VariableName::as_str)
        .collect();
    assert_eq!(names, ["ANTHROPIC_API_KEY", "_x1"]);
}

#[test]
fn a_variable_board_sets_is_refused_in_env_and_one_it_does_not_admitted() {
    for name in [
        "BOARD_DAY_START",
        "BOARD_PLUGIN",
        "BOARD_CHECK",
        "PATH",
        "XDG_CONFIG_HOME",
    ] {
        let error = refused(&capability_with("env", json!([name])));
        assert_eq!(error.code().as_str(), "board::plugin::bad_manifest");
        assert!(
            error
                .to_string()
                .contains("a variable Board sets for every plugin"),
            "{error}"
        );
    }
    let manifest = parse(&capability_with("env", json!(["BOARD_REVIEW_AGENT"]))).unwrap();
    assert_eq!(
        manifest.capabilities[0].env[0].as_str(),
        "BOARD_REVIEW_AGENT"
    );
}

#[test]
fn board_s_own_usage_log_switch_is_refused_as_a_variable_name_and_another_tool_s_is_admitted() {
    assert!(matches!(
        "BOARD_USAGE_LOG".parse::<VariableName>(),
        Err(VariableNameError::Board { .. })
    ));
    assert_eq!(
        "FOO_USAGE_LOG".parse::<VariableName>().unwrap().as_str(),
        "FOO_USAGE_LOG"
    );
}

#[test]
fn former_names_are_read_and_default_to_none() {
    let manifest = parse(&set("former_names", json!(["chores"]))).unwrap();
    assert_eq!(
        manifest.former_names,
        [PluginName::from_str("chores").unwrap()]
    );
    let plain = parse(&self::manifest()).unwrap();
    assert_eq!(plain.former_names.len(), 0);
}

#[test]
fn a_former_name_that_is_the_plugins_own_is_refused_and_another_admitted() {
    let error = refused(&set("former_names", json!(["tasks"])));
    assert_eq!(
        error.to_string(),
        "the manifest lists its own name tasks among its former_names"
    );
    assert!(parse(&set("former_names", json!(["chores"]))).is_ok());
}

#[test]
fn a_removed_entry_must_name_a_former_name_and_a_capability_the_plugin_lacks() {
    let removing = |former: &str, capability: &str| {
        let mut manifest = set("former_names", json!(["chores"]));
        manifest["removed"] = json!([{
            "former": former,
            "capabilities": [capability],
            "release": "0.2.0",
            "instead": "run `board tasks due`",
        }]);
        manifest
    };
    assert_eq!(parse(&removing("chores", "late")).unwrap().removed.len(), 1);
    assert_eq!(
        refused(&removing("tasks", "late")).to_string(),
        "the manifest's removed entry names tasks, which is not among its former_names"
    );
    assert_eq!(
        refused(&removing("chores", "due")).to_string(),
        "the manifest's removed entry names capability due, which the plugin still offers"
    );
}

#[test]
fn a_board_enables_a_plugin_by_its_name_first_and_else_by_a_former_name() {
    let manifest = parse(&set("former_names", json!(["chores"]))).unwrap();
    let names = |names: &[&str]| -> Vec<PluginName> {
        names.iter().map(|name| name.parse().unwrap()).collect()
    };
    let both = names(&["chores", "tasks"]);
    assert_eq!(manifest.enabling(&both).unwrap().as_str(), "tasks");
    let former = names(&["chores"]);
    assert_eq!(manifest.enabling(&former).unwrap().as_str(), "chores");
    assert_eq!(manifest.enabling(&names(&["notes"])), None);
}

/// The manifest with the top-level `key` set to `value`.
fn set(key: &str, value: Value) -> Value {
    let mut manifest = manifest();
    manifest[key] = value;
    manifest
}

/// The manifest shipping `tasks/task/v1`, whose capability's `_meta.writes`
/// is `writes`.
fn writing(writes: &Value) -> Value {
    let mut value = with("/capabilities/0/_meta", json!({"writes": writes}));
    value["types"] = json!(["tasks/task/v1"]);
    value
}

#[test]
fn a_capability_writes_the_types_its_meta_lists_that_its_plugin_ships() {
    let manifest = parse(&writing(&json!(["tasks/task/v1"]))).unwrap();
    let writes: Vec<&str> = manifest.capabilities[0].writes().collect();
    assert_eq!(writes, ["tasks/task/v1"]);
}

#[test]
fn writes_of_the_wrong_shape_is_refused() {
    for writes in [
        json!("tasks/task/v1"),
        json!([1]),
        json!({"type": "tasks/task/v1"}),
    ] {
        let error = refused(&writing(&writes));
        assert!(
            matches!(error, ManifestError::WritesShape { .. }),
            "{writes}: {error:?}"
        );
    }
}

#[test]
fn writes_naming_no_type_is_refused() {
    let error = refused(&writing(&json!(["tasks/task"])));
    assert!(
        matches!(&error, ManifestError::WritesType { text, .. } if text == "tasks/task"),
        "{error:?}"
    );
}

#[test]
fn writes_naming_a_type_the_plugin_does_not_ship_is_refused() {
    let error = refused(&writing(&json!(["tasks/task/v2"])));
    assert!(
        matches!(&error, ManifestError::WritesUnshipped { record_type, .. } if record_type.as_str() == "tasks/task/v2"),
        "{error:?}"
    );
}

/// The manifest with a read-only `due` capability and `check` set to `check`.
fn checking(check: Value) -> Value {
    let mut value = manifest();
    value["capabilities"][0]["annotations"] = json!({"readOnlyHint": true});
    value["check"] = check;
    value
}

fn check_of(codes: &Value) -> Value {
    json!({"capability": "due", "codes": codes, "types": ["tasks/task/v1"]})
}

#[test]
fn a_check_names_a_read_only_capability_its_codes_and_the_types_it_reads() {
    let admitted = parse(&checking(check_of(&json!({
        "tasks::task::late": "A task is past its due date."
    }))))
    .unwrap();
    let check = admitted.check.unwrap();
    assert_eq!(check.capability.as_str(), "due");
    assert_eq!(
        check.codes.keys().map(String::as_str).collect::<Vec<_>>(),
        ["tasks::task::late"]
    );
    assert_eq!(check.types[0].as_str(), "tasks/task/v1");
    assert!(parse(&manifest()).unwrap().check.is_none());
}

#[test]
fn a_check_naming_a_capability_the_plugin_lacks_is_refused() {
    let mut check = check_of(&json!({"tasks::task::late": "Late."}));
    check["capability"] = json!("overdue");
    let error = refused(&checking(check));
    assert!(matches!(error, ManifestError::CheckCapability { .. }));
    assert!(error.to_string().contains("overdue"), "{error}");
}

#[test]
fn a_check_naming_a_capability_that_is_not_read_only_is_refused() {
    let check = check_of(&json!({"tasks::task::late": "Late."}));
    let mut writing = checking(check.clone());
    writing["capabilities"][0]["annotations"] = json!({"readOnlyHint": false});
    assert!(matches!(
        refused(&writing),
        ManifestError::CheckWrites { .. }
    ));
    let mut unhinted = checking(check);
    unhinted["capabilities"][0]
        .as_object_mut()
        .unwrap()
        .remove("annotations");
    assert!(matches!(
        refused(&unhinted),
        ManifestError::CheckWrites { .. }
    ));
}

#[test]
fn a_check_code_outside_the_plugin_or_not_in_three_parts_is_refused() {
    for code in [
        "lint::task::late",
        "tasks::late",
        "tasks::task::late::again",
        "tasks::Task::late",
        "tasks::task::",
        "board::task::late",
    ] {
        let error = refused(&checking(check_of(&json!({code: "Late."}))));
        assert!(
            matches!(&error, ManifestError::CheckCode { code: refused, .. } if refused == code),
            "{code}: {error}"
        );
    }
    let admitted = check_of(&json!({"tasks::task_due::late_2": "Late."}));
    assert!(parse(&checking(admitted)).is_ok());
}

#[test]
fn a_check_without_types_or_with_an_unknown_field_is_refused() {
    let mut untyped = check_of(&json!({"tasks::task::late": "Late."}));
    untyped.as_object_mut().unwrap().remove("types");
    assert!(matches!(
        refused(&checking(untyped)),
        ManifestError::Shape { .. }
    ));
    let mut extra = check_of(&json!({"tasks::task::late": "Late."}));
    extra["severity"] = json!("high");
    assert!(matches!(
        refused(&checking(extra)),
        ManifestError::Shape { .. }
    ));
    let empty = check_of(&json!({}));
    let mut empty = checking(empty);
    empty["check"]["types"] = json!([]);
    assert!(parse(&empty).is_ok());
}

// Lightweight `plugin.json` defaults and `BOARD_PLUGINS_DIR` propagation.

#[test]
fn minimal_five_line_manifest_uses_lightweight_defaults() {
    let raw = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "my-view",
        "capabilities": [{"name": "summary"}]
    });
    let manifest = Manifest::built_in(raw, board_validate::Schema::compile).unwrap();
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
        Manifest::built_in(bad_version, board_validate::Schema::compile).unwrap_err(),
        ManifestError::Shape { .. }
    ));

    let bad_input = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "my-view",
        "capabilities": [{"name": "summary", "inputSchema": {"type": "string"}}]
    });
    assert!(matches!(
        Manifest::built_in(bad_input, board_validate::Schema::compile).unwrap_err(),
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
        Manifest::built_in(bad_output, board_validate::Schema::compile).unwrap_err(),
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

    use crate::{Environment, VariableName, passed_as};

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
