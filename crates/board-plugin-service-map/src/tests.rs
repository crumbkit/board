//! The manifest parses as Board reads it, the committed schemas are what
//! the record structs generate and refuse what they should, and a
//! capability the plugin does not offer is refused. The capabilities' own
//! tests are in the modules below; their tests through the binary are in
//! board-cli's `src/tests/built_in/service_map.rs`.

use std::path::Path;

use board_model::{Code, canonical_json};
use serde_json::json;

use super::*;

mod host;
mod listing;
mod publishing;

/// Each committed schema file holds, byte for byte, the canonical JSON of
/// the schema its struct generates. `SNAPSHOTS=overwrite` rewrites them.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema file is a golden, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schemas_are_what_their_structs_generate() {
    for (record_type, schema) in ServiceMap.schemas() {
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

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/service-map/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_as_a_built_in_one_and_describes_the_plugin_with_the_skills_description() {
    let manifest = ServiceMap.manifest();
    assert_eq!(
        (manifest.name.as_str(), manifest.version.as_str()),
        ("service-map", "0.1.0")
    );
    assert_eq!(manifest.run, Vec::<String>::new());
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, [Need::TYPE, Provide::TYPE]);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["publish", "list"]);
    assert_eq!(super::manifest()["description"], skill_description());
}

#[test]
fn no_capability_is_given_any_variable_beyond_boards_own() {
    for capability in super::manifest()["capabilities"].as_array().unwrap() {
        assert_eq!(capability["env"], json!([]), "{}", capability["name"]);
    }
}

#[test]
fn every_input_property_carries_a_sentence_that_says_what_it_means() {
    let manifest = super::manifest();
    let mut described = Vec::new();
    for capability in manifest["capabilities"].as_array().unwrap() {
        let input = &capability["inputSchema"];
        assert_eq!(input["additionalProperties"], false);
        for (name, property) in input["properties"].as_object().unwrap() {
            let sentence = property["description"].as_str().unwrap();
            assert!(sentence.ends_with('.'), "{name}: {sentence}");
            described.push(format!("{}.{name}", capability["name"].as_str().unwrap()));
        }
    }
    assert_eq!(described, ["publish.mounted", "publish.repo", "list.repo"]);
}

fn compiled(index: usize) -> board_validate::Schema {
    board_validate::Schema::compile(ServiceMap.schemas().remove(index).1).unwrap()
}

/// A need as `publish` writes it, with `fields` added or replacing its own.
pub(crate) fn need(fields: &Value) -> Value {
    let mut record = json!({
        "$type": "service-map/need/v1",
        "consumer": "github.com/acme/harness",
        "file": "mxv.toml",
        "line": 9,
        "provider": {"repo": "github.com/acme/dispatcher"},
        "from": "http",
        "variables": [
            {"name": "DISPATCHER_URL", "unit": "runner", "file": "starmap.toml", "required": true}
        ],
    });
    for (name, value) in fields.as_object().unwrap() {
        record[name] = value.clone();
    }
    record
}

#[test]
fn the_need_schema_refuses_an_unknown_field_a_value_or_two_providers_and_admits_the_twins() {
    let schema = compiled(0);
    schema.validate(&need(&json!({}))).unwrap();
    schema
        .validate(&need(&json!({"provider": {"contract": "billing"}})))
        .unwrap();
    for refused in [
        need(&json!({"value": "postgres://example"})),
        need(&json!({"provider": {"repo": "github.com/acme/dispatcher", "contract": "billing"}})),
        need(
            &json!({"variables": [{"name": "X", "unit": "runner", "file": "starmap.toml", "required": true, "secret": "op://vault/item"}]}),
        ),
        need(&json!({"consumer": "not an origin"})),
    ] {
        assert_eq!(
            schema.validate(&refused).unwrap_err().code(),
            Code::RecordInvalid,
            "{refused}"
        );
    }
}

#[test]
fn the_provide_schema_refuses_an_unknown_kind_and_admits_each_of_mxvs_four() {
    let schema = compiled(1);
    let provide = |kind: &str| json!({"$type": "service-map/provide/v1", "repo": "github.com/acme/dispatcher", "kind": kind, "unit": "dispatcher"});
    for kind in ["port", "route", "unit", "socket"] {
        schema.validate(&provide(kind)).unwrap();
    }
    assert_eq!(
        schema.validate(&provide("queue")).unwrap_err().code(),
        Code::RecordInvalid
    );
    let mut socket = provide("socket");
    socket["socket"] = json!({"path": "run/db.sock", "file": "mxv.toml", "line": 14});
    schema.validate(&socket).unwrap();
    socket["socket"]["mode"] = json!("0600");
    assert_eq!(
        schema.validate(&socket).unwrap_err().code(),
        Code::RecordInvalid
    );
}

#[test]
fn a_capability_the_plugin_does_not_offer_is_refused_and_one_it_offers_runs() {
    let other: CapabilityName = "resolve".parse().unwrap();
    let host = host::Real::new();
    let refused = ServiceMap.call(&host, &other, json!({})).unwrap_err();
    assert_eq!(refused.code, "service-map::call::unknown_capability");
    assert_eq!(
        refused.message,
        "service-map offers no capability resolve; it offers publish, list"
    );
    let known: CapabilityName = "list".parse().unwrap();
    let listed = ServiceMap.call(&host, &known, json!({})).unwrap();
    assert_eq!(listed, json!({"needs": [], "unclaimed": []}));
}
