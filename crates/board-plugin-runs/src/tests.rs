//! The manifest parses as Board reads it, the committed schemas are what
//! the record structs generate and keep the bytes the Python plugin
//! shipped, board-types writes what they admit, and a capability the plugin
//! does not offer is refused.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use board_model::{Code, canonical_json};
use board_types::{
    Actor, CaseResult, Host, Measure, MeasureValue, Outcome, Run, Runner, Scope, Suite, SuiteKind,
    Tag,
};
use serde_json::json;

use super::*;

/// A run with every field set, as board-types writes it.
fn full_run() -> Value {
    let result = CaseResult {
        case: "a".to_owned(),
        outcome: Some(Outcome::Fail),
        measures: Some(BTreeMap::from([(
            "ms".to_owned(),
            MeasureValue::Number(1.5),
        )])),
        note: Some("timed out".to_owned()),
        trial: Some(1),
        evidence: Some(vec!["/suites/a/runs/1.log".to_owned()]),
        task: Some("/tasks/a-fails.md".to_owned()),
    };
    serde_json::to_value(Run {
        tag: Tag::new(),
        suite: "/suites/a".to_owned(),
        by: Some(Actor {
            session: Some("local_0a1b".to_owned()),
            program: Some("claude-code".to_owned()),
            person: Some("ana".to_owned()),
            agent: Some("nightly scheduler".to_owned()),
        }),
        started: "2026-10-01T09:00:00Z".to_owned(),
        scope: Scope::Full,
        results: vec![result],
        dirty: Some(false),
        finished: Some("2026-10-01T09:05:00Z".to_owned()),
        versions: Some(BTreeMap::from([("gix".to_owned(), "0.88.0".to_owned())])),
        host: Some(Host {
            os: "macos".to_owned(),
            arch: "aarch64".to_owned(),
            logical_cpus: 8,
        }),
        measures: Some(BTreeMap::from([
            ("tests".to_owned(), MeasureValue::Integer(3)),
            ("fast".to_owned(), MeasureValue::Flag(true)),
            ("tier".to_owned(), MeasureValue::Label("a".to_owned())),
        ])),
        setup: Some("M4".to_owned()),
        summary: Some("One failed.".to_owned()),
        written_by: Some("runs/subagent-stop".to_owned()),
    })
    .unwrap()
}

/// A suite with every field board-types writes set.
fn full_suite() -> Value {
    serde_json::to_value(Suite {
        tag: Tag::new(),
        subjects: Some(vec!["crumbkit/board".to_owned()]),
        method: "Run it.".to_owned(),
        command: Some("bin/test".to_owned()),
        cases_file: Some("/suites/a/cases.txt".to_owned()),
        measures: Some(vec![Measure {
            name: "ms".to_owned(),
            unit: "ms".to_owned(),
            description: Some("The median.".to_owned()),
        }]),
        kind: Some(SuiteKind::Benchmark),
        runner: Some(Runner::Command),
        standard: Some("/standards/team.md".to_owned()),
    })
    .unwrap()
}

/// The names of the object `value` holds.
fn names(value: &Value) -> BTreeSet<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

#[test]
fn board_types_writes_a_run_and_a_suite_the_shipped_schemas_admit_with_every_property() {
    let schemas = Runs.schemas();
    for (n, record, nested) in [
        (0, full_suite(), vec![("Measure", "/measures/0")]),
        (
            1,
            full_run(),
            vec![
                ("Actor", "/by"),
                ("Host", "/host"),
                ("Result", "/results/0"),
            ],
        ),
    ] {
        let schema = &schemas[n].1;
        board_validate::Schema::compile(schema.clone())
            .unwrap()
            .validate(&record)
            .unwrap();
        let mut properties = names(&schema["properties"]);
        // board-types leaves out a suite's inline cases, whose input is any JSON.
        properties.remove("cases");
        assert_eq!(names(&record), properties, "{}", schemas[n].0.as_str());
        for (definition, pointer) in nested {
            let defined = names(&schema["$defs"][definition]["properties"]);
            assert_eq!(
                names(record.pointer(pointer).unwrap()),
                defined,
                "{definition}"
            );
        }
    }
}

#[test]
fn a_run_board_types_writes_without_a_required_field_is_refused_and_the_full_one_admitted() {
    let schemas = Runs.schemas();
    for (n, full) in [(0, full_suite()), (1, full_run())] {
        let schema = board_validate::Schema::compile(schemas[n].1.clone()).unwrap();
        schema.validate(&full).unwrap();
        let mut lacking = full;
        lacking.as_object_mut().unwrap().remove("$type");
        assert_eq!(
            schema.validate(&lacking).unwrap_err().code(),
            Code::RecordInvalid
        );
    }
}

/// Each committed schema file holds, byte for byte, the canonical JSON of
/// the schema its struct generates. `SNAPSHOTS=overwrite` rewrites the files.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schemas_are_what_their_structs_generate() {
    for (record_type, schema) in Runs.schemas() {
        let file = (Path::new(env!("CARGO_MANIFEST_DIR")).join("types"))
            .join(format!("{}.schema.json", record_type.as_str()));
        let generated = canonical_json(&schema);
        if std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite") {
            std::fs::write(&file, generated.as_bytes()).unwrap();
        }
        let committed = std::fs::read(&file).unwrap();
        assert!(
            committed == generated.as_bytes(),
            "{} differs from what its struct generates; run this test with SNAPSHOTS=overwrite:\n{}",
            file.display(),
            String::from_utf8_lossy(generated.as_bytes())
        );
    }
}

#[test]
fn the_manifest_parses_as_a_built_in_one_with_its_types_and_capabilities() {
    let manifest = Runs.manifest();
    assert_eq!(
        (manifest.name.as_str(), manifest.version.as_str()),
        ("runs", "0.1.0")
    );
    assert_eq!(manifest.run, Vec::<String>::new());
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, [SuiteRecord::TYPE, RunRecord::TYPE]);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["latest", "trend", "migrate"]);
}

#[test]
fn every_input_property_carries_a_sentence_and_a_suite_is_a_board_path() {
    let manifest = manifest();
    let mut described = Vec::new();
    for capability in manifest["capabilities"].as_array().unwrap() {
        let input = &capability["inputSchema"];
        assert_eq!(input["additionalProperties"], false);
        for (name, property) in input["properties"].as_object().unwrap() {
            let sentence = property["description"].as_str().unwrap();
            assert!(sentence.ends_with('.'), "{name}: {sentence}");
            described.push(format!("{}.{name}", capability["name"].as_str().unwrap()));
        }
        let Some(suite) = input["properties"].get("suite") else {
            continue;
        };
        assert_eq!(
            (&suite["type"], &suite["pattern"], &suite["format"]),
            (&json!("string"), &json!("^/"), &json!("board-path"))
        );
    }
    described.sort();
    assert_eq!(
        described,
        [
            "latest.suite",
            "migrate.apply",
            "trend.case",
            "trend.limit",
            "trend.measure",
            "trend.suite"
        ]
    );
}

#[test]
fn the_shipped_schemas_refuse_a_misshapen_record_and_admit_its_twin() {
    let schemas = Runs.schemas();
    let compiled = |n: usize| board_validate::Schema::compile(schemas[n].1.clone()).unwrap();
    let (suite, run) = (compiled(0), compiled(1));
    let with = |mut record: Value, fields: Value| {
        for (name, value) in fields.as_object().unwrap() {
            record[name] = value.clone();
        }
        record
    };
    let a_suite = |fields| {
        with(
            json!({"$type": "runs/suite/v1", "subjects": ["crumbkit/board"], "method": "Run it."}),
            fields,
        )
    };
    let a_run = |fields| {
        let record = json!({
            "$type": "runs/run/v1", "suite": "/suites/a", "by": {"program": "claude-code"},
            "started": "2026-10-01T09:00:00Z", "scope": "full", "results": [],
        });
        with(record, fields)
    };
    let failed = |note: Option<&str>| {
        let mut result = json!({"case": "a", "outcome": "fail"});
        if let Some(note) = note {
            result["note"] = json!(note);
        }
        json!({"results": [result]})
    };
    let host =
        |cpus: u32| json!({"host": {"os": "macos", "arch": "aarch64", "logical_cpus": cpus}});
    for (schema, refused, admitted) in [
        (
            &suite,
            a_suite(json!({"cases": [{"id": "a"}], "cases_file": "/c.txt"})),
            a_suite(json!({"cases": [{"id": "a"}]})),
        ),
        (
            &suite,
            a_suite(json!({"subjects": []})),
            a_suite(json!({"subjects": ["a/b"]})),
        ),
        (
            &suite,
            a_suite(json!({"measures": [{"name": "ms"}]})),
            a_suite(json!({"measures": [{"name": "ms", "unit": "ms"}]})),
        ),
        (
            &suite,
            a_suite(json!({"command": null})),
            a_suite(json!({"command": "cargo test"})),
        ),
        (&run, a_run(failed(None)), a_run(failed(Some("timed out")))),
        (
            &run,
            a_run(json!({"results": [{"case": "a"}]})),
            a_run(json!({"results": [{"case": "a", "measures": {"ms": 4}}]})),
        ),
        (
            &run,
            a_run(json!({"scope": "partial"})),
            a_run(json!({"scope": "targeted"})),
        ),
        (&run, a_run(host(0)), a_run(host(1))),
        (
            &run,
            a_run(json!({"started": "2026-10-01T09:00:00"})),
            a_run(json!({})),
        ),
        (
            &run,
            a_run(json!({"written_by": "the hook"})),
            a_run(json!({"written_by": "runs/subagent-stop"})),
        ),
        (
            &run,
            a_run(json!({"measures": {"s": null}})),
            a_run(json!({"measures": {"s": true}})),
        ),
        (
            &run,
            a_run(json!({"dirty": null})),
            a_run(json!({"dirty": false})),
        ),
    ] {
        assert_eq!(
            schema.validate(&refused).unwrap_err().code(),
            Code::RecordInvalid,
            "{refused}"
        );
        schema.validate(&admitted).unwrap();
    }
}

#[test]
fn a_suites_kind_is_one_of_four_values_or_left_out() {
    let schema = board_validate::Schema::compile(Runs.schemas()[0].1.clone()).unwrap();
    let a_suite = |kind: Option<Value>| {
        let mut record = json!({"$type": "runs/suite/v1", "method": "Run it."});
        if let Some(kind) = kind {
            record["kind"] = kind;
        }
        record
    };
    for (refused, admitted) in [
        ("audit", "compliance"),
        ("Benchmark", "benchmark"),
        ("evals", "eval"),
        ("tests", "test"),
    ] {
        assert_eq!(
            schema
                .validate(&a_suite(Some(json!(refused))))
                .unwrap_err()
                .code(),
            Code::RecordInvalid,
            "{refused}"
        );
        schema.validate(&a_suite(Some(json!(admitted)))).unwrap();
    }
    assert_eq!(
        schema
            .validate(&a_suite(Some(json!(null))))
            .unwrap_err()
            .code(),
        Code::RecordInvalid
    );
    schema.validate(&a_suite(None)).unwrap();
}

#[test]
fn subjects_and_by_take_the_shared_subject_and_actor_shapes() {
    let schemas = Runs.schemas();
    let compiled = |n: usize| board_validate::Schema::compile(schemas[n].1.clone()).unwrap();
    let (suite, run) = (compiled(0), compiled(1));
    let a_suite =
        |subjects| json!({"$type": "runs/suite/v1", "subjects": subjects, "method": "Run it."});
    let a_run = |by: Option<Value>| {
        let mut record = json!({
            "$type": "runs/run/v1", "suite": "/suites/a",
            "started": "2026-10-01T09:00:00Z", "scope": "full", "results": [],
        });
        if let Some(by) = by {
            record["by"] = by;
        }
        record
    };
    for (schema, refused, admitted) in [
        (
            &suite,
            a_suite(json!(["board"])),
            a_suite(json!(["/repos/board"])),
        ),
        (
            &run,
            a_run(Some(json!("claude"))),
            a_run(Some(json!({"session": "local_0a1b"}))),
        ),
        (&run, a_run(Some(json!({}))), a_run(None)),
        (
            &suite,
            a_suite(json!([])),
            json!({"$type": "runs/suite/v1", "method": "Run it."}),
        ),
    ] {
        assert_eq!(
            schema.validate(&refused).unwrap_err().code(),
            Code::RecordInvalid,
            "{refused}"
        );
        schema.validate(&admitted).unwrap();
    }
}

#[test]
fn a_capability_the_plugin_does_not_offer_is_refused_and_latest_is_answered() {
    let (_scenario, host) =
        qualifying::tests::board(&[("suites/a.json", qualifying::tests::suite())]);
    let other: CapabilityName = "open".parse().unwrap();
    let refused = Runs.call(&host, &other, json!({})).unwrap_err();
    assert_eq!(refused.code, "runs::call::unknown_capability");
    assert_eq!(
        refused.message,
        "runs offers no capability open; it offers latest, trend and migrate"
    );
    let latest: CapabilityName = "latest".parse().unwrap();
    let answered = Runs
        .call(&host, &latest, json!({"suite": "/suites/a"}))
        .unwrap();
    assert_eq!(
        answered,
        json!({"run": null, "not_counted": 0, "unreadable": 0})
    );
}
