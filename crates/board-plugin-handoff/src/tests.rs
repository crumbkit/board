//! The manifest parses and carries the skill's description, the committed
//! schema is what its struct generates and admits a record while refusing
//! its malformed twins, and the pure parts of each capability: where a
//! record goes, the superseded edit, and what adopt reads from a path.
//! The tests through the binary, in `board-cli`, cover the capabilities.

use std::path::Path;

use board_model::canonical_json;
use serde_json::json;

use super::*;
use crate::adopt::{Inferred, date_in, heading, infer, moment_of};
use crate::doc::board::board_of;
use crate::doc::{
    Front, carried, file_name, folder, free_path, slug, split, subject_of, superseded,
};
use crate::records::{Kind, Role, Status};
use crate::write::raced;

/// The `description` of SKILL.md's frontmatter, a single-quoted YAML
/// scalar on one line.
fn skill_description() -> String {
    let skill = include_str!("../../../plugins/handoff/skills/handoff-records/SKILL.md");
    let line = (skill.lines())
        .find_map(|line| line.strip_prefix("description: "))
        .unwrap();
    let quoted = line.strip_prefix('\'').unwrap().strip_suffix('\'').unwrap();
    quoted.replace("''", "'")
}

#[test]
fn the_manifest_parses_names_the_type_and_capabilities_and_has_the_skills_description() {
    let manifest = Handoff.manifest();
    assert_eq!(manifest.name.as_str(), "handoff");
    let types: Vec<&str> = manifest.types.iter().map(RecordType::as_str).collect();
    assert_eq!(types, ["handoff/doc/v1"]);
    let names: Vec<&str> = (manifest.capabilities.iter())
        .map(|capability| capability.name.as_str())
        .collect();
    assert_eq!(names, ["write", "show", "list", "adopt"]);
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
    for (record_type, schema) in Handoff.schemas() {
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

fn record() -> Value {
    json!({
        "$type": "handoff/doc/v1",
        "title": "Lead handoff",
        "kind": "handoff",
        "subject": "/projects/lead",
        "role": "lead",
        "by": {"session": "local_ab12"},
        "written": "2026-11-25T00:47:48Z",
        "status": "current",
    })
}

#[test]
fn a_record_with_a_malformed_field_is_refused_and_its_twin_is_admitted() {
    let compiled = board_validate::Schema::compile(Handoff.schemas().remove(0).1).unwrap();
    compiled.validate(&record()).unwrap();
    let mut superseded = record();
    superseded["status"] = json!("superseded");
    superseded["superseded_by"] = json!("/projects/lead/handoffs/20261126T000000Z-next.md");
    compiled.validate(&superseded).unwrap();
    let mut unnamed = superseded.clone();
    unnamed.as_object_mut().unwrap().remove("superseded_by");
    assert!(
        compiled.validate(&unnamed).is_err(),
        "superseded needs superseded_by"
    );
    for (key, value) in [
        ("kind", json!("note")),
        ("role", json!("boss")),
        ("status", json!("old")),
        ("title", json!("")),
        ("written", json!("25 November")),
        ("by", json!({})),
        ("subject", json!(7)),
        ("owner", json!("ana")),
    ] {
        let mut refused = record();
        refused[key] = value;
        assert!(compiled.validate(&refused).is_err(), "{key}");
    }
    for key in ["title", "kind", "subject", "by", "written", "status"] {
        let mut missing = record();
        missing.as_object_mut().unwrap().remove(key);
        assert!(compiled.validate(&missing).is_err(), "{key}");
    }
    let mut roleless = record();
    roleless.as_object_mut().unwrap().remove("role");
    compiled.validate(&roleless).unwrap();
    roleless["kind"] = json!("role-state");
    assert!(
        compiled.validate(&roleless).is_err(),
        "role state needs a role"
    );
}

#[test]
fn a_record_goes_in_its_kinds_folder_beside_its_subject_named_by_time_and_title() {
    assert_eq!(
        folder("/projects/lead", Kind::Handoff, None),
        "/projects/lead/handoffs/"
    );
    assert_eq!(
        folder("/projects/lead/", Kind::Research, None),
        "/projects/lead/research/"
    );
    assert_eq!(
        folder("/changes/x", Kind::Retro, None),
        "/changes/x/retros/"
    );
    assert_eq!(
        folder("/projects/lead", Kind::RoleState, Some(Role::Orchestrator)),
        "/projects/lead/roles/orchestrator/"
    );
    assert_eq!(
        folder("/tasks/fix.md", Kind::Handoff, None),
        "/tasks/fix/handoffs/"
    );
    assert_eq!(
        file_name(
            "2026-11-25T00:47:48Z",
            "Lead handoff: signing, CI & release!"
        ),
        "20261125T004748Z-lead-handoff-signing-ci-release.md"
    );
    assert_eq!(slug("¿Qué?"), "qu");
    assert_eq!(slug("!!!"), "untitled");
    assert_eq!(slug(&"a".repeat(80)).len(), 60);
}

#[test]
fn superseding_rewrites_only_the_status_line_and_adds_superseded_by() {
    let text = "---\n$id: \"x1\"\n$type: \"handoff/doc/v1\"\nstatus: \"current\"\ntitle: \"t\"\n---\n# Body\n\nkept\n";
    let marked = superseded(text, "/p/handoffs/b.md", "/p/handoffs/a.md").unwrap();
    assert_eq!(
        marked,
        "---\n$id: \"x1\"\n$type: \"handoff/doc/v1\"\nstatus: \"superseded\"\ntitle: \"t\"\nsuperseded_by: \"/p/handoffs/b.md\"\n---\n# Body\n\nkept\n"
    );
    let again = superseded(&marked, "/p/handoffs/c.md", "/p/handoffs/a.md").unwrap();
    assert!(again.contains("superseded_by: \"/p/handoffs/c.md\"\n"));
    assert_eq!(again.matches("superseded_by").count(), 1);
    assert!(superseded("# no frontmatter\n", "/b", "/a").is_err());
    assert!(superseded("---\ntitle: t\n---\n", "/b", "/a").is_err());
}

#[test]
fn split_keeps_the_body_byte_for_byte_and_reads_untyped_frontmatter() {
    let plain = "# Title\n\nbody\n";
    let parts = split(plain, "/a.md").unwrap();
    assert!(parts.fields.is_none());
    assert_eq!(parts.body, plain);
    let fronted = "---\ntitle: Old\nowner: ana\n---\n\n# T\r\n";
    let parts = split(fronted, "/a.md").unwrap();
    assert_eq!(
        parts.fields.unwrap(),
        json!({"title": "Old", "owner": "ana"})
            .as_object()
            .unwrap()
            .clone()
    );
    assert_eq!(parts.typed, None);
    assert_eq!(parts.body, "\n# T\r\n");
    let typed = split("---\n$type: tasks/task/v3\ntitle: t\n---\nx", "/a.md").unwrap();
    assert_eq!(typed.typed.as_deref(), Some("tasks/task/v3"));
    assert_eq!(typed.body, "x");
}

#[test]
fn adopt_reads_kind_subject_and_role_from_where_a_file_lies() {
    let inferred = |kind, subject: &str, role| Inferred {
        kind: Some(kind),
        subject: Some(subject.to_owned()),
        role,
    };
    assert_eq!(
        infer("/projects/lead/handoffs/20261125T0047Z-a.md"),
        inferred(Kind::Handoff, "/projects/lead", None)
    );
    assert_eq!(
        infer("/projects/lead/handoff-archive/a.md"),
        inferred(Kind::Handoff, "/projects/lead", None)
    );
    assert_eq!(
        infer("/projects/lead/handoff.md"),
        inferred(Kind::Handoff, "/projects/lead", None)
    );
    assert_eq!(
        infer("/projects/board/research/friction-20261125.md"),
        inferred(Kind::Research, "/projects/board", None)
    );
    assert_eq!(
        infer("/projects/board/retros/r.md"),
        inferred(Kind::Retro, "/projects/board", None)
    );
    assert_eq!(
        infer("/projects/lead/orchestrator.md"),
        inferred(Kind::RoleState, "/projects/lead", Some(Role::Orchestrator))
    );
    assert_eq!(
        infer("/projects/lead/roles/asker/a.md"),
        inferred(Kind::RoleState, "/projects/lead", Some(Role::Asker))
    );
    assert_eq!(
        infer("/handoffs/2026-11-20/a.md"),
        Inferred {
            kind: Some(Kind::Handoff),
            subject: None,
            role: None
        }
    );
    assert_eq!(infer("/projects/lead/notes.md"), Inferred::default());
    assert_eq!(
        infer("/projects/lead/handoff-2026-11-20.md"),
        inferred(Kind::Handoff, "/projects/lead", None)
    );
    // A name after `handoff-` that is not a date names a topic or a study,
    // which the path does not say is a handoff.
    for path in [
        "/projects/lead/handoff-efficiency-20261124.md",
        "/projects/deadband/handoff-cleanup.md",
    ] {
        assert_eq!(infer(path), Inferred::default(), "{path}");
    }
}

#[test]
fn adopt_reads_the_last_date_a_path_names_and_the_first_heading() {
    assert_eq!(
        date_in("/p/handoffs/20261125T0047Z-a.md").as_deref(),
        Some("2026-11-25T00:47:00Z")
    );
    assert_eq!(
        date_in("/p/handoffs/20261125T004748Z-a.md").as_deref(),
        Some("2026-11-25T00:47:48Z")
    );
    assert_eq!(
        date_in("/handoffs/2026-11-20/a.md").as_deref(),
        Some("2026-11-20T00:00:00Z")
    );
    assert_eq!(
        date_in("/p/research/x-20261125.md").as_deref(),
        Some("2026-11-25T00:00:00Z")
    );
    assert_eq!(
        date_in("/handoffs/2026-11-20/b-20261121.md").as_deref(),
        Some("2026-11-21T00:00:00Z")
    );
    assert_eq!(
        date_in("/p/handoff-archive/2026-11-22-0320.md").as_deref(),
        Some("2026-11-22T03:20:00Z")
    );
    assert_eq!(
        date_in("/p/handoff-archive/20261122-2330.md").as_deref(),
        Some("2026-11-22T23:30:00Z")
    );
    // Four digits that are no time of day, or more than four, are no time.
    assert_eq!(
        date_in("/p/2026-11-22-2561.md").as_deref(),
        Some("2026-11-22T00:00:00Z")
    );
    assert_eq!(
        date_in("/p/2026-11-22-12345.md").as_deref(),
        Some("2026-11-22T00:00:00Z")
    );
    assert_eq!(date_in("/p/handoff.md"), None);
    assert_eq!(date_in("/p/20261340.md"), None);
    assert_eq!(date_in("/p/123456789.md"), None);
    assert_eq!(
        heading("intro\n# Lead handoff \n## more\n").as_deref(),
        Some("Lead handoff")
    );
    assert_eq!(heading("no heading\n"), None);
    assert_eq!(
        moment_of("2026-11-20").as_deref(),
        Some("2026-11-20T00:00:00Z")
    );
    assert_eq!(
        moment_of("2026-11-20T10:00:00+01:00").as_deref(),
        Some("2026-11-20T09:00:00Z")
    );
    assert_eq!(moment_of("yesterday"), None);
}

#[test]
fn a_subject_that_names_a_file_is_kept_without_its_extension_as_its_folder_is() {
    assert_eq!(subject_of("/tasks/fix.md"), "/tasks/fix");
    assert_eq!(subject_of("/tasks/fix"), "/tasks/fix");
    assert_eq!(subject_of("/projects/lead/"), "/projects/lead");
    assert_eq!(subject_of("/changes/x.json"), "/changes/x");
    assert_eq!(subject_of("/"), "/");
}

#[test]
fn the_frontmatter_lists_its_fields_in_the_order_the_type_does() {
    let front = Front {
        title: "T".to_owned(),
        kind: Kind::Handoff,
        subject: "/projects/lead".to_owned(),
        role: Some(Role::Lead),
        by: board_plugin::shape::Actor {
            session: Some("local_ab12".to_owned()),
            ..Default::default()
        },
        written: "2026-11-25T00:47:48Z".to_owned(),
        status: Status::Superseded,
        superseded_by: Some("/p/b.md".to_owned()),
    };
    assert_eq!(
        front.text("body\n"),
        "---\n$type: \"handoff/doc/v1\"\ntitle: \"T\"\nkind: \"handoff\"\n\
         subject: \"/projects/lead\"\nrole: \"lead\"\nby: {\"session\":\"local_ab12\"}\n\
         written: \"2026-11-25T00:47:48Z\"\nstatus: \"superseded\"\n\
         superseded_by: \"/p/b.md\"\n---\nbody\n"
    );
}

#[test]
fn the_fields_the_type_has_no_place_for_are_carried_into_the_body_as_written() {
    let text = "---\nStatus: blocked on review\ntitle: T\nnotes:\n  - one\n  - two\nNext: land 440\r\n---\n# Body\n";
    let parts = split(text, "/a.md").unwrap();
    assert_eq!(
        carried(&parts, &["Status", "notes", "Next"]),
        "The frontmatter held these fields, which handoff/doc/v1 has no place for:\n\n\
         ```yaml\nStatus: blocked on review\nnotes:\n  - one\n  - two\nNext: land 440\r\n```\n\n"
    );
    assert_eq!(carried(&parts, &[]), "");
}

#[test]
fn a_put_refused_because_a_record_changed_under_it_asks_for_the_write_again() {
    let stale = board_ops::PutError::Stale {
        path: "/projects/lead/handoffs/a.md".parse().unwrap(),
        found: None,
    };
    let refused = raced(&stale, "write");
    assert_eq!(refused.code, "handoff::write::raced");
    let hint = refused.hint.unwrap();
    assert!(
        hint.contains("run the same `board handoff write` again"),
        "{hint}"
    );
    let adopt = raced(&stale, "adopt");
    assert_eq!(adopt.code, "handoff::adopt::raced");
    let hint = adopt.hint.unwrap();
    assert!(
        hint.contains("run the same `board handoff adopt` again"),
        "{hint}"
    );
    let other = board_ops::PutError::TooManyLines;
    assert_eq!(raced(&other, "write").code, "handoff::board::refused");
}

#[test]
fn a_record_whose_name_is_taken_in_the_same_second_gets_the_next_free_suffix() {
    let taken = [
        "/p/handoffs/20261125T004748Z-lead.md",
        "/p/handoffs/20261125T004748Z-lead-2.md",
    ];
    let is_taken = |path: &str| taken.contains(&path);
    assert_eq!(
        free_path("/p/handoffs/", "2026-11-25T00:47:48Z", "Lead", &is_taken),
        "/p/handoffs/20261125T004748Z-lead-3.md"
    );
    assert_eq!(
        free_path("/p/handoffs/", "2026-11-25T00:47:49Z", "Lead", &is_taken),
        "/p/handoffs/20261125T004749Z-lead.md"
    );
}

#[test]
fn a_record_belongs_to_the_board_of_the_deepest_mount_above_it_or_to_the_board_itself() {
    let mounts = [
        "/repos/notes".to_owned(),
        "/repos/notes/repos/inner".to_owned(),
    ];
    let own = "/projects/lead/handoffs/a.md";
    assert_eq!(board_of(&mounts, own), "/");
    assert_eq!(
        board_of(&mounts, "/repos/notes/projects/lead/handoffs/a.md"),
        "/repos/notes"
    );
    assert_eq!(
        board_of(&mounts, "/repos/notes/repos/inner/projects/lead/a.md"),
        "/repos/notes/repos/inner"
    );
    // A path that only starts with a mount's name is not inside it.
    assert_eq!(board_of(&mounts, "/repos/notes-old/projects/a.md"), "/");
}
