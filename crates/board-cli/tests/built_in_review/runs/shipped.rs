//! What the shipped folder `plugins/runs/` holds: a manifest with `latest`,
//! `trend`, and `record`, and the two schemas with the bytes the plugin's
//! former crate shipped, so a board's stored copies still match.

use super::*;

const MANIFEST: &str = include_str!("../../../../../plugins/runs/plugin.json");
const SUITE: &str = include_str!("../../../../../plugins/runs/types/runs/suite/v1.schema.json");
const RUN: &str = include_str!("../../../../../plugins/runs/types/runs/run/v1.schema.json");

#[test]
fn runs_offers_no_migrate_and_still_answers_latest() {
    let board = board();
    board.write("suites/a.json", &suite(&json!({})));
    let refused = board.refusal("runs.migrate", &[]);
    assert_eq!(refused["code"], "board::plugin::no_capability", "{refused}");
    assert_eq!(
        latest(&board, "/suites/a"),
        json!({"run": null, "not_counted": 0, "unreadable": 0})
    );
}

#[test]
fn the_manifest_offers_latest_trend_and_record_and_describes_every_input() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    assert_eq!(
        (&manifest["name"], &manifest["version"], &manifest["types"]),
        (
            &json!("runs"),
            &json!("0.1.0"),
            &json!(["runs/suite/v1", "runs/run/v1"])
        )
    );
    let mut described = Vec::new();
    for capability in manifest["capabilities"].as_array().unwrap() {
        let name = capability["name"].as_str().unwrap();
        let read_only = name != "record";
        assert_eq!(
            capability["annotations"]["readOnlyHint"], read_only,
            "{name}"
        );
        if name == "record" {
            assert_eq!(
                capability["_meta"]["writes"],
                json!(["runs/suite/v1", "runs/run/v1"])
            );
        }
        assert_eq!(capability["timeout"], 30, "{name}");
        let input = &capability["inputSchema"];
        assert_eq!(input["additionalProperties"], false, "{name}");
        for (property, schema) in input["properties"].as_object().unwrap() {
            let sentence = schema["description"].as_str().unwrap();
            assert!(sentence.ends_with('.'), "{name}.{property}: {sentence}");
            described.push(format!("{name}.{property}"));
        }
        let suite = &input["properties"]["suite"];
        assert_eq!(
            (&suite["type"], &suite["pattern"], &suite["format"]),
            (&json!("string"), &json!("^/"), &json!("board-path"))
        );
    }
    assert_eq!(
        described,
        [
            "latest.suite",
            "trend.case",
            "trend.limit",
            "trend.measure",
            "trend.suite",
            "record.agent",
            "record.create_suite",
            "record.dirty",
            "record.finished",
            "record.kind",
            "record.measures",
            "record.method",
            "record.person",
            "record.program",
            "record.results",
            "record.scope",
            "record.session",
            "record.setup",
            "record.started",
            "record.subjects",
            "record.suite",
            "record.summary",
            "record.versions",
            "record.written_by",
        ]
    );
}

/// The git blobs of the schemas the former crate `board-plugin-runs`
/// committed under `types/`. A change to a schema on purpose changes its
/// blob here.
#[test]
fn the_shipped_schemas_keep_the_bytes_the_former_crate_shipped() {
    let scenario = Scenario::new();
    for (text, blob) in [
        (SUITE, "6201b850b2b7492c76b2d2fc2f80e443c270ef34"),
        (RUN, "e5420cd08cc6fe9dc84ae2b949bd72bbb66f74f9"),
    ] {
        assert_eq!(scenario.blob(text).to_string(), blob);
    }
}

#[test]
fn the_shipped_schemas_refuse_a_misshapen_field_and_admit_its_twin() {
    let compiled =
        |text: &str| board_validate::Schema::compile(serde_json::from_str(text).unwrap()).unwrap();
    let (suites, runs) = (compiled(SUITE), compiled(RUN));
    let a_suite = |fields: &Value| serde_json::from_str::<Value>(&suite(fields)).unwrap();
    let a_run = |fields: &Value| serde_json::from_str::<Value>(&day(1, fields)).unwrap();
    for (refused, admitted) in [
        (json!({"subjects": []}), json!({"subjects": ["a/b"]})),
        (
            json!({"subjects": ["board"]}),
            json!({"subjects": ["/repos/board"]}),
        ),
        (json!({"command": null}), json!({"command": "cargo test"})),
        (json!({"kind": "audit"}), json!({"kind": "compliance"})),
        (json!({"kind": "Benchmark"}), json!({"kind": "benchmark"})),
        (json!({"kind": "evals"}), json!({"kind": "eval"})),
        (json!({"kind": null}), json!({"kind": "test"})),
    ] {
        assert!(suites.validate(&a_suite(&refused)).is_err(), "{refused}");
        assert!(suites.validate(&a_suite(&admitted)).is_ok(), "{admitted}");
    }
    let host =
        |cpus: u32| json!({"host": {"os": "macos", "arch": "aarch64", "logical_cpus": cpus}});
    for (refused, admitted) in [
        (host(0), host(1)),
        (
            json!({"measures": {"s": null}}),
            json!({"measures": {"s": true}}),
        ),
        (json!({"dirty": null}), json!({"dirty": false})),
        (
            json!({"by": "claude"}),
            json!({"by": {"session": "local_0a1b"}}),
        ),
        (json!({"by": {}}), json!({"by": {"person": "ana"}})),
    ] {
        assert!(runs.validate(&a_run(&refused)).is_err(), "{refused}");
        assert!(runs.validate(&a_run(&admitted)).is_ok(), "{admitted}");
    }
}

#[test]
fn latest_first_replaces_a_stored_schema_with_no_kind_in_a_commit_of_its_own_and_then_only_reads() {
    let board = board();
    let held = ".board/types/runs/suite/v1.schema.json";
    let (shipped, _) = board.unstamped(held);
    let mut old = shipped.clone();
    old["properties"].as_object_mut().unwrap().remove("kind");
    board
        .write(held, &old.to_string())
        .write("suites/a.json", &suite(&json!({})))
        .write("suites/a/runs/1.json", &day(1, &json!({})));
    board.committing();
    for _ in 0..2 {
        assert_eq!(
            latest(&board, "/suites/a")["run"]["path"],
            "/suites/a/runs/1"
        );
        assert_eq!(
            board.subjects(2),
            ["Refresh the runs plugin's schemas", "fixture"].map(str::to_owned)
        );
        assert_eq!(board.unstamped(held), (shipped.clone(), true));
    }
}
