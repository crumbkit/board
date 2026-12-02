//! `board about` and `board where`: what is open on a subject, and where a
//! kind of record goes.

use board_model::{Code, Fields, Refusal};
use board_scenario::{Item, Scenario};
use serde_json::json;

use super::{Context, Ran, context_in, run, text};
use crate::report::Output;

/// A schema that admits any object.
const ANY: &str = r#"{"type": "object"}"#;

/// A board with seven decisions and one open change on the project
/// `board`, which enables `plans` when `plans` is set.
fn fixture(plans: bool) -> Scenario {
    let scenario = Scenario::board();
    for kind in ["changes/change/v2", "plans/decision/v1"] {
        scenario.write(&format!(".board/types/{kind}.schema.json"), Item::File(ANY));
    }
    for version in ["v1", "v2"] {
        scenario.write(
            &format!(".board/types/plans/question/{version}.schema.json"),
            Item::File(r#"{"type": "object", "x-board-folder": "/projects/{project}/questions/"}"#),
        );
    }
    scenario.write(
        "changes/about.json",
        Item::File(
            r#"{"$type": "changes/change/v2", "title": "Board about", "mount": "/repos/board", "phase": "build"}"#,
        ),
    );
    for day in 1..=7 {
        let record = format!(
            r#"{{"$type": "plans/decision/v1", "decision": "Decision {day}", "decided": "2026-11-0{day}T00:00:00Z"}}"#
        );
        scenario.write(
            &format!("projects/board/decisions/d{day}.json"),
            Item::File(&record),
        );
    }
    if plans {
        let config = json!({"$type": "board/config/v1", "plugins": ["plans"]});
        scenario.write(".board/board.json", Item::File(&config.to_string()));
    }
    scenario
}

fn board(scenario: &Scenario, arguments: &[&str]) -> Output {
    let context = Context {
        built_in: board_plugins::BUILT_IN,
        ..context_in(scenario.workdir())
    };
    let arguments = std::iter::once("board")
        .chain(arguments.iter().copied())
        .map(std::ffi::OsString::from);
    run(arguments, &context, &mut &b""[..], &mut Ran::default())
}

#[test]
fn about_prints_each_section_with_at_most_five_rows_and_the_command_for_the_rest() {
    let scenario = fixture(false);
    let output = board(&scenario, &["about", "/projects/board"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "\
/projects/board: the path /projects/board
Open changes: 0
Waiting questions: 0
Newest decisions: 7
  /projects/board/decisions/d7  2026-11-07T00:00:00Z  Decision 7
  /projects/board/decisions/d6  2026-11-06T00:00:00Z  Decision 6
  /projects/board/decisions/d5  2026-11-05T00:00:00Z  Decision 5
  /projects/board/decisions/d4  2026-11-04T00:00:00Z  Decision 4
  /projects/board/decisions/d3  2026-11-03T00:00:00Z  Decision 3
  2 more: board about /projects/board --all
Open tasks: 0
Handoffs: 0
Research: 0
"
    );
}

#[test]
fn about_names_each_open_change_s_next_step_command_without_running_it() {
    let scenario = fixture(false);
    let output = board(&scenario, &["--json", "about", "Board", "about"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let report = super::json(&output);
    assert_eq!(report["schema"], "board/about-report/v1");
    let data = &report["data"];
    assert_eq!(
        data["resolved"],
        json!({"kind": "words", "words": ["Board", "about"]})
    );
    let changes = &data["sections"][0];
    assert_eq!(changes["name"], "changes");
    assert_eq!(
        changes["rows"],
        json!([{
            "path": "/changes/about",
            "title": "Board about",
            "detail": "build",
            "next": "board changes next --path /changes/about"
        }])
    );
    assert_eq!(changes["more"], json!(null));
}

#[test]
fn about_a_path_the_board_does_not_hold_prints_the_nearest_and_exits_0() {
    let scenario = fixture(false);
    let output = board(&scenario, &["about", "/projects/bord"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "/projects/bord: nothing; the board holds no /projects/bord\nnearest: /projects/board\n"
    );
}

#[test]
fn where_names_the_capability_an_enabled_plugin_declares_it_writes() {
    let scenario = fixture(true);
    let output = board(&scenario, &["where", "question", "--project", "board"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "question: plans/question/v2\nfolder: /projects/board/questions/\nwrite: board plans ask\n"
    );
    // Its twin in a board that does not enable plans writes with put.
    let scenario = fixture(false);
    let output = board(
        &scenario,
        &["--json", "where", "question", "--project", "board"],
    );
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let data = &super::json(&output)["data"];
    assert_eq!(data["writer"], json!(null));
    assert_eq!(
        data["command"],
        "board put --new /projects/board/questions/"
    );
}

#[test]
fn where_handoff_names_its_folder_and_a_command_that_finds_handoff_files() {
    let scenario = fixture(false);
    let output = board(&scenario, &["where", "handoff"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "handoff: Board has no type for handoff\nfolder: /projects/{project}/\n  pass --project to fill {project}\nfind: board about handoff\n"
    );
    let output = board(&scenario, &["where", "handoff", "--project", "board"]);
    assert_eq!(
        text(&output.stdout),
        "handoff: Board has no type for handoff\nfolder: /projects/board/\nfind: board ls /projects/board/\n"
    );
}

/// Each built-in capability that declares `writes`, with what it writes,
/// in order.
const WRITERS: &[(&str, &str, &str)] = &[
    ("changes", "plan", "changes/plan/v1"),
    ("changes", "start", "changes/change/v2"),
    ("plans", "answer", "plans/answer/v2"),
    ("plans", "ask", "plans/question/v2"),
    ("plans", "decide", "plans/decision/v1"),
    ("review", "run", "review/report/v1"),
    ("schedules", "add", "schedules/schedule/v1"),
    ("schedules", "ran", "schedules/run/v1"),
    ("tasks", "add", "tasks/task/v3"),
];

#[test]
fn every_writes_entry_names_a_type_its_plugin_ships() {
    let mut declared = Vec::new();
    for plugin in board_plugins::BUILT_IN.0 {
        let manifest = plugin.manifest();
        for capability in &manifest.capabilities {
            for written in capability.writes() {
                assert!(
                    manifest
                        .types
                        .iter()
                        .any(|shipped| shipped.as_str() == written),
                    "{}.{} writes {written}, which {} does not ship",
                    manifest.name.as_str(),
                    capability.name.as_str(),
                    manifest.name.as_str()
                );
                declared.push((
                    manifest.name.as_str().to_owned(),
                    capability.name.as_str().to_owned(),
                    written.to_owned(),
                ));
            }
        }
    }
    declared.sort();
    let wanted: Vec<(String, String, String)> = (WRITERS.iter())
        .map(|(plugin, capability, written)| {
            (
                (*plugin).to_owned(),
                (*capability).to_owned(),
                (*written).to_owned(),
            )
        })
        .collect();
    assert_eq!(declared, wanted);
}

#[test]
fn an_about_timeout_says_to_run_it_again_and_names_no_search_filter() {
    let timed_out = Refusal::new(
        Code::QueryTimeout,
        "the query ran longer than 1s",
        &Fields::default(),
    );
    let refusal = crate::run::about_unanswered(timed_out);
    let hint = refusal.hint.as_deref().unwrap();
    assert!(hint.contains("run the command again"), "{hint}");
    assert!(!hint.contains("type:task"), "{hint}");
    assert!(!hint.contains("WHERE"), "{hint}");
    let other = Refusal::new(Code::QueryInvalid, "near x", &Fields::default());
    assert_eq!(crate::run::about_unanswered(other.clone()), other);
}
