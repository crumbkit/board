//! The manifest parses and carries the skill's description, the committed
//! schema is what its struct generates and holds its references local, a
//! record is admitted while its malformed twins are refused, and a
//! project's name, board and realm are read from its path and its parents.
//! The tests through the binary, in `board-cli`, cover the capabilities.

use std::collections::BTreeMap;

use board_model::canonical_json;
use serde_json::json;

use super::*;
use crate::read::{board_of, lineage, name_of};

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/projects/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_names_the_type_and_capabilities_and_has_the_skills_description() {
    let manifest = Projects.manifest();
    assert_eq!(manifest.name.as_str(), "projects");
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, ["projects/project/v1", "projects/proposal/v1"]);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["list", "show", "new", "edit", "check", "migrate"]);
    assert_eq!(manifest.description, skill_description());
}

/// Each committed schema file is the schema its struct generates.
#[test]
fn each_committed_schema_is_what_its_struct_generates() {
    let committed = [
        include_str!("../types/projects/project/v1.schema.json"),
        include_str!("../types/projects/proposal/v1.schema.json"),
    ];
    for ((name, schema), committed) in Projects.schemas().into_iter().zip(committed) {
        let generated = canonical_json(&schema);
        assert!(
            committed.as_bytes() == generated.as_bytes(),
            "types/{}.schema.json differs from what its struct generates:\n{}",
            name.as_str(),
            String::from_utf8_lossy(generated.as_bytes())
        );
    }
}

/// A proposal is admitted with its entries and pointers, and refused with
/// an unknown field, an evidence kind it does not name or a name that is
/// not a slug.
#[test]
fn a_proposal_with_a_malformed_field_is_refused_and_its_twin_is_admitted() {
    let compiled = board_validate::Schema::compile(Projects.schemas().remove(1).1).unwrap();
    let full = json!({
        "$type": "projects/proposal/v1",
        "made": "2026-12-02T09:00:00Z",
        "projects": [{
            "name": "maps", "title": "Maps", "status": "active", "task": "/tasks/maps.md",
            "blob": "0123456789abcdef0123456789abcdef01234567",
            "folder": "/projects/maps",
            "evidence": [{"kind": "decision-refs", "record": "/projects/maps/decisions/d"}],
        }],
        "pointers": [{"path": "/projects/crew", "target": "/repos/notes/projects/crew",
            "refs": [], "delete": true}],
    });
    compiled.validate(&full).unwrap();
    for (pointer, value) in [
        ("/projects/0/colour", json!("red")),
        ("/projects/0/evidence/0/kind", json!("title")),
        ("/projects/0/name", json!("Maps")),
    ] {
        let mut refused = full.clone();
        let (parent, key) = pointer.rsplit_once('/').unwrap();
        refused.pointer_mut(parent).unwrap()[key] = value;
        assert!(compiled.validate(&refused).is_err(), "{pointer}");
    }
}

/// `plans.open` that left questions out at its limit leaves them
/// unavailable, so a count never reads a part as the whole; its whole twin
/// gives every question.
#[test]
fn a_truncated_plans_open_answer_is_unavailable_and_its_whole_twin_is_read() {
    let question = json!({"path": "/projects/a/questions/q"});
    let whole = json!({"questions": [question.clone()], "truncated": false});
    assert_eq!(crate::read::questions(&whole), Ok(vec![question.clone()]));
    let cut = json!({"questions": [question.clone()], "truncated": true});
    assert_eq!(
        crate::read::questions(&cut),
        Err("projects::questions::truncated".to_owned())
    );
}

fn schema() -> Value {
    Projects.schemas().remove(0).1
}

#[test]
fn the_schema_refuses_unknown_fields_lives_in_projects_and_holds_each_reference_local() {
    let schema = schema();
    assert_eq!(schema["additionalProperties"], json!(false));
    assert_eq!(schema["x-board-folder"], json!("/projects/"));
    let properties = &schema["properties"];
    let parent = &properties["parent"];
    assert_eq!(
        (
            &parent["x-board-type"],
            &parent["x-board-local"],
            &parent["x-board-part-of"]
        ),
        (&json!("projects/project/v1"), &json!(true), &json!(true))
    );
    for (field, kind) in [
        ("repositories", "board/repo/v2"),
        ("tasks", "tasks/task/v3"),
    ] {
        let items = &properties[field]["items"];
        assert_eq!(
            (&items["x-board-type"], &items["x-board-local"]),
            (&json!(kind), &json!(true)),
            "{field}"
        );
    }
}

/// A project needs a title and a status; `reason` comes with `paused` and
/// `dropped` alone.
#[test]
fn a_record_with_a_malformed_field_is_refused_and_its_twin_is_admitted() {
    let compiled = board_validate::Schema::compile(schema()).unwrap();
    let full = json!({
        "$type": "projects/project/v1",
        "title": "Board",
        "status": "active",
        "parent": "/projects/home.md",
        "repositories": ["/repositories/crumbkit/board"],
        "tasks": ["/tasks/ship.md"],
    });
    compiled.validate(&full).unwrap();
    for status in ["paused", "dropped"] {
        let mut admitted = full.clone();
        admitted["status"] = json!(status);
        admitted["reason"] = json!("Waits on the owner");
        compiled.validate(&admitted).unwrap();
        admitted.as_object_mut().unwrap().remove("reason");
        assert!(
            compiled.validate(&admitted).is_err(),
            "{status} without reason"
        );
    }
    for (key, value) in [
        ("path", json!("/repos/notes/projects/board.md")),
        ("reason", json!("Not paused")),
        ("status", json!("archived")),
        ("title", json!(7)),
    ] {
        let mut refused = full.clone();
        refused[key] = value;
        assert!(compiled.validate(&refused).is_err(), "{key}");
    }
    let mut done = full.clone();
    done["status"] = json!("done");
    compiled.validate(&done).unwrap();
}

#[test]
fn a_project_is_named_by_its_file_at_the_top_of_projects_and_nowhere_else() {
    assert_eq!(name_of("projects/board.md"), Some("board"));
    assert_eq!(name_of("projects/board-app.md"), Some("board-app"));
    assert_eq!(name_of("projects/board/notes.md"), None);
    assert_eq!(name_of("projects/board.json"), None);
    assert_eq!(name_of("tasks/board.md"), None);
}

#[test]
fn a_projects_board_is_its_logical_path_without_its_path_in_that_board() {
    assert_eq!(board_of("/projects/board.md", "projects/board.md"), "/");
    assert_eq!(
        board_of("/repos/notes/projects/team.md", "projects/team.md"),
        "/repos/notes"
    );
}

/// `parents` by path, each `None` for a project without one.
fn parents(links: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
    (links.iter())
        .map(|(path, parent)| ((*path).to_owned(), parent.map(str::to_owned)))
        .collect()
}

#[test]
fn a_three_level_tree_gives_each_project_its_ancestors_realm_first_and_the_realm_at_the_top() {
    let links = parents(&[
        ("/a.md", None),
        ("/b.md", Some("/a.md")),
        ("/c.md", Some("/b.md")),
    ]);
    assert_eq!(
        lineage(&links, "/c.md"),
        (
            vec!["/a.md".to_owned(), "/b.md".to_owned()],
            "/a.md".to_owned()
        )
    );
    assert_eq!(lineage(&links, "/a.md"), (vec![], "/a.md".to_owned()));
}

#[test]
fn a_parent_that_is_no_project_ends_the_chain_and_a_loop_gives_its_members_one_realm() {
    let dangling = parents(&[("/b.md", Some("/gone.md")), ("/c.md", Some("/b.md"))]);
    assert_eq!(
        lineage(&dangling, "/c.md"),
        (vec!["/b.md".to_owned()], "/b.md".to_owned())
    );
    let looped = parents(&[
        ("/a.md", Some("/c.md")),
        ("/b.md", Some("/a.md")),
        ("/c.md", Some("/b.md")),
        ("/d.md", Some("/c.md")),
    ]);
    let realms: Vec<String> = ["/a.md", "/b.md", "/c.md", "/d.md"]
        .iter()
        .map(|path| lineage(&looped, path).1)
        .collect();
    assert_eq!(realms, ["/a.md", "/a.md", "/a.md", "/a.md"]);
}
