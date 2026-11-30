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

/// A board opened as a Board with no build string opens, which keeps no
/// decisions and so stores no probe of a mounted repository.
fn opened(scenario: &board_scenario::Scenario) -> board_ops::Board {
    let mut board = board_ops::Board::open(scenario.workdir(), None).unwrap();
    board.build_in(&[&Foreign]);
    board
}

/// With no probe row for the mount, as a Board built outside a git
/// checkout leaves the index, resolve reads the mounted clone's origin
/// itself and still finds the far record.
#[test]
fn resolve_reads_a_mounts_origin_from_its_clone_when_the_index_holds_no_probe() {
    use board_scenario::{Item, Scenario};
    let far = Scenario::new();
    let item = r#"{"$id": "01h8xgjwbwbkphmq0aqfj1kzy6", "$type": "notes/item/v1", "title": "Release Board", "status": "open"}"#;
    let commit = far.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        (
            ".board/types/notes/item/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("items/release.json", item),
    ]);
    far.write(
        ".git/config",
        Item::Appended("[remote \"origin\"]\n\turl = git@github.com:octo/notes.git\n"),
    );
    let near = Scenario::new();
    near.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    )
    .write(
        "repos/notes.json",
        Item::File(&board_scenario::seed::mount_of(&far.path(), commit)),
    )
    .write(
        "repositories/octo/notes.json",
        Item::File(r#"{"$type": "board/repo/v2", "remote": "octo/notes"}"#),
    )
    .write(
        "foreign/release.json",
        Item::File(
            r#"{"$type": "foreign/ref/v1", "title": "Release", "board": "/repositories/octo/notes", "id": "01h8xgjwbwbkphmq0aqfj1kzy6"}"#,
        ),
    );
    let board = opened(&near);
    board
        .plugin_enable(None, None, &"foreign".parse().unwrap(), &[])
        .unwrap();
    let board = opened(&near);
    let probes = board
        .query("SELECT count(*) FROM probes", 1, None, None)
        .unwrap();
    assert_eq!(probes.rows, [[json!(0)]], "the index holds no probe");
    let target: board_plugin::Target = "foreign.resolve".parse().unwrap();
    let input = json!({"paths": ["/foreign/release"]}).to_string();
    let answer = board
        .call(&target, input.as_bytes(), &board_ops::Plugins::default())
        .map_err(|failed| failed.refusal())
        .unwrap();
    assert_eq!(
        answer.output["rows"][0],
        json!({
            "path": "/foreign/release",
            "state": "resolved",
            "read": "/repos/notes/items/release",
            "title": "Release Board",
            "status": "open",
        })
    );
}
