//! The manifest parses as Board reads it, the committed schema is what the
//! record struct generates and keeps the bytes the Python plugin shipped,
//! and a capability the plugin does not offer is refused.

use std::path::Path;

use board_model::canonical_json;
use serde_json::json;

use super::*;
use crate::check::tests::recording;
use crate::records::CONTROL_TYPE;

/// The types the plugin ships: its own, then those before the rename.
const TYPES: [&str; 9] = [
    "rules/rule/v2",
    "rules/rule/v1",
    "rules/source/v1",
    "rules/group/v1",
    "rules/report/v3",
    "rules/report/v2",
    "rules/report/v1",
    "controls/control/v1",
    "controls/source/v1",
];

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/rules/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_as_a_built_in_one_and_describes_the_plugin_with_the_skills_description() {
    let manifest = Rules.manifest();
    assert_eq!(
        (manifest.name.as_str(), manifest.version.as_str()),
        ("rules", "0.1.0")
    );
    assert_eq!(manifest.former_names, ["controls".parse().unwrap()]);
    assert_eq!(manifest.run, Vec::<String>::new());
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, TYPES);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "for-path",
            "for-paths",
            "check",
            "evaluate",
            "from-standards",
            "migrate",
            "owed",
            "report",
            "for-stage"
        ]
    );
    assert_eq!(manifest.description, skill_description());
}

#[test]
fn every_input_property_carries_a_sentence_and_names_a_board_path() {
    let manifest = manifest();
    let [for_path, check] = [0, 2].map(|n| manifest["capabilities"][n]["inputSchema"].clone());
    for input in [&for_path, &check] {
        let properties = input["properties"].as_object().unwrap();
        assert_eq!(properties.keys().collect::<Vec<_>>(), ["path"]);
        let path = &properties["path"];
        assert!(
            path["description"].as_str().unwrap().ends_with('.'),
            "{path}"
        );
        assert_eq!(
            (&path["type"], &path["pattern"], &path["format"]),
            (&json!("string"), &json!("^/"), &json!("board-path"))
        );
        assert_eq!(input["additionalProperties"], false);
    }
    assert_eq!(for_path["required"], json!(["path"]));
    assert_eq!(check.get("required"), None);
}

#[test]
fn the_check_output_schema_admits_a_null_or_string_largest_and_refuses_a_number() {
    let manifest = Rules.manifest();
    let output = &manifest.capabilities[2].output;
    let measured = |largest: Value| {
        json!({
            "passed": true,
            "measured": [{
                "rule": "/controls/c",
                "requirement": "Small.",
                "budget": "words",
                "max": 1,
                "used": 0,
                "files": [],
                "unreadable": [],
                "kind": "standing",
                "show": "failing",
                "per": "file",
                "largest": largest,
                "over": [],
            }],
            "versions": [],
            "zeros": [{
                "rule": "/rules/old-path",
                "requirement": "Delete the old path.",
                "suite": "/suites/old-path-users",
                "run": null,
                "age_s": null,
                "measures": [{"name": "remaining", "value": null}],
                "state": "unreadable",
                "code": "runs::suite::not_found",
                "kind": "standing",
                "show": "failing",
            }],
            "patterns": [{
                "rule": "/rules/lines",
                "requirement": "Cite by path.",
                "files": 1,
                "findings": [{"file": "/docs/a.md", "line": 3, "text": "main.rs:273"}],
                "omitted": null,
                "unreadable": [],
                "kind": "standing",
                "show": "edit",
            }],
            "trees": [],
            "contains": [],
            "stated": [],
            "read": [],
            "warnings": [],
        })
    };
    assert!(output.validate(&measured(Value::Null)).is_ok());
    assert!(output.validate(&measured(json!("/docs/a.md"))).is_ok());
    assert!(output.validate(&measured(json!(5))).is_err());
}

/// Each committed schema file, the plugin's golden under `types/` and the
/// copy in this repository's own board, holds, byte for byte, the canonical
/// JSON of the schema the plugin ships, so `board rules check` in a Board
/// checkout finds its copy equal to the shipped one. A `rules/*` schema is
/// what its struct generates; a `controls/*` one is the committed file.
/// `SNAPSHOTS=overwrite` rewrites both.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn each_committed_schema_and_the_boards_own_copy_is_what_its_struct_generates() {
    let crate_root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let schemas = Rules.schemas();
    let names: Vec<&str> = schemas.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, TYPES);
    for (record_type, schema) in &schemas {
        let generated = canonical_json(schema);
        for top in [
            crate_root.join("types"),
            crate_root.join("../../.board/types"),
        ] {
            let file = top.join(format!("{}.schema.json", record_type.as_str()));
            if std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite") {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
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
}

/// The compiled schema `Rules` ships for `record_type`.
fn shipped(record_type: &str) -> board_validate::Schema {
    let schemas = Rules.schemas();
    let (_, schema) = (schemas.iter())
        .find(|(name, _)| name.as_str() == record_type)
        .unwrap();
    board_validate::Schema::compile(schema.clone()).unwrap()
}

/// `base` with `fields` set.
fn with(mut base: Value, fields: &Value) -> Value {
    for (name, value) in fields.as_object().unwrap() {
        base[name] = value.clone();
    }
    base
}

/// `record` without its field `name`.
fn without(mut record: Value, name: &str) -> Value {
    record.as_object_mut().unwrap().remove(name);
    record
}

/// Each refused record is `board::record::invalid`, and its admitted twin passes.
fn pairs(schema: &board_validate::Schema, pairs: &[(Value, Value)]) {
    for (refused, admitted) in pairs {
        assert_eq!(
            schema.validate(refused).unwrap_err().code(),
            Code::RecordInvalid,
            "{refused}"
        );
        schema.validate(admitted).unwrap();
    }
}

#[test]
fn the_control_schema_refuses_a_bad_kind_show_or_sources_and_admits_their_twins() {
    let control = |fields: Value| {
        let base = json!({
            "$type": "controls/control/v1",
            "requirement": "R.",
            "purpose": "P.",
            "applies_to": ["/AGENTS.md"],
            "kind": "obligation",
            "show": "start",
            "sources": ["/controls/sources/paper"],
        });
        with(base, &fields)
    };
    let fields = |name: &str, value: Value| json!({ name: value });
    pairs(
        &shipped(CONTROL_TYPE),
        &[
            (
                control(fields("kind", json!("sometimes"))),
                control(fields("kind", json!("standing"))),
            ),
            (
                control(fields("show", json!("sometimes"))),
                control(fields("show", json!("failing"))),
            ),
            (
                control(fields("sources", json!("/evals/x"))),
                control(fields("sources", json!(["/evals/x"]))),
            ),
            (
                control(fields("urls", json!(["https://example.com/x"]))),
                control(json!({})),
            ),
            (
                control(fields("summary", json!(vec!["word"; 26].join(" ")))),
                control(fields("summary", json!(vec!["word"; 25].join(" ")))),
            ),
            (
                control(fields("summary", json!("Two\nlines."))),
                control(fields("summary", json!("One line."))),
            ),
        ],
    );
}

#[test]
fn the_rule_schema_admits_both_forms_of_show_and_refuses_an_unknown_stage_agent_or_provide() {
    let rule = |fields: Value| {
        let base = json!({
            "$type": "rules/rule/v2",
            "requirement": "A reviewer follows the review skill.",
            "purpose": "Every review checks the same things.",
            "show": {"stage": "review", "agent": "reviewer"},
            "provides": {"provide": "skill", "file": "/skills/review/SKILL.md"},
        });
        with(base, &fields)
    };
    let fields = |name: &str, value: Value| json!({ name: value });
    let schema = shipped(RuleRecord::TYPE);
    schema
        .validate(&rule(fields("show", json!("edit"))))
        .unwrap();
    pairs(
        &schema,
        &[
            (
                rule(fields(
                    "show",
                    json!({"stage": "deploy", "agent": "reviewer"}),
                )),
                rule(fields(
                    "show",
                    json!({"stage": "land", "agent": "reviewer"}),
                )),
            ),
            (
                rule(fields(
                    "show",
                    json!({"stage": "review", "agent": "designer"}),
                )),
                rule(fields("show", json!({"stage": "review", "agent": "ux"}))),
            ),
            (
                rule(fields("show", json!({"stage": "review"}))),
                rule(fields("show", json!({"stage": "review", "agent": "lead"}))),
            ),
            (
                rule(fields(
                    "show",
                    json!({"stage": "review", "agent": "lead", "why": "x"}),
                )),
                rule(json!({})),
            ),
            (without(rule(json!({})), "provides"), rule(json!({}))),
            (
                rule(fields(
                    "provides",
                    json!({"provide": "prompt", "file": "/c.md"}),
                )),
                rule(fields(
                    "provides",
                    json!({"provide": "context", "file": "/c.md"}),
                )),
            ),
            (
                rule(fields("provides", json!({"provide": "skill"}))),
                rule(fields(
                    "provides",
                    json!({"provide": "skill", "file": "/s/SKILL.md"}),
                )),
            ),
        ],
    );
}

#[test]
fn the_source_schema_refuses_a_bad_url_or_date_or_a_missing_field_and_admits_their_twins() {
    let source = |fields: Value| {
        let base = json!({
            "$type": "controls/source/v1",
            "url": "https://example.com/paper",
            "title": "A paper.",
            "read_on": "2026-11-01",
            "why": "It measures the cost.",
        });
        with(base, &fields)
    };
    let fields = |name: &str, value: Value| json!({ name: value });
    pairs(
        &shipped("controls/source/v1"),
        &[
            (
                source(fields("url", json!("ftp://example.com/x"))),
                source(fields("url", json!("https://example.com/x"))),
            ),
            (
                source(fields("url", json!("/controls/sources/x"))),
                source(json!({})),
            ),
            (
                source(fields("read_on", json!("yesterday"))),
                source(fields("read_on", json!("2026-10-31"))),
            ),
            (without(source(json!({})), "why"), source(json!({}))),
            (
                source(fields("urls", json!(["https://example.com/x"]))),
                source(json!({})),
            ),
        ],
    );
}

#[test]
fn the_shipped_schema_refuses_a_bad_rule_or_purpose_and_admits_its_twin() {
    let schema = shipped(CONTROL_TYPE);
    let control = |rule: Value| {
        json!({
            "$type": "controls/control/v1",
            "requirement": "R.",
            "purpose": "P.",
            "applies_to": ["/AGENTS.md"],
            "rule": rule,
        })
    };
    let budget = |per: &str| json!({"check": "budget", "unit": "words", "max": 1, "per": per});
    let judged = json!({"check": "judged", "rubric": "/rubrics/plain.md"});
    let pattern =
        |quote: &str| json!({"check": "pattern", "file": "/private/names.txt", "quote": quote});
    let version = json!({"check": "version", "at_least": "1.2", "capture": "v(\\d+)"});
    for (refused, admitted) in [
        (control(budget("directory")), control(budget("file"))),
        (
            json!({"$type": "controls/control/v1", "requirement": "R.", "purpose": null}),
            json!({"$type": "controls/control/v1", "requirement": "R.", "purpose": "P."}),
        ),
        (control(pattern("all")), control(pattern("match-only"))),
        // A field of another kind, though its kind's own fields are all there.
        (
            control(json!({"check": "budget", "unit": "words", "max": 1, "rubric": "/r.md"})),
            control(budget("total")),
        ),
        (
            control(json!({"check": "judged", "rubric": "/r.md", "quote": "pattern"})),
            control(judged.clone()),
        ),
        // A field no kind names.
        (
            control(json!({"check": "judged", "rubric": "/r.md", "note": "x"})),
            control(judged.clone()),
        ),
        // A kind's fields without the check that names it, or under another's.
        (
            control(json!({"unit": "words", "max": 1})),
            control(json!({"check": "budget", "unit": "words", "max": 1})),
        ),
        (
            control(json!({"check": "version", "unit": "words", "max": 1})),
            control(json!({"check": "budget", "unit": "words", "max": 1})),
        ),
        // A check this Board does not know.
        (control(json!({"check": "count"})), control(version.clone())),
        // A kind without a field it requires.
        (
            control(json!({"check": "pattern", "file": "/private/names.txt"})),
            control(pattern("pattern")),
        ),
        (
            control(json!({"check": "version", "at_least": "1.2"})),
            control(version),
        ),
        // The fields as the rule held them before it named its kind.
        (
            control(json!({"budget": "words", "max": 1})),
            control(budget("total")),
        ),
        (control(Value::Null), control(judged)),
        (control(json!({})), control(pattern("pattern"))),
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
fn a_rule_names_its_checker_checker_and_its_source_has_its_own_type_and_the_old_names_are_refused()
{
    let rubric = json!({"check": "judged", "rubric": "/rubrics/plain.md"});
    let rule = |field: &str, tag: &str| json!({"$type": tag, "requirement": "R.", "purpose": "P.", field: rubric.clone()});
    let schema = shipped(RuleRecord::TYPE);
    assert_eq!(
        schema
            .validate(&rule("rule", RuleRecord::TYPE))
            .unwrap_err()
            .code(),
        Code::RecordInvalid
    );
    let references = schema.references(&rule("checker", RuleRecord::TYPE));
    assert_eq!(
        references
            .into_iter()
            .map(|each| each.pointer)
            .collect::<Vec<_>>(),
        ["/checker/rubric"]
    );
    assert!(
        shipped(CONTROL_TYPE)
            .validate(&rule("rule", CONTROL_TYPE))
            .is_ok()
    );
    let source = |tag: &str| json!({"$type": tag, "url": "https://example.com/p", "title": "T.", "read_on": "2026-11-01", "why": "W."});
    let (new, old) = (shipped(SourceRecord::TYPE), "controls/source/v1");
    assert!(new.validate(&source(SourceRecord::TYPE)).is_ok());
    assert_eq!(
        new.validate(&source(old)).unwrap_err().code(),
        Code::RecordInvalid
    );
}

#[test]
fn a_rule_may_name_the_suite_that_judges_it_by_reference_and_nothing_else() {
    let schema = shipped(RuleRecord::TYPE);
    let rule = |judged_by: Value| json!({"$type": RuleRecord::TYPE, "requirement": "R.", "purpose": "P.", "judged_by": judged_by});
    let references = schema.references(&rule(json!("/suites/review")));
    let pointers: Vec<String> = references.into_iter().map(|each| each.pointer).collect();
    assert_eq!(pointers, ["/judged_by"]);
    let schemas = Rules.schemas();
    let (_, raw) = (schemas.iter())
        .find(|(name, _)| name.as_str() == RuleRecord::TYPE)
        .unwrap();
    let accepts = &raw["properties"]["judged_by"]["x-board-type"];
    assert!(
        *accepts == json!("runs/suite/v1") || *accepts == json!(["runs/suite/v1"]),
        "{accepts}"
    );
    pairs(
        &schema,
        &[
            (
                rule(json!(["/suites/review"])),
                rule(json!("/suites/review")),
            ),
            (rule(Value::Null), rule(json!("/suites/other"))),
        ],
    );
}

#[test]
fn the_sql_list_of_rule_types_names_the_type_constants() {
    let listed = format!(
        "('{}', '{}', '{}')",
        RuleRecord::TYPE,
        records::RULE_V1,
        CONTROL_TYPE
    );
    assert_eq!(records::RULE_TYPES, listed);
}

#[test]
fn a_rules_pattern_file_and_rubric_are_references_and_its_other_strings_are_not() {
    let schema = shipped(CONTROL_TYPE);
    let control = |rule: Value| json!({"$type": "controls/control/v1", "requirement": "R.", "purpose": "P.", "rule": rule});
    let pointers = |rule: Value| -> Vec<String> {
        (schema.references(&control(rule)).into_iter())
            .map(|reference| reference.pointer)
            .collect()
    };
    assert_eq!(
        pointers(json!({"check": "pattern", "file": "/names.txt", "quote": "pattern"})),
        ["/rule/file"]
    );
    assert_eq!(
        pointers(json!({"check": "judged", "rubric": "/rubrics/plain.md"})),
        ["/rule/rubric"]
    );
    assert_eq!(
        pointers(json!({"check": "version", "at_least": "1", "capture": "/v(1)"})),
        Vec::<String>::new()
    );
}

#[test]
fn a_capability_the_plugin_does_not_offer_is_refused_and_check_is_answered() {
    let (_scenario, host) = recording(&[]);
    let other: CapabilityName = "budgets".parse().unwrap();
    let refused = Rules.call(&host, &other, json!({})).unwrap_err();
    assert_eq!(refused.code, "rules::call::unknown_capability");
    assert_eq!(
        refused.message,
        "rules offers no capability budgets; it offers for-path, for-paths, for-stage, check, evaluate, from-standards, migrate, owed and report"
    );
    let check: CapabilityName = "check".parse().unwrap();
    let answered = Rules.call(&host, &check, json!({})).unwrap();
    assert_eq!(
        answered,
        json!({"passed": true, "measured": [], "versions": [], "zeros": [], "patterns": [], "trees": [], "contains": [], "stated": [], "read": [], "warnings": []})
    );
}

#[test]
fn a_malformed_path_is_refused_as_board_refs_refuses_it_and_a_well_formed_one_is_answered() {
    let (_scenario, host) = recording(&[]);
    let for_path: CapabilityName = "for-path".parse().unwrap();
    let refused = (Rules.call(&host, &for_path, json!({"path": "/docs/../x"}))).unwrap_err();
    assert_eq!(refused.code, "rules::board::refused");
    assert_eq!(refused.fields["code"], json!("board::cli::usage"));
    let answered = Rules.call(&host, &for_path, json!({"path": "/docs/x"}));
    assert_eq!(answered.unwrap(), json!({"rules": []}));
}

#[test]
fn evaluate_takes_at_least_one_control_by_path_and_one_named_part_each_with_a_sentence() {
    let parsed = Rules.manifest();
    let input = &parsed.capabilities[3].input;
    let given = |controls: Value, parts: Value| json!({"rules": controls, "parts": parts});
    for (refused, admitted) in [
        (
            given(json!([]), json!({"a": "x"})),
            given(json!(["/c"]), json!({"a": "x"})),
        ),
        (
            given(json!(["c"]), json!({"a": "x"})),
            given(json!(["/c"]), json!({"a": "x"})),
        ),
        (
            given(json!(["/c"]), json!({})),
            given(json!(["/c"]), json!({"a": ""})),
        ),
        (
            given(json!(["/c"]), json!({"a": 1})),
            given(json!(["/c"]), json!({"a": "1"})),
        ),
    ] {
        assert!(input.validate(&refused).is_err(), "{refused}");
        input.validate(&admitted).unwrap();
    }
    let schema = &manifest()["capabilities"][3]["inputSchema"];
    for name in ["rules", "parts"] {
        let description = schema["properties"][name]["description"].as_str().unwrap();
        assert!(description.ends_with('.'), "{description}");
    }
}

#[test]
fn the_for_path_output_schema_admits_each_kind_of_rule_or_null_and_refuses_it_left_out() {
    let manifest = Rules.manifest();
    let output = &manifest.capabilities[0].output;
    let applying = |rule: Option<Value>| {
        let mut item = json!({
            "rule": "/controls/c",
            "requirement": "R.",
            "purpose": "P.",
            "kind": "standing",
            "show": "edit",
        });
        if let Some(rule) = rule {
            item["checker"] = rule;
        }
        json!({"rules": [item]})
    };
    for rule in [
        Value::Null,
        json!({"check": "budget", "unit": "words", "max": 1}),
        json!({"check": "budget", "unit": "bytes", "max": 1, "per": "file"}),
        json!({"check": "pattern", "file": "/private/names.txt", "quote": "match-only"}),
        json!({"check": "judged", "rubric": "/rubrics/plain.md"}),
        json!({"check": "version", "at_least": "1.2", "capture": "v([0-9.]+)"}),
    ] {
        output
            .validate(&applying(Some(rule.clone())))
            .unwrap_or_else(|e| panic!("{rule:?}: {e:?}"));
    }
    assert!(output.validate(&applying(None)).is_err());
    assert!(output.validate(&applying(Some(json!(1)))).is_err());
    let untagged = json!({"budget": "words", "max": 1});
    assert!(output.validate(&applying(Some(untagged))).is_err());
}

#[test]
fn a_rule_whose_check_is_not_a_string_is_an_invalid_type_and_one_left_out_is_missing() {
    use records::Checker;
    let read =
        |rule: Value| serde_json::from_value::<Checker>(rule).map_err(|error| error.to_string());
    let number = read(json!({"check": 5})).unwrap_err();
    assert!(
        number.starts_with("invalid type: integer `5`, expected a string"),
        "{number}"
    );
    let missing = read(json!({"quote": "verbatim"})).unwrap_err();
    assert_eq!(missing, "missing field `check`");
    let unknown = read(json!({"check": "later", "at": 5})).unwrap();
    assert_eq!(
        unknown,
        Checker::Other(
            json!({"check": "later", "at": 5})
                .as_object()
                .unwrap()
                .clone()
        )
    );
}

/// A `rules/rule/v1` record on `src/*` whose checker is `checker`.
fn ruled(checker: Value) -> Value {
    let mut rule = json!({
        "$type": "rules/rule/v2",
        "requirement": "R.",
        "purpose": "P.",
        "paths": ["src/*"],
    });
    rule["checker"] = checker;
    rule
}

/// A zero checker on `/suites/old-path-users` with `fields` added.
fn zero(fields: &Value) -> Value {
    let base =
        json!({"check": "zero", "suite": "/suites/old-path-users", "measures": ["remaining"]});
    with(base, fields)
}

#[test]
fn the_schema_refuses_a_zero_rule_with_no_measures_and_admits_one_with_one() {
    let names = |count: usize| json!((0..count).map(|n| format!("m{n}")).collect::<Vec<_>>());
    let measures = |value: Value| ruled(zero(&json!({"measures": value})));
    pairs(
        &shipped(RuleRecord::TYPE),
        &[
            (measures(json!([])), measures(json!(["remaining"]))),
            (measures(names(9)), measures(names(8))),
            (measures(json!([""])), measures(json!(["r"]))),
            (
                measures(json!(["r".repeat(65)])),
                measures(json!(["r".repeat(64)])),
            ),
            (
                measures(json!(["remaining", "remaining"])),
                measures(json!(["remaining", "unknown"])),
            ),
            (
                ruled(without(zero(&json!({})), "suite")),
                ruled(zero(&json!({}))),
            ),
            (
                ruled(zero(&json!({"suite": "suites/old-path-users"}))),
                ruled(zero(&json!({}))),
            ),
            (
                ruled(without(zero(&json!({})), "measures")),
                ruled(zero(&json!({}))),
            ),
        ],
    );
}

#[test]
fn the_schema_refuses_within_days_of_0_and_admits_1() {
    let within = |days: Value| ruled(zero(&json!({"within_days": days})));
    pairs(
        &shipped(RuleRecord::TYPE),
        &[
            (within(json!(0)), within(json!(1))),
            (within(json!(366)), within(json!(365))),
            (within(json!(1.5)), within(json!(2))),
            // A zero rule's field under another kind.
            (
                ruled(json!({"check": "judged", "rubric": "/r.md", "within_days": 1})),
                ruled(json!({"check": "judged", "rubric": "/r.md"})),
            ),
        ],
    );
}

/// A `rules/rule/v2` record on `docs/*` whose checker is `checker`.
fn ruled_v2(checker: Value) -> Value {
    let mut rule = json!({
        "$type": "rules/rule/v2",
        "requirement": "R.",
        "purpose": "P.",
        "paths": ["docs/*"],
    });
    rule["checker"] = checker;
    rule
}

/// A tree checker counting words by level, with `fields` added.
fn tree(fields: &Value) -> Value {
    with(
        json!({"check": "tree", "unit": "words", "levels": [400, 800, 1600, 3200]}),
        fields,
    )
}

#[test]
fn the_v2_schema_admits_a_tree_and_an_exists_rule_and_the_frozen_v1_schema_refuses_both() {
    let v2 = shipped("rules/rule/v2");
    let full = tree(&json!({"exclude": ["docs/decisions/*"], "links": true}));
    for checker in [tree(&json!({})), full, json!({"check": "exists"})] {
        v2.validate(&ruled_v2(checker.clone())).unwrap();
        let mut v1 = ruled_v2(checker.clone());
        v1["$type"] = json!("rules/rule/v1");
        let refused = shipped("rules/rule/v1").validate(&v1).unwrap_err();
        assert_eq!(refused.code(), Code::RecordInvalid, "{checker}");
    }
    let budget = json!({"check": "budget", "unit": "words", "max": 5});
    let mut v1 = ruled_v2(budget.clone());
    v1["$type"] = json!("rules/rule/v1");
    shipped("rules/rule/v1").validate(&v1).unwrap();
    v2.validate(&ruled_v2(budget)).unwrap();
}

#[test]
fn the_v2_schema_refuses_a_tree_rule_with_bad_levels_or_another_kinds_field_and_admits_twins() {
    let levels = |levels: Value| ruled_v2(tree(&json!({"levels": levels})));
    pairs(
        &shipped("rules/rule/v2"),
        &[
            (levels(json!([])), levels(json!([400]))),
            (
                levels(json!([1, 2, 3, 4, 5, 6, 7, 8, 9])),
                levels(json!([1, 2, 3, 4, 5, 6, 7, 8])),
            ),
            (levels(json!([-1])), levels(json!([0]))),
            (
                ruled_v2(without(tree(&json!({})), "levels")),
                ruled_v2(tree(&json!({}))),
            ),
            (
                ruled_v2(without(tree(&json!({})), "unit")),
                ruled_v2(tree(&json!({}))),
            ),
            (
                ruled_v2(tree(&json!({"max": 5}))),
                ruled_v2(tree(&json!({}))),
            ),
            (
                ruled_v2(tree(&json!({"links": "yes"}))),
                ruled_v2(tree(&json!({"links": false}))),
            ),
            (
                ruled_v2(tree(&json!({"exclude": [""]}))),
                ruled_v2(tree(&json!({"exclude": ["x"]}))),
            ),
            (
                ruled_v2(json!({"check": "budget", "unit": "words", "max": 5, "levels": [1]})),
                ruled_v2(json!({"check": "budget", "unit": "words", "max": 5})),
            ),
            (
                ruled_v2(json!({"check": "exists", "unit": "words"})),
                ruled_v2(json!({"check": "exists"})),
            ),
            (
                ruled_v2(
                    json!({"check": "pattern", "file": "/p.txt", "quote": "pattern", "unit": "words"}),
                ),
                ruled_v2(json!({"check": "pattern", "file": "/p.txt", "quote": "pattern"})),
            ),
        ],
    );
}

#[test]
fn a_tree_and_an_exists_checker_read_as_their_kinds_and_this_board_applies_them() {
    use records::Checker;
    let read = |value: Value| serde_json::from_value::<Checker>(value).unwrap();
    let tree = read(tree(&json!({"links": true})));
    assert!(
        matches!(&tree, Checker::Tree(rule) if rule.links == Some(true)),
        "{tree:?}"
    );
    assert!(tree.applies());
    let exists = read(json!({"check": "exists"}));
    assert!(matches!(exists, Checker::Exists(_)), "{exists:?}");
    assert!(exists.applies());
    let later = read(json!({"check": "tree", "unit": "pages", "levels": [1]}));
    assert!(!later.applies(), "{later:?}");
}

#[test]
fn the_v2_schema_admits_a_contains_rule_except_lines_and_per_directory_and_refuses_bad_twins() {
    let contains = |fields: &Value| with(json!({"check": "contains", "file": "/p.txt"}), fields);
    let pattern = |fields: &Value| {
        with(
            json!({"check": "pattern", "file": "/p.txt", "quote": "pattern"}),
            fields,
        )
    };
    let budget = |fields: &Value| {
        with(
            json!({"check": "budget", "unit": "words", "max": 5}),
            fields,
        )
    };
    pairs(
        &shipped("rules/rule/v2"),
        &[
            (
                ruled_v2(contains(&json!({"each": "yes"}))),
                ruled_v2(contains(&json!({"each": true}))),
            ),
            (
                ruled_v2(without(contains(&json!({})), "file")),
                ruled_v2(contains(&json!({}))),
            ),
            (
                ruled_v2(contains(&json!({"quote": "pattern"}))),
                ruled_v2(contains(&json!({"each": false}))),
            ),
            (
                ruled_v2(pattern(&json!({"except": [""]}))),
                ruled_v2(pattern(&json!({"except": ["src/owner/*"]}))),
            ),
            (
                ruled_v2(contains(&json!({"except": ["src/owner/*"]}))),
                ruled_v2(pattern(&json!({"except": ["src/owner/*"]}))),
            ),
            (
                ruled_v2(budget(&json!({"unit": "pages"}))),
                ruled_v2(budget(&json!({"unit": "lines"}))),
            ),
            (
                ruled_v2(budget(&json!({"per": "folder"}))),
                ruled_v2(budget(&json!({"per": "directory"}))),
            ),
            (
                ruled_v2(tree(&json!({"unit": "pages"}))),
                ruled_v2(tree(&json!({"unit": "lines"}))),
            ),
        ],
    );
    let mut v1 = ruled_v2(contains(&json!({})));
    v1["$type"] = json!("rules/rule/v1");
    let refused = shipped("rules/rule/v1").validate(&v1).unwrap_err();
    assert_eq!(refused.code(), Code::RecordInvalid);
}
