//! `board about`: what is open on a subject, from the index alone.

use std::time::{Duration, Instant};

use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};

use super::{ABOUT_ROWS, AboutReport, Resolved, Section, SectionRows, dated};
use crate::Board;

/// A schema that admits any object.
const ANY: &str =
    r#"{"$schema": "https://json-schema.org/draft/2020-12/schema", "type": "object"}"#;

const TYPES: [&str; 7] = [
    "changes/change/v2",
    "plans/question/v1",
    "plans/answer/v1",
    "plans/decision/v1",
    "tasks/task/v3",
    "topics/topic/v1",
    "github/pull/v2",
];

/// The records of a board with a mounted repository named `board`.
const RECORDS: &[(&str, &str)] = &[
    (
        "changes/about-command.json",
        r#"{"$type": "changes/change/v2", "title": "board about prints what is open", "mount": "/repos/board", "phase": "build", "pulls": ["/gh/crumbkit/board/pulls/12"]}"#,
    ),
    (
        "changes/old-command.json",
        r#"{"$type": "changes/change/v2", "title": "An old board change", "mount": "/repos/board", "phase": "done"}"#,
    ),
    (
        "changes/flare-share.json",
        r#"{"$type": "changes/change/v2", "title": "Flare shares a page", "mount": "/repos/flare", "phase": "plan"}"#,
    ),
    (
        "projects/board/questions/q1.json",
        r#"{"$type": "plans/question/v1", "question": "Which budget?", "status": "open", "asked": "2026-11-01T00:00:00Z", "by": {"person": "olive"}}"#,
    ),
    (
        "projects/board/questions/q2.json",
        r#"{"$type": "plans/question/v1", "question": "Is q2 still open?", "status": "open", "asked": "2026-11-02T00:00:00Z", "by": {"person": "olive"}}"#,
    ),
    (
        "projects/board/questions/q3.json",
        r#"{"$type": "plans/question/v1", "question": "Was q3 withdrawn?", "status": "withdrawn", "asked": "2026-11-03T00:00:00Z", "by": {"person": "olive"}}"#,
    ),
    (
        "projects/board/answers/q2.json",
        r#"{"$type": "plans/answer/v1", "question": "/projects/board/questions/q2", "words": "Yes", "answered": "2026-11-02T01:00:00Z"}"#,
    ),
    (
        "tasks/board-help.json",
        r#"{"$type": "tasks/task/v3", "title": "Board help pages fit", "status": "open"}"#,
    ),
    (
        "tasks/board-done.json",
        r#"{"$type": "tasks/task/v3", "title": "Board done task", "status": "done"}"#,
    ),
    (
        "tasks/child.json",
        r#"{"$type": "tasks/task/v3", "title": "A step", "status": "open", "brief": "/projects/board/README.md"}"#,
    ),
    (
        "topics/board-cli.json",
        r#"{"$type": "topics/topic/v1", "title": "Board CLI", "repos": ["crumbkit/board"]}"#,
    ),
    (
        "topics/flare.json",
        r#"{"$type": "topics/topic/v1", "title": "Flare", "aliases": ["flare share"], "repos": ["crumbkit/flare"]}"#,
    ),
    ("projects/board/handoff.md", "# Handoff\n"),
    ("projects/board/research/older-20261101.md", "# Older\n"),
    ("projects/board/research/newer-2026-11-20.md", "# Newer\n"),
    ("projects/board/research/undated.md", "# Undated\n"),
];

/// A board holding [`RECORDS`], seven decisions on the board project and
/// a mount of a repository at `/repos/board`.
fn fixture() -> (Scenario, Scenario) {
    let library = Scenario::new();
    let commit = library.commit(&[("README.md", "# A library\n")]);
    let scenario = Scenario::board();
    for kind in TYPES {
        scenario.write(&format!(".board/types/{kind}.schema.json"), Item::File(ANY));
    }
    for (path, record) in RECORDS {
        scenario.write(path, Item::File(record));
    }
    for day in 1..=7 {
        let record = format!(
            r#"{{"$type": "plans/decision/v1", "decision": "Decision {day}", "why": "w", "by": {{"person": "olive"}}, "decided": "2026-11-{day:02}T00:00:00Z"}}"#
        );
        scenario.write(
            &format!("projects/board/decisions/d{day}.json"),
            Item::File(&record),
        );
    }
    scenario.write(
        "repos/board.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    (scenario, library)
}

fn about(board: &Board, subject: &str) -> AboutReport {
    board.about(subject, Some(ABOUT_ROWS), None).unwrap()
}

/// The paths of `section`'s rows, and its total.
fn section(report: &AboutReport, section: Section) -> (Vec<String>, usize) {
    let (_, found) = (report.sections.iter())
        .find(|(each, _)| *each == section)
        .unwrap();
    let SectionRows { rows, total } = found.as_ref().unwrap();
    (rows.iter().map(|row| row.path.clone()).collect(), *total)
}

fn paths(section: (Vec<String>, usize)) -> Vec<String> {
    section.0
}

#[test]
fn a_path_resolves_as_itself_and_lists_what_is_beneath_it() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "/projects/board/");
    assert_eq!(
        report.resolved,
        Resolved::Path("/projects/board".to_owned())
    );
    assert_eq!(
        paths(section(&report, Section::Questions)),
        ["/projects/board/questions/q1"]
    );
    assert_eq!(
        paths(section(&report, Section::Tasks)),
        ["/tasks/child"],
        "a task whose brief is under the project"
    );
    assert_eq!(
        paths(section(&report, Section::Handoffs)),
        ["/projects/board/handoff.md"]
    );
}

#[test]
fn a_mount_name_resolves_to_its_mount_project_and_topics() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "board");
    assert_eq!(
        report.resolved,
        Resolved::Mount {
            mount: "/repos/board".to_owned(),
            project: "/projects/board".to_owned(),
            topics: vec!["/topics/board-cli".to_owned()],
        }
    );
    assert!(report.also_words, "board is a word too");
    assert_eq!(
        paths(section(&report, Section::Changes)),
        ["/changes/about-command"],
        "the done change and the other mount's change are left out"
    );
    assert_eq!(
        paths(section(&report, Section::Tasks)),
        ["/tasks/board-help", "/tasks/child"],
        "an open task whose title holds the name, and one whose brief is under the project"
    );
}

#[test]
fn a_pull_request_resolves_to_the_change_that_names_it() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "crumbkit/board#12");
    assert_eq!(
        report.resolved,
        Resolved::Pull {
            pull: "/gh/crumbkit/board/pulls/12".to_owned(),
            changes: vec!["/changes/about-command".to_owned()],
        }
    );
    assert_eq!(
        paths(section(&report, Section::Changes)),
        ["/changes/about-command"]
    );
}

#[test]
fn a_topic_alias_resolves_to_the_topic_and_its_words_match_titles() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "Flare Share");
    assert_eq!(
        report.resolved,
        Resolved::Topic {
            path: "/topics/flare".to_owned(),
            title: "Flare".to_owned(),
            aliases: vec!["flare share".to_owned()],
        }
    );
    assert_eq!(
        paths(section(&report, Section::Changes)),
        ["/changes/flare-share"]
    );
}

#[test]
fn other_text_is_read_as_words_that_must_all_match() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "help pages");
    assert_eq!(
        report.resolved,
        Resolved::Words(vec!["help".to_owned(), "pages".to_owned()])
    );
    assert_eq!(
        paths(section(&report, Section::Tasks)),
        ["/tasks/board-help"]
    );
    let report = about(&board, "help budget");
    assert_eq!(
        paths(section(&report, Section::Tasks)),
        Vec::<String>::new()
    );
}

#[test]
fn a_question_with_an_answer_record_is_not_waiting_though_its_file_says_open() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "/projects/board");
    let (waiting, total) = section(&report, Section::Questions);
    assert_eq!(waiting, ["/projects/board/questions/q1"]);
    assert_eq!(total, 1);
    // Its twin, once the answer names another question, is waiting.
    scenario.write(
        "projects/board/answers/q2.json",
        Item::File(
            r#"{"$type": "plans/answer/v1", "question": "/projects/board/questions/q9", "words": "Yes", "answered": "2026-11-02T01:00:00Z"}"#,
        ),
    );
    let board = crate::tests::open(&scenario);
    let report = about(&board, "/projects/board");
    assert_eq!(
        paths(section(&report, Section::Questions)),
        [
            "/projects/board/questions/q2",
            "/projects/board/questions/q1"
        ]
    );
}

#[test]
fn decisions_come_newest_first_and_a_section_stops_at_five_with_the_count_of_all() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "/projects/board");
    let (decisions, total) = section(&report, Section::Decisions);
    assert_eq!(
        decisions,
        ["d7", "d6", "d5", "d4", "d3"].map(|name| format!("/projects/board/decisions/{name}"))
    );
    assert_eq!(total, 7);
    let every = board.about("/projects/board", None, None).unwrap();
    assert_eq!(section(&every, Section::Decisions).0.len(), 7);
}

#[test]
fn research_comes_newest_first_by_the_date_its_name_holds() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "board");
    assert_eq!(
        paths(section(&report, Section::Research)),
        [
            "/projects/board/research/newer-2026-11-20.md",
            "/projects/board/research/older-20261101.md",
            "/projects/board/research/undated.md",
        ]
    );
    assert_eq!(dated("/a/b-20261101.md"), "20261101");
    assert_eq!(dated("/a/b-2026-11-20-c.md"), "20261120");
    assert_eq!(dated("/a/20261101/undated.md"), "");
}

#[test]
fn a_subject_that_resolves_to_nothing_names_the_nearest_paths_and_has_no_sections() {
    let (scenario, _library) = fixture();
    let board = crate::tests::open(&scenario);
    let report = about(&board, "/projects/bord");
    assert_eq!(
        report.resolved,
        Resolved::Nothing {
            tried: "/projects/bord".to_owned(),
            nearest: vec!["/projects/board".to_owned()],
        }
    );
    assert!(report.sections.is_empty());
    let report = about(&board, "crumbkit/board#99");
    let Resolved::Nothing { tried, nearest } = &report.resolved else {
        panic!("{:?}", report.resolved);
    };
    assert_eq!(tried, "/gh/crumbkit/board/pulls/99");
    assert_eq!(nearest.len(), 3, "{nearest:?}");
}

#[test]
fn about_answers_within_its_budget_on_a_large_board() {
    let scenario = Scenario::board();
    for kind in TYPES {
        scenario.write(&format!(".board/types/{kind}.schema.json"), Item::File(ANY));
    }
    for at in 0..100 {
        let record = format!(
            r#"{{"$type": "changes/change/v2", "title": "Change {at}", "mount": "/repos/board", "phase": "build"}}"#
        );
        scenario.write(&format!("changes/c{at}.json"), Item::File(&record));
    }
    for at in 0..1000 {
        let decision = format!(
            r#"{{"$type": "plans/decision/v1", "decision": "Decision {at}", "why": "w", "by": {{"person": "olive"}}, "decided": "2026-11-01T00:00:{:02}Z"}}"#,
            at % 60
        );
        scenario.write(
            &format!("projects/board/decisions/d{at}.json"),
            Item::File(&decision),
        );
        let task = format!(
            r#"{{"$type": "tasks/task/v3", "title": "Board task {at}", "status": "open"}}"#
        );
        scenario.write(&format!("tasks/t{at}.json"), Item::File(&task));
    }
    let board = crate::tests::open(&scenario);
    // The first read builds the index, which `about` does not own.
    board.query("SELECT 1", 1, None, None).unwrap();
    let started = Instant::now();
    let report = board
        .about("/projects/board", Some(ABOUT_ROWS), None)
        .unwrap();
    let took = started.elapsed();
    assert_eq!(section(&report, Section::Decisions).1, 1000);
    let report = board.about("Board task", Some(ABOUT_ROWS), None).unwrap();
    assert_eq!(section(&report, Section::Tasks).1, 1000);
    assert!(
        took < Duration::from_secs(2),
        "about took {took:?}, past its 2-second budget"
    );
}
