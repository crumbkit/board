//! Judging a blob by its bytes alone, as a pure function.

use board_index::INDEX_VERSION;
use board_model::{Code, Content, Reading, Role, parse_json};
use board_tree::Refused;
use board_validate::Schema;
use proptest::prelude::*;

use std::cell::Cell;
use std::fmt::Write as _;

use super::{Admitted, SchemaFound, against, judge, record};
use crate::tests::verdicts::{Case, TASK_SCHEMA_PATH, case, records, schemas};
use crate::tests::{MANIFEST, TASK_SCHEMA, task};

/// The code `judge` gives `bytes` read in `role`, with no plugin built
/// in, or `None` when it admits them.
fn code(role: Role, bytes: &str) -> Option<Code> {
    built_in_code(role, bytes, &[])
}

/// The code `judge` gives `bytes` read in `role` by a Board with the plugins
/// named `built_in` built in, or `None` when it admits them.
fn built_in_code(role: Role, bytes: &str, built_in: &[&str]) -> Option<Code> {
    let built_in: Vec<String> = built_in.iter().map(|name| (*name).to_owned()).collect();
    judge(&role.classify(Some(bytes.as_bytes())), &built_in)
        .err()
        .map(|fault| fault.code())
}

/// `manifest` with no `run` key.
fn without_run(manifest: &str) -> serde_json::Value {
    let mut manifest = parse_json(manifest.as_bytes()).unwrap();
    manifest.as_object_mut().unwrap().remove("run");
    manifest
}

#[test]
fn a_configuration_with_an_unknown_field_is_refused_and_its_twin_is_admitted() {
    let config = |fields: &str| format!(r#"{{"$type": "board/config/v1"{fields}}}"#);
    assert_eq!(
        code(Role::Json, &config(r#", "colour": "red""#)),
        Some(Code::ConfigInvalid)
    );
    assert_eq!(
        code(Role::Json, &config(r#", "commit_on_put": true"#)),
        None
    );
}

#[test]
fn a_manifest_that_runs_nothing_is_refused_with_its_own_code_and_its_twin_is_admitted() {
    let empty = MANIFEST.replace(r#"["./run"]"#, "[]");
    assert_eq!(code(Role::Json, &empty), Some(Code::PluginBadManifest));
    assert_eq!(code(Role::Json, MANIFEST), None);
}

#[test]
fn a_built_in_plugin_s_manifest_with_no_run_is_admitted_and_one_with_no_name_is_refused() {
    let mut manifest = without_run(MANIFEST);
    assert_eq!(
        built_in_code(Role::Json, &manifest.to_string(), &["p"]),
        None
    );
    manifest.as_object_mut().unwrap().remove("name").unwrap();
    assert_eq!(
        built_in_code(Role::Json, &manifest.to_string(), &["p"]),
        Some(Code::PluginBadManifest)
    );
}

/// What the index stores of `judge`'s answer for each sample: its code, and
/// the reason Board gives beside it.
const STORED: &str = "\
config: admitted
bad config: board::config::invalid -
manifest: admitted
manifest with no run: board::plugin::bad_manifest is invalid: the manifest names no program in `run`: add `run`, the command Board starts for this plugin, such as [\"bin/<name>\"]; only a plugin built into this Board may leave it out
manifest with an empty run: board::plugin::bad_manifest is invalid: the manifest names no program in `run`: add `run`, the command Board starts for this plugin, such as [\"bin/<name>\"]; only a plugin built into this Board may leave it out
manifest with no name: board::plugin::bad_manifest is invalid: the manifest is not a plugin manifest: missing field `name`
manifest with no run and no name: board::plugin::bad_manifest is invalid: the manifest is not a plugin manifest: missing field `name`
bad attachment: board::record::invalid -
repository: admitted
bad repository: board::repo::invalid is invalid: a board/repo/v2 record holds `$type` and `remote` and nothing else, but missing field `remote`
bad conflict: board::record::invalid -
bad foreign record: board::record::invalid -
record: admitted
schema: admitted
bad schema: board::schema::invalid is invalid: schema does not compile: 5 is not valid under any of the schemas listed in the 'anyOf' keyword
reserved schema: board::schema::invalid is in the namespace Board reserves, board, so a board cannot define a schema in it
manifest with no run, built in: admitted
";

#[test]
fn what_the_index_stores_of_a_judged_blob_changes_only_with_its_format() {
    let with_no_run = MANIFEST.replace(r#""run": ["./run"], "#, "");
    assert_ne!(with_no_run, MANIFEST);
    let samples = [
        (
            "config",
            Role::Json,
            r#"{"$type": "board/config/v1", "commit_on_put": true}"#,
        ),
        (
            "bad config",
            Role::Json,
            r#"{"$type": "board/config/v1", "colour": "red"}"#,
        ),
        ("manifest", Role::Json, MANIFEST),
        ("manifest with no run", Role::Json, &with_no_run),
        (
            "manifest with an empty run",
            Role::Json,
            &MANIFEST.replace(r#"["./run"]"#, "[]"),
        ),
        (
            "manifest with no name",
            Role::Json,
            &MANIFEST.replace(r#""name": "p", "#, ""),
        ),
        (
            "manifest with no run and no name",
            Role::Json,
            &with_no_run.replace(r#""name": "p", "#, ""),
        ),
        (
            "bad attachment",
            Role::Json,
            r#"{"$type": "board/attachment/v1"}"#,
        ),
        (
            "repository",
            Role::Json,
            r#"{"$type": "board/repo/v2", "remote": "a/b"}"#,
        ),
        (
            "bad repository",
            Role::Json,
            r#"{"$type": "board/repo/v2"}"#,
        ),
        (
            "bad conflict",
            Role::Json,
            r#"{"$type": "board/conflict/v1"}"#,
        ),
        (
            "bad foreign record",
            Role::Json,
            r#"{"$type": "board/foreign/v1"}"#,
        ),
        ("record", Role::Json, r#"{"$type": "lr/task/v1"}"#),
        ("schema", Role::Schema, TASK_SCHEMA),
        ("bad schema", Role::Schema, r#"{"type": 5}"#),
        ("reserved schema", Role::ReservedSchema, TASK_SCHEMA),
    ];
    // The same manifest, judged by a Board with the plugin `p` built in.
    let built_in = [(
        "manifest with no run, built in",
        Role::Json,
        with_no_run.as_str(),
    )];
    let judged = (samples.into_iter().map(|sample| (sample, false)))
        .chain(built_in.into_iter().map(|sample| (sample, true)));
    let mut answers = String::new();
    for ((name, role, bytes), built) in judged {
        let names = if built {
            vec!["p".to_owned()]
        } else {
            Vec::new()
        };
        let answer = match judge(&role.classify(Some(bytes.as_bytes())), &names) {
            Ok(_) => "admitted".to_owned(),
            Err(fault) => format!(
                "{} {}",
                fault.code(),
                fault
                    .reason(&Reading::untyped(role), Some(bytes.as_bytes()))
                    .unwrap_or_else(|| "-".to_owned())
            ),
        };
        writeln!(answers, "{name}: {answer}").unwrap();
    }
    assert_eq!(
        (answers.as_str(), INDEX_VERSION),
        (STORED, 43),
        "what judge answers changed: an index of the current format may hold \
         the old answers, so bump INDEX_VERSION, then update STORED and the \
         version here"
    );
}

#[test]
fn a_manifest_with_no_run_whose_name_is_not_built_in_is_refused_saying_to_add_run_and_its_built_in_twin_is_admitted()
 {
    let manifest = without_run(MANIFEST).to_string();
    let classified = Role::Json.classify(Some(manifest.as_bytes()));
    let fault = judge(&classified, &["q".to_owned()]).unwrap_err();
    assert_eq!(fault.code(), Code::PluginBadManifest);
    let reason = fault.to_string();
    assert!(reason.contains("add `run`"), "{reason}");
    assert_eq!(built_in_code(Role::Json, &manifest, &["p"]), None);
}

/// A manifest named `chores` that lists `tasks` as a former name and ships
/// `tasks/task/v1`, with `run` when `run` is given.
fn chores(run: Option<&str>) -> String {
    let mut manifest = without_run(MANIFEST);
    let object = manifest.as_object_mut().unwrap();
    object.insert("name".to_owned(), "chores".into());
    object.insert("former_names".to_owned(), serde_json::json!(["tasks"]));
    object.insert("types".to_owned(), serde_json::json!(["tasks/task/v1"]));
    if let Some(run) = run {
        object.insert("run".to_owned(), serde_json::json!([run]));
    }
    manifest.to_string()
}

#[test]
fn a_manifest_shipping_a_type_in_a_former_name_s_namespace_is_refused_with_or_without_run_unless_it_is_built_in()
 {
    for manifest in [chores(None), chores(Some("./run"))] {
        assert_eq!(
            code(Role::Json, &manifest),
            Some(Code::PluginBadManifest),
            "{manifest}"
        );
    }
    assert_eq!(built_in_code(Role::Json, &chores(None), &["chores"]), None);
}

#[test]
fn a_schema_that_does_not_compile_is_refused_and_one_that_compiles_is_returned_compiled() {
    let broken = Role::Schema.classify(Some(br#"{"type": 5}"#));
    assert_eq!(
        judge(&broken, &[]).err().map(|fault| fault.code()),
        Some(Code::SchemaInvalid)
    );
    let task = Role::Schema.classify(Some(TASK_SCHEMA.as_bytes()));
    assert!(matches!(judge(&task, &[]), Ok(Some(_))));
}

#[test]
fn a_schema_in_the_reserved_namespace_is_refused_and_the_same_bytes_elsewhere_are_admitted() {
    assert_eq!(
        code(Role::ReservedSchema, TASK_SCHEMA),
        Some(Code::SchemaInvalid)
    );
    assert_eq!(code(Role::Schema, TASK_SCHEMA), None);
}

#[test]
fn a_record_of_a_users_type_waits_for_its_schema_and_bytes_that_do_not_parse_are_refused() {
    assert!(matches!(
        judge(
            &Role::Json.classify(Some(br#"{"$type": "lr/task/v1"}"#)),
            &[]
        ),
        Ok(None)
    ));
    assert_eq!(code(Role::Json, "{"), Some(Code::JsonParse));
}

/// Whether `judge` keeps the code classifying `bytes` in `role` gives, and
/// otherwise refuses only a schema, the configuration or a manifest, and
/// compiles exactly the schemas.
fn keeps_the_rule(role: Role, bytes: &str) -> bool {
    let classified = role.classify(Some(bytes.as_bytes()));
    let judged = judge(&classified, &[]);
    if let Some(code) = classified.code {
        return judged.err().map(|fault| fault.code()) == Some(code);
    }
    let schema = matches!(classified.content, Content::Schema { .. });
    match judged {
        Err(_) => {
            schema
                || matches!(&classified.content,
                    Content::Record { record_type, .. } if record_type.is_reserved())
        }
        Ok(compiled) => compiled.is_some() == schema,
    }
}

const ROLES: [Role; 3] = [Role::Json, Role::Schema, Role::ReservedSchema];

#[test]
fn judge_keeps_the_rule_for_every_listed_record_and_schema_in_every_role() {
    let listed = records().into_iter().chain(schemas().into_iter().flatten());
    for bytes in listed {
        for role in ROLES {
            assert!(keeps_the_rule(role, &bytes), "{bytes:?} as {role:?}");
        }
    }
}

proptest! {
    #[test]
    fn judge_keeps_the_rule_for_generated_records_in_every_role(
        records in case().prop_map(|case| case.records),
        role in prop::sample::select(ROLES.to_vec()),
    ) {
        for bytes in records {
            prop_assert!(keeps_the_rule(role, &bytes), "{:?} as {:?}", bytes, role);
        }
    }
}

fn task_schema() -> Schema {
    Schema::compile(parse_json(TASK_SCHEMA.as_bytes()).unwrap()).unwrap()
}

/// What `record` makes of `bytes` when the task schema's path holds
/// `found`, or the task schema when `found` is `None`.
fn recorded(bytes: &str, found: Option<SchemaFound>) -> Result<Admitted, Code> {
    let schema = task_schema();
    let find = |_: &_| found.map_or(Ok(&schema), Err);
    record(Role::Json.classify(Some(bytes.as_bytes())), &[], find).map_err(|fault| fault.code())
}

#[test]
fn a_record_takes_the_code_of_what_is_at_its_schema_path_and_its_twin_under_a_usable_schema_is_admitted()
 {
    for (found, code) in [
        (SchemaFound::Missing, Code::RecordUnknownType),
        (SchemaFound::Unreadable, Code::RepoUnreadable),
        (SchemaFound::Unusable, Code::SchemaInvalid),
    ] {
        assert_eq!(recorded(&task(""), Some(found)).err(), Some(code));
    }
    assert!(recorded(&task(""), None).is_ok());
}

#[test]
fn a_record_without_a_usable_schema_is_refused_naming_its_type_and_schema_file() {
    for (found, message) in [
        (
            SchemaFound::Missing,
            format!("no schema for lr/task/v1 at {TASK_SCHEMA_PATH}"),
        ),
        (
            SchemaFound::Unreadable,
            format!("its schema at {TASK_SCHEMA_PATH} could not be read"),
        ),
        (
            SchemaFound::Unusable,
            format!("its schema at {TASK_SCHEMA_PATH} does not compile"),
        ),
        (
            SchemaFound::Symlink(Refused {
                code: Code::SymlinkDangling,
                target: "gone.json".to_owned(),
            }),
            format!(
                "its schema at {TASK_SCHEMA_PATH} is a symlink to \"gone.json\", which names nothing"
            ),
        ),
    ] {
        let classified = Role::Json.classify(Some(task("").as_bytes()));
        let fault = record(classified, &[], |_| Err(found.clone())).unwrap_err();
        assert_eq!(fault.to_string(), message);
        let fields = fault.fields();
        assert_eq!(fields.schema.as_deref(), Some(TASK_SCHEMA_PATH));
        assert_eq!(fields.record_type.unwrap().as_str(), "lr/task/v1");
        let pointer = (found == SchemaFound::Unusable).then_some("/$type");
        assert_eq!(fields.pointer.as_deref(), pointer);
        let target = matches!(found, SchemaFound::Symlink(_)).then_some("gone.json");
        assert_eq!(fields.target.as_deref(), target);
    }
}

#[test]
fn a_valid_record_gives_the_references_its_schema_finds_and_its_invalid_twin_is_refused() {
    let admitted = recorded(&task(r#", "project": "/projects/p""#), None).unwrap();
    let targets: Vec<String> = admitted
        .references
        .iter()
        .map(|reference| reference.path.to_string())
        .collect();
    assert_eq!(targets, ["/projects/p"]);
    assert!(!admitted.pointer);
    assert_eq!(admitted.value["project"], "/projects/p");
    let invalid = recorded(r#"{"$type": "lr/task/v1", "title": 5}"#, None);
    assert_eq!(invalid.err(), Some(Code::RecordInvalid));
    let error = against(&task_schema(), &serde_json::json!({"title": 5})).unwrap_err();
    assert_eq!(error.fields().pointer.as_deref(), Some("/title"));
}

#[test]
fn a_pointer_and_boards_own_types_are_admitted_without_a_schema_and_their_broken_twins_are_refused()
{
    let unasked = |_: &_| -> Result<&Schema, SchemaFound> { panic!("no schema is needed") };
    let mount = r#"{"$type": "board/mount/v1", "path": "/projects/p"}"#;
    let config = r#"{"$type": "board/config/v1"}"#;
    for (bytes, pointer) in [(mount, true), (config, false), (MANIFEST, false)] {
        let admitted = record(Role::Json.classify(Some(bytes.as_bytes())), &[], unasked).unwrap();
        assert_eq!(admitted.pointer, pointer, "{bytes}");
        assert_eq!(admitted.references, Vec::new());
        assert_eq!(admitted.value, parse_json(bytes.as_bytes()).unwrap());
    }
    for (bytes, code) in [
        (r#"{"$type": "board/mount/v1"}"#, Code::MountInvalid),
        (
            r#"{"$type": "board/config/v1", "colour": "red"}"#,
            Code::ConfigInvalid,
        ),
        (
            &MANIFEST.replace(r#"["./run"]"#, "[]"),
            Code::PluginBadManifest,
        ),
    ] {
        let refused = record(Role::Json.classify(Some(bytes.as_bytes())), &[], unasked);
        assert_eq!(
            refused.err().map(|fault| fault.code()),
            Some(code),
            "{bytes}"
        );
    }
}

#[test]
fn plain_json_is_not_a_record_and_its_typed_twin_is_admitted() {
    let plain = record(Role::Json.classify(Some(b"{}")), &[], |_| {
        Err(SchemaFound::Missing)
    });
    assert_eq!(
        plain.err().map(|fault| fault.code()),
        Some(Code::PutInvalid)
    );
    assert!(recorded(&task(""), None).is_ok());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn a_record_judge_refuses_has_judges_code_and_one_whose_schema_is_not_usable_has_that_states_code(
        Case { records, .. } in case(),
    ) {
        let states = [
            (SchemaFound::Missing, Code::RecordUnknownType),
            (SchemaFound::Unreadable, Code::RepoUnreadable),
            (SchemaFound::Unusable, Code::SchemaInvalid),
            (
                SchemaFound::Symlink(Refused {
                    code: Code::SymlinkLoop,
                    target: "a.json".to_owned(),
                }),
                Code::SymlinkLoop,
            ),
        ];
        for bytes in records {
            let judged = code(Role::Json, &bytes);
            let mut unasked = Vec::new();
            for (found, its) in states.clone() {
                let asked = Cell::new(false);
                let classified = Role::Json.classify(Some(bytes.as_bytes()));
                let refused = record(classified, &[], |_| {
                    asked.set(true);
                    Err(found.clone())
                })
                .err()
                .map(|fault| fault.code());
                if judged.is_some() {
                    prop_assert_eq!(refused, judged, "{:?}", bytes);
                } else if asked.get() {
                    prop_assert_eq!(refused, Some(its), "{:?} with {:?}", bytes, found);
                } else {
                    unasked.push(refused);
                }
            }
            // A record that needs no schema has one verdict whatever is there.
            unasked.dedup();
            prop_assert!(unasked.len() <= 1, "{:?}: {:?}", bytes, unasked);
        }
    }
}

#[test]
fn a_conflict_record_is_admitted_without_a_schema_and_its_twin_with_a_bad_blob_is_refused() {
    let blob = "ab".repeat(20);
    let side =
        format!(r#"{{"blob": "{blob}", "commit": "{blob}", "author": "A <a@example.com>"}}"#);
    let conflict = format!(
        r#"{{"$type": "board/conflict/v1", "path": "a.json", "kind": "both_changed", "kept": "remote", "base": null, "local": {side}, "remote": {side}}}"#
    );
    assert_eq!(code(Role::Json, &conflict), None);
    assert_eq!(
        code(Role::Json, &conflict.replace(&blob, "zz")),
        Some(Code::RecordInvalid)
    );
}
