//! `board where`: the folder a kind of record goes in and its command.

use board_model::LogicalPath;
use board_scenario::{Item, Scenario};

use super::{Placed, WhereReport, command, fill, prefix_of};

/// A board with the decision type, whose folder names a project, the
/// question type, an older and a newer task type, and three projects.
fn fixture() -> Scenario {
    let scenario = Scenario::board();
    scenario
        .write(
            ".board/types/plans/decision/v1.schema.json",
            Item::File(r#"{"type": "object", "x-board-folder": "/projects/{project}/decisions/"}"#),
        )
        .write(
            ".board/types/tasks/task/v2.schema.json",
            Item::File(r#"{"type": "object", "x-board-folder": "/old/"}"#),
        )
        .write(
            ".board/types/tasks/task/v3.schema.json",
            Item::File(r#"{"type": "object"}"#),
        );
    for project in ["board", "flare", "lead"] {
        scenario.write(
            &format!("projects/{project}/notes.md"),
            Item::File("# Notes\n"),
        );
    }
    scenario
}

fn typed(report: &WhereReport) -> (&str, Option<&str>, &[String], &[String], &str) {
    let Placed::Typed {
        record_type,
        folder,
        unfilled,
        projects,
        command,
        ..
    } = &report.placed
    else {
        panic!("{report:?}");
    };
    (
        record_type.as_str(),
        folder.as_deref(),
        unfilled,
        projects,
        command,
    )
}

#[test]
fn the_project_flag_fills_the_folder() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("decision", Some("board"), None, None).unwrap();
    let (record_type, folder, unfilled, projects, command) = typed(&report);
    assert_eq!(record_type, "plans/decision/v1");
    assert_eq!(folder, Some("/projects/board/decisions/"));
    assert!(unfilled.is_empty() && projects.is_empty());
    assert_eq!(command, "board put --new /projects/board/decisions/");
}

#[test]
fn the_checkout_fills_the_project_when_the_board_holds_its_project_folder() {
    let scenario = fixture();
    let library = Scenario::new();
    library.commit(&[("README.md", "# A library\n")]);
    let mut board = crate::tests::open(&scenario);
    board.started_from(
        "/repos/flare".parse().unwrap(),
        library.workdir().to_path_buf(),
    );
    let report = board.place("decision", None, None, None).unwrap();
    assert_eq!(typed(&report).1, Some("/projects/flare/decisions/"));
    // A checkout whose name no project folder has fills nothing.
    let mut board = crate::tests::open(&scenario);
    let mount: LogicalPath = "/repos/boards".parse().unwrap();
    board.started_from(mount, library.workdir().to_path_buf());
    let report = board.place("decision", None, None, None).unwrap();
    let (_, folder, unfilled, projects, command) = typed(&report);
    assert_eq!(folder, Some("/projects/{project}/decisions/"));
    assert_eq!(unfilled, ["project"]);
    assert_eq!(
        projects,
        ["/projects/board", "/projects/flare", "/projects/lead"],
        "nearest the checkout's name first, then by name"
    );
    assert_eq!(command, "board put --new --var project=<project>");
}

#[test]
fn with_neither_the_folder_keeps_its_placeholder_and_suggests_no_project() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("decision", None, None, None).unwrap();
    let (_, folder, unfilled, projects, _) = typed(&report);
    assert_eq!(folder, Some("/projects/{project}/decisions/"));
    assert_eq!(unfilled, ["project"]);
    assert!(
        projects.is_empty(),
        "with no checkout there is no name to be near: {projects:?}"
    );
}

#[test]
fn the_newest_version_is_the_one_placed() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("task", None, None, None).unwrap();
    let (record_type, folder, ..) = typed(&report);
    assert_eq!(record_type, "tasks/task/v3");
    assert_eq!(folder, None, "v3 declares no folder");
    assert_eq!(typed(&report).4, "board put <path>");
}

/// What `where` found for an untyped kind: its folder, the placeholders
/// left in it and the command that finds it.
fn untyped(report: &WhereReport) -> (Option<&str>, Option<&str>, &[String], &str) {
    let Placed::Untyped {
        prefix,
        folder,
        unfilled,
        find,
        ..
    } = &report.placed
    else {
        panic!("{report:?}");
    };
    (prefix.as_deref(), folder.as_deref(), unfilled, find)
}

#[test]
fn a_kind_kept_in_a_known_folder_names_the_listing_of_that_folder() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("research", Some("board"), None, None).unwrap();
    assert_eq!(
        untyped(&report),
        (
            None,
            Some("/projects/board/research/"),
            &[][..],
            "board ls /projects/board/research/"
        )
    );
    let report = board.place("handoff", Some("board"), None, None).unwrap();
    assert_eq!(untyped(&report).3, "board ls /projects/board/");
}

#[test]
fn a_known_folder_with_its_project_unfilled_names_about_which_finds_the_files_anywhere() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("handoff", None, None, None).unwrap();
    assert_eq!(
        untyped(&report),
        (
            None,
            Some("/projects/{project}/"),
            &["project".to_owned()][..],
            "board about handoff"
        )
    );
}

#[test]
fn a_kind_with_no_type_and_no_known_folder_names_about() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("widget", None, None, None).unwrap();
    assert_eq!(
        untyped(&report),
        (None, None, &[][..], "board about widget")
    );
    // A short type this board holds no schema of.
    let report = board.place("eval", None, None, None).unwrap();
    assert_eq!(
        untyped(&report),
        (Some("evals/eval/"), None, &[][..], "board about eval")
    );
}

#[test]
fn a_kind_is_a_short_name_a_type_or_a_type_without_its_version() {
    assert_eq!(prefix_of("decision").as_deref(), Some("plans/decision/"));
    assert_eq!(
        prefix_of("plans/decision/v1").as_deref(),
        Some("plans/decision/")
    );
    assert_eq!(
        prefix_of("plans/decision").as_deref(),
        Some("plans/decision/")
    );
    assert_eq!(prefix_of("handoff"), None);
    assert_eq!(prefix_of("Plans/Decision"), None);
}

#[test]
fn only_the_project_placeholder_is_filled() {
    assert_eq!(
        fill("/changes/{change}/plans/", Some("board")),
        (
            "/changes/{change}/plans/".to_owned(),
            vec!["change".to_owned()]
        )
    );
    assert_eq!(
        fill("/projects/{project}/q/", Some("board")),
        ("/projects/board/q/".to_owned(), Vec::new())
    );
    let writer = ("plans".to_owned(), "decide".to_owned());
    assert_eq!(command(Some(&writer), None, &[]), "board plans decide");
}

/// A built-in plugin's manifest, named `name` with `former` as a former
/// name, shipping `plans/decision/v1` and declaring that `decide` writes it.
fn deciding(name: &str, former: &[&str]) -> crate::Found {
    let value = serde_json::json!({
        "$type": "board/plugin-manifest/v1",
        "name": name,
        "version": "0.1.0",
        "description": "Decides.",
        "former_names": former,
        "types": ["plans/decision/v1"],
        "capabilities": [{
            "name": "decide",
            "description": "Decide.",
            "inputSchema": {"type": "object"},
            "outputSchema": {"type": "object"},
            "_meta": {"writes": ["plans/decision/v1"]}
        }]
    });
    crate::Found {
        manifest: board_plugin::Manifest::built_in(value).unwrap(),
        enabled: true,
    }
}

#[test]
fn of_two_plugins_that_write_a_type_the_one_whose_schema_it_is_is_named() {
    let record_type = "plans/decision/v1".parse().unwrap();
    // `aaa` sorts first and ships the type under its former name `plans`.
    let found = [deciding("aaa", &["plans"]), deciding("plans", &[])];
    assert_eq!(
        super::writer_among(&found, &record_type),
        Some(("plans".to_owned(), "decide".to_owned()))
    );
    // With only `aaa`, `aaa` is named.
    assert_eq!(
        super::writer_among(&found[..1], &record_type),
        Some(("aaa".to_owned(), "decide".to_owned()))
    );
    // A disabled plugin is never named.
    let mut disabled = deciding("plans", &[]);
    disabled.enabled = false;
    assert_eq!(super::writer_among(&[disabled], &record_type), None);
}
