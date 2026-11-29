//! What `check` finds wrong by a record's id: none in an id board, one
//! that another path holds, or one that is not an id.

use board_model::Code;
use board_scenario::{Item, Scenario};
use board_tree::Status;

use crate::IDS_SINCE;
use crate::tests::{board, open, task};

const ONE: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const TWO: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

fn with_id(id: &str) -> String {
    task(&format!(r#", "$id": "{id}""#))
}

fn ids_on(scenario: &Scenario) -> &Scenario {
    let config = format!(
        r#"{{"$type": "board/config/v1", "min_board": {{"built": "{IDS_SINCE}", "ids": true}}}}"#
    );
    scenario.write(".board/board.json", Item::File(&config))
}

/// The status `check` gives the working-tree entry at `path`.
fn status(scenario: &Scenario, path: &str) -> Status {
    let report = open(scenario).check(None, None).unwrap();
    let entry = report.entries.iter().find(|entry| entry.path == path);
    entry
        .unwrap_or_else(|| panic!("{path} is not checked"))
        .status
}

#[test]
fn a_record_without_an_id_is_missing_one_in_an_id_board_and_its_twin_with_one_is_ok() {
    let scenario = board();
    ids_on(&scenario)
        .write("tasks/a.json", Item::File(&task("")))
        .write("tasks/b.json", Item::File(&with_id(ONE)))
        .write(
            "tasks/c.md",
            Item::File("---\n$type: lr/task/v1\ntitle: t\n---\n"),
        )
        .write("notes.md", Item::File("# Notes\n"));
    assert_eq!(
        status(&scenario, "tasks/a.json"),
        Status::Degraded(Code::IdMissing)
    );
    assert_eq!(
        status(&scenario, "tasks/c.md"),
        Status::Degraded(Code::IdMissing)
    );
    assert_eq!(status(&scenario, "tasks/b.json"), Status::Ok);
    assert_eq!(status(&scenario, "notes.md"), Status::Ok);
    assert_eq!(status(&scenario, ".board/board.json"), Status::Ok);
    assert_eq!(
        status(&scenario, "projects/p.json"),
        Status::Degraded(Code::IdMissing)
    );
}

#[test]
fn a_record_without_an_id_is_ok_in_a_board_whose_ids_are_off() {
    let scenario = board();
    scenario.write("tasks/a.json", Item::File(&task("")));
    assert_eq!(status(&scenario, "tasks/a.json"), Status::Ok);
}

/// A board whose `min_board` names a build date at or after `IDS_SINCE`
/// but not `ids`, as a raise of `min_board` for an unrelated fix does.
fn dated_without_ids(scenario: &Scenario) -> &Scenario {
    let config =
        format!(r#"{{"$type": "board/config/v1", "min_board": {{"built": "{IDS_SINCE}"}}}}"#);
    scenario.write(".board/board.json", Item::File(&config))
}

#[test]
fn a_record_without_an_id_is_ok_when_min_board_names_a_late_date_without_ids_and_its_twin_with_ids_is_missing_one()
 {
    let scenario = board();
    dated_without_ids(&scenario).write("tasks/a.json", Item::File(&task("")));
    assert_eq!(status(&scenario, "tasks/a.json"), Status::Ok);
    ids_on(&scenario);
    assert_eq!(
        status(&scenario, "tasks/a.json"),
        Status::Degraded(Code::IdMissing)
    );
}

#[test]
fn two_paths_that_hold_one_id_are_both_duplicates_and_their_twins_with_two_ids_are_ok() {
    let scenario = board();
    scenario
        .write("tasks/a.json", Item::File(&with_id(ONE)))
        .write("tasks/b.json", Item::File(&with_id(ONE)));
    assert_eq!(
        status(&scenario, "tasks/a.json"),
        Status::Degraded(Code::IdDuplicate)
    );
    assert_eq!(
        status(&scenario, "tasks/b.json"),
        Status::Degraded(Code::IdDuplicate)
    );
    let report = open(&scenario).check(None, None).unwrap();
    let entry = report
        .entries
        .iter()
        .find(|entry| entry.path == "tasks/a.json")
        .unwrap();
    let detail = entry.detail.as_ref().unwrap();
    assert!(detail.reason.contains("/tasks/b"), "{}", detail.reason);
    let scoped = open(&scenario)
        .check(Some(&"/tasks/a".parse().unwrap()), None)
        .unwrap();
    assert_eq!(
        scoped.entries[0].status,
        Status::Degraded(Code::IdDuplicate)
    );
    scenario.write("tasks/b.json", Item::File(&with_id(TWO)));
    assert_eq!(status(&scenario, "tasks/a.json"), Status::Ok);
    assert_eq!(status(&scenario, "tasks/b.json"), Status::Ok);
}

#[test]
fn a_malformed_id_degrades_the_record_and_a_well_formed_twin_does_not() {
    let scenario = board();
    scenario
        .write("tasks/a.json", Item::File(&with_id("01H8")))
        .write("tasks/b.json", Item::File(&with_id(ONE)));
    assert_eq!(
        status(&scenario, "tasks/a.json"),
        Status::Degraded(Code::IdMalformed)
    );
    assert_eq!(status(&scenario, "tasks/b.json"), Status::Ok);
}

/// A repository record of `remote`, holding `id` when one is given.
fn repository(remote: &str, id: Option<&str>) -> String {
    let id = match id {
        Some(id) => format!(r#", "$id": "{id}""#),
        None => String::new(),
    };
    format!(r#"{{"$type": "board/repo/v2", "remote": "{remote}"{id}}}"#)
}

/// A repo record of `remote`, holding `id` when one is given.
fn repo(remote: &str, id: Option<&str>) -> String {
    let id = match id {
        Some(id) => format!(r#", "$id": "{id}""#),
        None => String::new(),
    };
    format!(r#"{{"$type": "board/repo/v1", "remote": "{remote}"{id}}}"#)
}

#[test]
fn a_misplaced_repository_record_that_holds_an_id_names_the_path_it_belongs_at_as_its_twin_without_one_does()
 {
    let plain = board();
    plain.write(
        "repositories/crumbkit/board.json",
        Item::File(&repository("crumbkit/other", None)),
    );
    let with = board();
    ids_on(&with).write(
        "repositories/crumbkit/board.json",
        Item::File(&repository("crumbkit/other", Some(ONE))),
    );
    let mismatch = Status::Degraded(Code::RepoPathMismatch);
    assert_eq!(status(&plain, "repositories/crumbkit/board.json"), mismatch);
    assert_eq!(status(&with, "repositories/crumbkit/board.json"), mismatch);
}

#[test]
fn two_repo_records_of_one_remote_that_hold_ids_are_each_a_duplicate_as_their_twins_without_ids_are()
 {
    let plain = board();
    plain
        .write("repos/a.json", Item::File(&repo("example-org/a", None)))
        .write("work/a.json", Item::File(&repo("example-org/a", None)));
    let with = board();
    ids_on(&with)
        .write(
            "repos/a.json",
            Item::File(&repo("example-org/a", Some(ONE))),
        )
        .write("work/a.json", Item::File(&repo("example-org/a", Some(TWO))));
    let duplicate = Status::Degraded(Code::RepoDuplicateRemote);
    for scenario in [&plain, &with] {
        assert_eq!(status(scenario, "repos/a.json"), duplicate);
        assert_eq!(status(scenario, "work/a.json"), duplicate);
    }
}
