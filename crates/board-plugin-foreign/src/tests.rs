//! The manifest parses and carries the skill's description, the committed
//! schema is what its struct generates and holds `board` local, a record
//! is admitted while its malformed twins are refused, and a title makes the
//! slug it should. The tests through the binary, in `board-cli`, cover the
//! capabilities.

use std::path::Path;

use board_model::canonical_json;
use serde_json::json;

use super::*;

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/foreign/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_names_the_type_and_capabilities_and_has_the_skills_description() {
    let manifest = Foreign.manifest();
    assert_eq!(manifest.name.as_str(), "foreign");
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, ["foreign/ref/v1"]);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["add", "resolve", "list"]);
    assert_eq!(manifest.description, skill_description());
}

/// The committed schema file is the schema the struct generates.
/// `SNAPSHOTS=overwrite` rewrites it.
#[expect(
    clippy::disallowed_methods,
    reason = "the schema files are goldens, selected and written as crumbkit-test's are"
)]
#[test]
fn the_committed_schema_is_what_its_struct_generates() {
    let types = Path::new(env!("CARGO_MANIFEST_DIR")).join("types");
    let overwrite = std::env::var("SNAPSHOTS").as_deref() == Ok("overwrite");
    for (record_type, schema) in Foreign.schemas() {
        let file = types.join(format!("{}.schema.json", record_type.as_str()));
        let generated = canonical_json(&schema);
        if overwrite {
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

fn schema() -> Value {
    Foreign.schemas().remove(0).1
}

#[test]
fn the_schema_refuses_unknown_fields_lives_in_foreign_and_holds_board_local() {
    let schema = schema();
    assert_eq!(schema["additionalProperties"], json!(false));
    assert_eq!(schema["x-board-folder"], json!("/foreign/"));
    let board = &schema["properties"]["board"];
    assert_eq!(
        (&board["x-board-local"], &board["x-board-type"]),
        (&json!(true), &json!("board/repo/v2"))
    );
}

/// A reference needs a one-line title; `board` and `id` come together; an
/// id is a record id and a url a page.
#[test]
fn a_record_with_a_malformed_field_is_refused_and_its_twin_is_admitted() {
    let compiled = board_validate::Schema::compile(schema()).unwrap();
    let record = json!({
        "$type": "foreign/ref/v1",
        "title": "Ana's release task",
        "description": "The task the team tracks the release by.",
        "board": "/repositories/octo/notes",
        "id": "01h8xgjwbwbkphmq0aqfj1kzy6",
        "url": "https://example.com/release",
    });
    compiled.validate(&record).unwrap();
    let concept = json!({"$type": "foreign/ref/v1", "title": "The spring offsite"});
    compiled.validate(&concept).unwrap();
    for (key, value) in [
        ("title", json!("two\nlines")),
        ("title", json!("word ".repeat(26).trim())),
        ("board", json!("repositories/octo/notes")),
        ("id", json!("not-an-id")),
        ("url", json!("example.com/release")),
        ("path", json!("/repos/notes/tasks/release.md")),
    ] {
        let mut refused = record.clone();
        refused[key] = value;
        assert!(compiled.validate(&refused).is_err(), "{key}");
    }
    for alone in ["board", "id"] {
        let mut half = record.clone();
        half.as_object_mut().unwrap().remove(alone);
        assert!(compiled.validate(&half).is_err(), "{alone} left out");
    }
}

#[test]
fn a_title_makes_a_slug_of_its_ascii_letters_and_digits() {
    assert_eq!(add::slug("Ana's release task"), "ana-s-release-task");
    assert_eq!(add::slug("  Q4 -- planning!  "), "q4-planning");
    assert_eq!(add::slug("日本"), "");
    assert_eq!(add::slug(&"a".repeat(80)).len(), 60);
}
