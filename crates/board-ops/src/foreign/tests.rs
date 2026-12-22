//! Foreign refs: one record per target in the tree that refers outside
//! itself, and the state of each target as its board reads it now.

use std::time::{Duration, SystemTime};

use board_model::{
    Code, ForeignRecord, LogicalPath, ObjectId, canonical_json, foreign_path, moment,
};
use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::{Planned, TargetState};
use crate::put::{Expect, Referrers, Removing, Unmatched};
use crate::tests::{PROJECT_SCHEMA, TASK_SCHEMA, open};
use crate::{Board, KnownBoards};

const ID: &str = "05h8xgjwbwbkphmq0aqfj1kzy6";
/// The board id of the library in [`with_library_id`].
const LIBRARY_ID: &str = "05h8xgjwbwbkphmq0aqfj1kzy8";
const SEEN: &str = "2026-12-05T10:00:00Z";
const LATER: &str = "2026-12-06T10:00:00Z";

fn path(text: &str) -> LogicalPath {
    text.parse().unwrap()
}

/// The moment `text`, a time in UTC, names.
fn time(text: &str) -> SystemTime {
    moment(text).unwrap()
}

/// A board holding the id `ID`, a project and a note, that commits its
/// puts, mounting at `/vendor` a library board that commits too.
struct Boards {
    board: Scenario,
    library: Scenario,
}

fn library(config: &str) -> (Scenario, ObjectId) {
    let library = Scenario::new();
    let files = [
        (".board/board.json", config),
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
    boards_with(config, r#"{"$type": "board/config/v1"}"#)
}

fn boards_with(config: &str, library_config: &str) -> Boards {
    let board = crate::tests::board();
    board.identified();
    board.write(".board/board.json", Item::File(config));
    board.write("notes/plan.md", Item::File("# Plan\n"));
    let (library, commit) = library(library_config);
    board.write(
        "vendor.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    Boards { board, library }
}

fn config_of(id: &str) -> String {
    format!(
        r#"{{"$type": "board/config/v1", "min_board": {{"version": "0.0.0", "board_id": "{id}"}}}}"#
    )
}

fn with_id() -> Boards {
    boards(&config_of(ID))
}

/// [`with_id`], whose library holds the id `LIBRARY_ID`.
fn with_library_id() -> Boards {
    boards_with(&config_of(ID), &config_of(LIBRARY_ID))
}

/// A foreign ref to `uri` that keeps `blob`, recorded at `SEEN`.
fn record(uri: &str, blob: ObjectId) -> ForeignRecord {
    ForeignRecord::new(uri.parse().unwrap(), blob, time(SEEN))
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
        .plan(&path(target), &path(into), time(SEEN))
        .map_err(|error| error.code())
}

#[test]
fn add_from_a_mount_writes_one_record_in_the_mounts_tree_and_a_second_add_writes_nothing() {
    let Boards { board, library } = with_id();
    let opened = open(&board);
    let known = KnownBoards::default();
    let added = (opened.foreign(Some(&known), None))
        .add(&path("/projects/p"), &path("/vendor/tasks/t"), time(SEEN))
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
        .add(&path("/projects/p"), &path("/vendor/tasks/u"), time(LATER))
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
        .add(&path("/projects/p"), &path("/vendor/tasks/t"), time(SEEN))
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
        .seen(std::slice::from_ref(&at), time(LATER))
        .unwrap();
    assert_eq!(seen.written, std::slice::from_ref(&at));
    assert_eq!(state(&board, &at), (TargetState::Same, here.clone()));
    remove(&board, "/projects/p");
    assert_eq!(state(&board, &at), (TargetState::Missing, here));
}

#[test]
fn seen_with_a_missing_target_refuses_every_path_and_writes_none_and_without_it_writes_the_rest() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let at = added(&board);
    let opened = open(&board);
    let known = KnownBoards::default();
    let other = (opened.foreign(Some(&known), None))
        .add(
            &path("/notes/plan.md"),
            &path("/vendor/tasks/t"),
            time(SEEN),
        )
        .unwrap();
    let other = path("/vendor").beneath(&other.planned.path).unwrap();
    board.write("notes/plan.md", Item::File("# Plan again\n"));
    remove(&board, "/projects/p");
    let opened = open(&board);
    let error = (opened.foreign(Some(&known), None))
        .seen(&[other.clone(), at.clone()], time(LATER))
        .unwrap_err();
    assert_eq!(error.code(), Code::ForeignNotFound, "{error}");
    assert!(error.to_string().contains(at.as_str()), "{error}");
    assert_eq!(state(&board, &other).0, TargetState::Changed);
    let opened = open(&board);
    let seen = (opened.foreign(Some(&known), None))
        .seen(std::slice::from_ref(&other), time(LATER))
        .unwrap();
    assert_eq!(seen.written, std::slice::from_ref(&other));
    assert!(seen.commit.is_some());
    assert_eq!(state(&board, &other).0, TargetState::Same);
}

#[test]
fn a_target_in_a_board_nobody_reads_is_unreachable_with_boards_code() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let record = record(
        "board://~05h8xgjwbwbkphmq0aqfj1kzy7/projects/p",
        ObjectId::from_hex(&"ab".repeat(20)).unwrap(),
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
    let record = record(&format!("board://~{ID}/vendor/projects/q"), blob);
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
    assert_eq!(foreign.list(Some(&path("/projects")), false).unwrap(), []);
    assert_eq!(foreign.list(None, true).unwrap(), []);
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

/// The known boards a file listing `roots` names.
fn known_of(roots: &[&std::path::Path]) -> KnownBoards {
    let file = std::path::Path::new("/known/config.json");
    let listed = json!({ "boards": roots }).to_string().into_bytes();
    KnownBoards::parse(file, Ok(listed)).unwrap()
}

#[test]
fn a_ref_read_in_a_board_of_its_own_finds_its_target_through_the_known_boards_as_it_changes_and_goes()
 {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let notes = crate::tests::board();
    let blob = blob_of(&open(&board), "/projects/p");
    let record = record(&format!("board://~{ID}/projects/p"), blob);
    let read = |known: &KnownBoards| {
        let opened = open(&notes);
        let reading = opened.foreign(Some(known), None).read(&record);
        (reading.state, reading.at, reading.now)
    };
    let unknown = read(&KnownBoards::default());
    assert_eq!(unknown.0, TargetState::Unreachable);
    let known = known_of(&[board.workdir()]);
    assert_eq!(read(&known), (TargetState::Same, None, Some(blob)));
    let changed = r#"{"$type": "lr/project/v1", "title": "renamed"}"#;
    (open(&board).put(&path("/projects/p"), Expect::Any, changed.as_bytes())).unwrap();
    let now = blob_of(&open(&board), "/projects/p");
    assert_eq!(read(&known), (TargetState::Changed, None, Some(now)));
    remove(&board, "/projects/p");
    assert_eq!(read(&known), (TargetState::Missing, None, None));
}

#[test]
fn a_ref_to_a_board_this_board_mounts_is_read_in_that_board_and_named_at_the_mount() {
    let Boards {
        board,
        library: _library,
    } = with_library_id();
    let opened = open(&board);
    let blob = blob_of(&opened, "/vendor/projects/q");
    let known = KnownBoards::default();
    let mut foreign = opened.foreign(Some(&known), None);
    let there = foreign.read(&record(&format!("board://~{LIBRARY_ID}/projects/q"), blob));
    assert_eq!(
        (there.state, there.at),
        (TargetState::Same, Some(path("/vendor/projects/q")))
    );
    let gone = foreign.read(&record(&format!("board://~{LIBRARY_ID}/projects/zz"), blob));
    assert_eq!(
        (gone.state, gone.at),
        (TargetState::Missing, Some(path("/vendor/projects/zz")))
    );
}

#[test]
fn a_ref_whose_uri_names_this_board_by_its_origin_in_any_case_is_read_here_beside_another_clone_and_another_origin_is_not()
 {
    let Boards {
        board,
        library: _library,
    } = boards(r#"{"$type": "board/config/v1"}"#);
    let remote = "[remote \"origin\"]\n\turl = git@github.com:acme/team-board.git\n";
    board.write(".git/config", Item::Appended(remote));
    let clone = crate::tests::board();
    clone.write(".git/config", Item::Appended(remote));
    let opened = open(&board);
    let blob = blob_of(&opened, "/projects/p");
    let known = known_of(&[clone.workdir()]);
    let mut foreign = opened.foreign(Some(&known), None);
    for uri in [
        "board://acme/team-board/projects/p",
        "board://Acme/Team-Board/projects/p",
    ] {
        let reading = foreign.read(&record(uri, blob));
        assert_eq!(
            (reading.state, reading.at),
            (TargetState::Same, Some(path("/projects/p"))),
            "{uri}"
        );
    }
    let other = foreign.read(&record("board://acme/other-board/projects/p", blob));
    assert_eq!(other.state, TargetState::Unreachable);
}

#[test]
fn add_from_a_mount_to_another_mount_point_keeps_the_pointers_blob_and_reads_same() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let (shelf, commit) = library(r#"{"$type": "board/config/v1"}"#);
    board.write("shelf.json", Item::File(&mount_of(&shelf.path(), commit)));
    let opened = open(&board);
    let located = opened.locate(&path("/shelf")).unwrap();
    let board_model::Object::Blob(pointer) = located.pointers.last().unwrap().object else {
        panic!("the mount's pointer is a file");
    };
    let known = KnownBoards::default();
    let added = (opened.foreign(Some(&known), None))
        .add(&path("/shelf"), &path("/vendor/tasks/t"), time(SEEN))
        .unwrap();
    let uri = format!("board://~{ID}/shelf");
    assert_eq!(
        added.planned.path,
        foreign_path(&uri.parse().unwrap()).unwrap()
    );
    let written = added.planned.write.unwrap();
    assert_eq!(written.blob(), pointer, "the ref keeps the pointer's blob");
    let at = path("/vendor").beneath(&added.planned.path).unwrap();
    let here = Some(path("/shelf"));
    assert_eq!(state(&board, &at), (TargetState::Same, here.clone()));
    commit_in(
        &shelf,
        &[(
            "projects/q.json",
            r#"{"$type": "lr/project/v1", "title": "on"}"#,
        )],
    );
    (open(&board).mount_update(&path("/shelf"), Duration::from_secs(5))).unwrap();
    assert_eq!(state(&board, &at), (TargetState::Changed, here));
}

#[test]
fn add_refuses_a_folder_inside_a_mount_with_a_hint_that_names_the_mount() {
    let Boards {
        board,
        library: _library,
    } = with_id();
    let opened = open(&board);
    let known = KnownBoards::default();
    let refused = |target: &str| {
        (opened.foreign(Some(&known), None))
            .plan(&path(target), &path("/tasks/t"), time(SEEN))
            .unwrap_err()
    };
    let inside = refused("/vendor/projects");
    assert_eq!(inside.code(), Code::ForeignFolder);
    assert!(
        inside.to_string().contains("or a mounted repository"),
        "{inside}"
    );
    let hint = inside.refusal().hint.unwrap();
    assert!(hint.contains("or the repository /vendor"), "{hint}");
    assert!(hint.contains("`board ls /vendor/projects`"), "{hint}");
    let outside = refused("/notes");
    assert_eq!(outside.code(), Code::ForeignFolder);
    let hint = outside.refusal().hint.unwrap();
    assert!(!hint.contains("or the repository"), "{hint}");
    assert!(planned(&opened, "/vendor", "/tasks/t").is_ok());
}
