//! Foreign refs: one record per target in the tree that refers outside
//! itself, and the state of each target as its board reads it now.

use std::time::Duration;

use board_model::{Code, ForeignRecord, LogicalPath, ObjectId, canonical_json, foreign_path};
use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::{Planned, TargetState};
use crate::put::{Expect, Referrers, Removing, Unmatched};
use crate::tests::{PROJECT_SCHEMA, TASK_SCHEMA, open};
use crate::{Board, KnownBoards};

const ID: &str = "05h8xgjwbwbkphmq0aqfj1kzy6";
const SEEN: &str = "2026-12-05T10:00:00Z";
const LATER: &str = "2026-12-06T10:00:00Z";

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

/// A board holding the id `ID`, a project and a note, that commits its
/// puts, mounting at `/vendor` a library board that commits too.
struct Boards {
    board: Scenario,
    library: Scenario,
}

fn library() -> (Scenario, ObjectId) {
    let library = Scenario::new();
    let files = [
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        (".board/types/lr/task/v1.schema.json", TASK_SCHEMA),
        (".board/types/lr/project/v1.schema.json", PROJECT_SCHEMA),
        ("projects/q.json", r#"{"$type": "lr/project/v1"}"#),
    ];
    for (at, text) in files {
        library.write(at, Item::File(text));
    }
    let commit = library.commit(&files);
    library.track(commit).identified();
    (library, commit)
}

fn boards(config: &str) -> Boards {
    let board = crate::tests::board();
    board.identified();
    board.write(".board/board.json", Item::File(config));
    board.write("notes/plan.md", Item::File("# Plan\n"));
    let (library, commit) = library();
    board.write(
        "vendor.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    Boards { board, library }
}

fn with_id() -> Boards {
    boards(&format!(
        r#"{{"$type": "board/config/v1", "min_board": {{"version": "0.0.0", "board_id": "{ID}"}}}}"#
    ))
}

/// Commits `files` in `library` onto HEAD, in its working tree and
/// index, and gives the commit.
fn commit_in(library: &Scenario, files: &[(&str, &str)]) -> ObjectId {
    let mut all: Vec<(String, String)> = (library.head().unwrap().files.into_iter())
        .map(|(at, bytes)| (at, String::from_utf8(bytes).unwrap()))
        .collect();
    for (at, text) in files {
        all.retain(|(held, _)| held != at);
        all.push(((*at).to_owned(), (*text).to_owned()));
        library.write(at, Item::File(text));
    }
    let borrowed: Vec<(&str, &str)> = all.iter().map(|(a, t)| (a.as_str(), t.as_str())).collect();
    let commit = library.commit(&borrowed);
    library.track(commit);
    commit
}

fn remove(board: &Scenario, at: &str) {
    (open(board).remove_waiting(
        &path(at),
        Removing::File(Expect::Any),
        Unmatched::Refuse,
        Referrers::LeaveDangling,
        None,
        board_tree::LOCK_WAIT,
    ))
    .unwrap();
}

fn file(scenario: &Scenario, physical: &str) -> Option<Value> {
    let bytes = std::fs::read(scenario.workdir().join(physical)).ok()?;
    Some(serde_json::from_slice(&bytes).unwrap())
}

fn blob_of(board: &Board, at: &str) -> ObjectId {
    match board.locate(&path(at)).unwrap().object {
        board_model::Object::Blob(blob) => blob,
        board_model::Object::Directory => panic!("{at} is a folder"),
    }
}

fn planned(board: &Board, target: &str, into: &str) -> Result<Planned, Code> {
    let known = KnownBoards::default();
    let mut foreign = board.foreign(Some(&known), None);
    foreign
        .plan(&path(target), &path(into), SEEN)
        .map_err(|error| error.code())
}

#[test]
fn add_from_a_mount_writes_one_record_in_the_mounts_tree_and_a_second_add_writes_nothing() {
    let Boards { board, library } = with_id();
    let opened = open(&board);
    let known = KnownBoards::default();
    let added = (opened.foreign(Some(&known), None))
        .add(&path("/projects/p"), &path("/vendor/tasks/t"), SEEN)
        .unwrap();
    let uri = format!("board://~{ID}/projects/p");
    let stored = foreign_path(&uri.parse().unwrap()).unwrap();
    assert_eq!(added.planned.path, stored);
    assert!(added.planned.foreign);
    assert!(added.planned.written());
    assert!(added.commit.is_some());
    let physical = format!("{}.json", &stored.as_str()[1..]);
    assert_eq!(
        file(&library, &physical).unwrap(),
        json!({
            "$type": "board/foreign/v1",
            "target": uri,
            "blob": blob_of(&opened, "/projects/p").to_string(),
            "seen": SEEN,
        })
    );
    let opened = open(&board);
    let again = (opened.foreign(Some(&known), None))
        .add(&path("/projects/p"), &path("/vendor/tasks/u"), LATER)
        .unwrap();
    assert_eq!(again.planned.path, stored);
    assert!(again.planned.foreign);
    assert!(!again.planned.written());
    assert_eq!(again.commit, None);
}

#[test]
fn add_within_one_tree_returns_the_plain_path_as_that_tree_names_it_and_writes_nothing() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let opened = open(&board);
    let plain = |target, into, stored: &str| {
        let planned = planned(&opened, target, into).unwrap();
        assert_eq!(planned.path, path(stored), "{target} from {into}");
        assert!(
            !planned.foreign && !planned.written(),
            "{target} from {into}"
        );
    };
    plain("/projects/p", "/tasks/t", "/projects/p");
    plain("/vendor/projects/q", "/tasks/t", "/vendor/projects/q");
    plain("/vendor/projects/q", "/vendor/tasks/t", "/projects/q");
    let foreign = planned(&opened, "/notes/plan.md", "/vendor/tasks/t").unwrap();
    assert!(foreign.foreign && foreign.written());
    assert!(foreign.path.as_str().starts_with("/foreign/plan-"));
}

#[test]
fn add_refuses_a_target_that_is_not_there_or_is_a_folder_and_admits_a_record_twin() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let opened = open(&board);
    let into = "/vendor/tasks/t";
    assert_eq!(
        planned(&opened, "/projects/zz", into).unwrap_err(),
        Code::ForeignNotFound
    );
    assert_eq!(
        planned(&opened, "/projects", into).unwrap_err(),
        Code::ForeignFolder
    );
    assert!(planned(&opened, "/projects/p", into).is_ok());
}

#[test]
fn add_refuses_a_board_with_no_id_or_origin_and_names_one_with_an_origin_by_its_remote() {
    let Boards {
        board,
        library: _library,
    } = boards(r#"{"$type": "board/config/v1"}"#);
    let into = "/vendor/tasks/t";
    assert_eq!(
        planned(&open(&board), "/projects/p", into).unwrap_err(),
        Code::ForeignUnnamedBoard
    );
    let remote = "[remote \"origin\"]\n\turl = git@github.com:acme/team-board.git\n";
    board.write(".git/config", Item::Appended(remote));
    let planned = planned(&open(&board), "/projects/p", into).unwrap();
    let uri = "board://acme/team-board/projects/p".parse().unwrap();
    assert_eq!(planned.path, foreign_path(&uri).unwrap());
}

#[test]
fn add_refuses_a_slug_that_holds_another_target_and_admits_the_same_target() {
    let Boards { board, library } = with_id();
    let uri = format!("board://~{ID}/projects/p");
    let stored = foreign_path(&uri.parse().unwrap()).unwrap();
    let physical = format!("{}.json", &stored.as_str()[1..]);
    let holding = |target: &str| {
        let record = json!({
            "$type": "board/foreign/v1",
            "target": target,
            "blob": "ab".repeat(20),
            "seen": SEEN,
        });
        let text = canonical_json(&record).as_str().to_owned();
        let commit = commit_in(&library, &[(&physical, &text)]);
        board.write(
            "vendor.json",
            Item::File(&mount_of(&library.path(), commit)),
        );
    };
    holding(&format!("board://~{ID}/projects/other"));
    let opened = open(&board);
    assert_eq!(
        planned(&opened, "/projects/p", "/vendor/tasks/t").unwrap_err(),
        Code::ForeignTaken
    );
    holding(&uri);
    let opened = open(&board);
    let planned = planned(&opened, "/projects/p", "/vendor/tasks/t").unwrap();
    assert!(planned.foreign && !planned.written());
}

/// Adds a foreign ref to `/projects/p` from the mount, and gives its path
/// as the board names it.
fn added(board: &Scenario) -> LogicalPath {
    let opened = open(board);
    let known = KnownBoards::default();
    let added = (opened.foreign(Some(&known), None))
        .add(&path("/projects/p"), &path("/vendor/tasks/t"), SEEN)
        .unwrap();
    path("/vendor").beneath(&added.planned.path).unwrap()
}

fn state(board: &Scenario, at: &LogicalPath) -> (TargetState, Option<LogicalPath>) {
    let opened = open(board);
    let known = KnownBoards::default();
    let mut foreign = opened.foreign(Some(&known), None);
    let listed = foreign.list(None, false).unwrap();
    let found = listed.iter().find(|row| row.path == *at).unwrap();
    (found.reading.state, found.reading.at.clone())
}

#[test]
fn a_target_is_same_then_changed_after_a_rewrite_and_seen_makes_it_same_then_missing_after_removal()
{
    let Boards {
        board,
        library: _library,
    } = with_id();
    let at = added(&board);
    let here = Some(path("/projects/p"));
    assert_eq!(state(&board, &at), (TargetState::Same, here.clone()));
    let changed = r#"{"$type": "lr/project/v1", "title": "renamed"}"#;
    (open(&board).put(&path("/projects/p"), Expect::Any, changed.as_bytes())).unwrap();
    assert_eq!(state(&board, &at), (TargetState::Changed, here.clone()));
    let opened = open(&board);
    let known = KnownBoards::default();
    let seen = (opened.foreign(Some(&known), None))
        .seen(std::slice::from_ref(&at), LATER)
        .unwrap();
    assert_eq!(seen.written, [at.clone()]);
    assert!(seen.refused.is_empty());
    assert_eq!(state(&board, &at), (TargetState::Same, here.clone()));
    remove(&board, "/projects/p");
    assert_eq!(state(&board, &at), (TargetState::Missing, here));
}

#[test]
fn seen_refuses_a_missing_target_and_writes_the_others() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let at = added(&board);
    let opened = open(&board);
    let known = KnownBoards::default();
    let other = (opened.foreign(Some(&known), None))
        .add(&path("/notes/plan.md"), &path("/vendor/tasks/t"), SEEN)
        .unwrap();
    let other = path("/vendor").beneath(&other.planned.path).unwrap();
    let opened = open(&board);
    opened
        .put(
            &path("/projects/p"),
            Expect::Any,
            br#"{"$type": "lr/project/v1", "title": "x"}"#,
        )
        .unwrap();
    board.write("notes/plan.md", Item::File("# Plan again\n"));
    remove(&board, "/projects/p");
    let opened = open(&board);
    let seen = (opened.foreign(Some(&known), None))
        .seen(&[at.clone(), other.clone()], LATER)
        .unwrap();
    assert_eq!(seen.written, [other.clone()]);
    let refused: Vec<(&LogicalPath, Code)> = (seen.refused.iter())
        .map(|(path, refusal)| (path, refusal_code(refusal)))
        .collect();
    assert_eq!(refused, [(&at, Code::ForeignNotFound)]);
    assert_eq!(state(&board, &other).0, TargetState::Same);
}

fn refusal_code(refusal: &board_model::Refusal) -> Code {
    match refusal.code {
        board_model::RefusalCode::Board(code) => code,
        board_model::RefusalCode::Plugin(_) => panic!("a plugin's code"),
    }
}

#[test]
fn a_target_in_a_board_nobody_reads_is_unreachable_with_boards_code() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let record = ForeignRecord::new(
        "board://~05h8xgjwbwbkphmq0aqfj1kzy7/projects/p"
            .parse()
            .unwrap(),
        ObjectId::from_hex(&"ab".repeat(20)).unwrap(),
        SEEN.to_owned(),
    );
    let opened = open(&board);
    let known = KnownBoards::default();
    let reading = opened.foreign(Some(&known), None).read(&record);
    assert_eq!(reading.state, TargetState::Unreachable);
    assert_eq!(reading.why, Some(Code::UriNotFound));
    assert_eq!(reading.at, None);
}

#[test]
fn a_target_through_a_mount_changes_only_after_the_mount_is_updated() {
    let Boards { board, library } = with_id();
    let opened = open(&board);
    let blob = blob_of(&opened, "/vendor/projects/q");
    let record = ForeignRecord::new(
        format!("board://~{ID}/vendor/projects/q").parse().unwrap(),
        blob,
        SEEN.to_owned(),
    );
    let known = KnownBoards::default();
    assert_eq!(
        opened.foreign(Some(&known), None).read(&record).state,
        TargetState::Same
    );
    let moved = r#"{"$type": "lr/project/v1", "title": "moved on"}"#;
    commit_in(&library, &[("projects/q.json", moved)]);
    let opened = open(&board);
    assert_eq!(
        opened.foreign(Some(&known), None).read(&record).state,
        TargetState::Same
    );
    (opened.mount_update(&path("/vendor"), Duration::from_secs(5))).unwrap();
    let opened = open(&board);
    let reading = opened.foreign(Some(&known), None).read(&record);
    assert_eq!(reading.state, TargetState::Changed);
    assert_eq!(reading.at, Some(path("/vendor/projects/q")));
}

#[test]
fn list_gives_each_foreign_ref_under_a_folder_and_changed_only_those_that_changed() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let at = added(&board);
    let opened = open(&board);
    let known = KnownBoards::default();
    let mut foreign = opened.foreign(Some(&known), None);
    let all = foreign.list(Some(&path("/vendor/foreign")), false).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].path, at);
    assert_eq!(all[0].record.seen(), SEEN);
    assert!(
        foreign
            .list(Some(&path("/projects")), false)
            .unwrap()
            .is_empty()
    );
    assert!(foreign.list(None, true).unwrap().is_empty());
    let changed = r#"{"$type": "lr/project/v1", "title": "renamed"}"#;
    (open(&board).put(&path("/projects/p"), Expect::Any, changed.as_bytes())).unwrap();
    let opened = open(&board);
    let mut foreign = opened.foreign(Some(&known), None);
    assert_eq!(foreign.list(None, true).unwrap().len(), 1);
}

#[test]
fn a_put_of_an_invalid_foreign_record_is_refused_and_its_valid_twin_is_written() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let opened = open(&board);
    let valid = json!({
        "$type": "board/foreign/v1",
        "target": format!("board://~{ID}/projects/p"),
        "blob": "ab".repeat(20),
        "seen": SEEN,
    });
    let mut invalid = valid.clone();
    invalid["blob"] = json!("not a blob");
    let error = opened
        .put(
            &path("/foreign/a"),
            Expect::Absent,
            canonical_json(&invalid).as_bytes(),
        )
        .unwrap_err();
    assert_eq!(error.code(), Code::RecordInvalid);
    opened
        .put(
            &path("/foreign/a"),
            Expect::Absent,
            canonical_json(&valid).as_bytes(),
        )
        .unwrap();
}
