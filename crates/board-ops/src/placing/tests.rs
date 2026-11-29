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
fn with_neither_the_folder_keeps_its_placeholder_and_names_nearby_projects() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("decision", None, None, None).unwrap();
    let (_, folder, _, projects, _) = typed(&report);
    assert_eq!(folder, Some("/projects/{project}/decisions/"));
    assert_eq!(
        projects,
        ["/projects/lead", "/projects/board", "/projects/flare"]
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

#[test]
fn a_kind_with_no_type_names_the_search_that_finds_it() {
    let scenario = fixture();
    let board = crate::tests::open(&scenario);
    let report = board.place("handoff", None, None, None).unwrap();
    assert_eq!(
        report.placed,
        Placed::Untyped {
            prefix: None,
            search: "board search 'handoff'".to_owned(),
        }
    );
    // A short type this board holds no schema of.
    let report = board.place("eval", None, None, None).unwrap();
    assert_eq!(
        report.placed,
        Placed::Untyped {
            prefix: Some("evals/eval/".to_owned()),
            search: "board search 'eval'".to_owned(),
        }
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
