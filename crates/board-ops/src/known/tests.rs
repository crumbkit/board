//! Known boards: from a repository that a known board mounts, Board opens
//! that board, with the directory's logical path as the prefix, as git runs
//! from a subdirectory (docs/architecture.md, Boards and entries).

use std::path::{Path, PathBuf};

use board_model::Refusal;
use board_scenario::seed::mount_of;
use board_scenario::{Item, Scenario};
use serde_json::{Value, json};

use super::*;
use crate::BuiltIn;
use crate::tests::board;

/// A repository with a commit and a `docs` directory, to mount.
fn library() -> Scenario {
    let library = Scenario::new();
    library.commit(&[("x.json", "1")]);
    library.write("docs/a.md", Item::File("a"));
    library
}

/// A board that mounts `library` at `/repos/lib`.
fn mounting(library: &Scenario) -> Scenario {
    let scenario = board();
    let commit = library.commit(&[("x.json", "1")]);
    let mount = mount_of(&library.path(), commit);
    scenario.write("repos/lib.json", Item::File(&mount));
    scenario
}

/// An XDG config directory whose known boards file holds `text`, or no
/// file when `text` is `None`.
fn config(text: Option<&str>) -> Scenario {
    let xdg = Scenario::new();
    if let Some(text) = text {
        xdg.write("board/config.json", Item::File(text));
    }
    xdg
}

/// The known boards file listing `boards`.
fn listing(boards: &[&Scenario]) -> Scenario {
    let roots: Vec<String> = boards.iter().map(|board| board.path()).collect();
    config(Some(&json!({"boards": roots}).to_string()))
}

/// The known boards file naming `personal` as the personal board.
fn naming(personal: &Scenario) -> Scenario {
    config(Some(&json!({"personal": personal.path()}).to_string()))
}

/// The known boards file in `xdg`.
fn file(xdg: &Scenario) -> PathBuf {
    xdg.workdir().join("board/config.json")
}

/// The known boards `xdg`'s file names, read as an adapter reads it.
fn known(xdg: &Scenario) -> Result<KnownBoards, Box<Refusal>> {
    let file = file(xdg);
    KnownBoards::parse(&file, std::fs::read(&file))
}

/// Opens the board for `start` with `xdg`'s known boards and `cache`, and
/// gives the logical path it starts at, or the refusal.
fn opened(start: &Path, xdg: &Scenario, cache: Option<&Path>) -> Result<String, Box<Refusal>> {
    let (_, prefix) = open(start, None, cache, || known(xdg), BuiltIn::default())?;
    Ok(match prefix {
        Some(Ok(path)) => path.to_string(),
        other => format!("{other:?}"),
    })
}

fn refused(start: &Path, xdg: &Scenario) -> Refusal {
    *opened(start, xdg, None).unwrap_err()
}

#[test]
fn a_mounted_repository_opens_its_board_and_an_unmounted_one_finds_no_board() {
    let library = library();
    let board = mounting(&library);
    let xdg = listing(&[&board]);
    assert_eq!(opened(library.workdir(), &xdg, None).unwrap(), "/repos/lib");
    let unmounted = Scenario::new();
    let lost = refused(unmounted.workdir(), &xdg);
    assert_eq!(lost.code.as_str(), "board::config::not_found");
    let empty = config(None);
    let lost = refused(unmounted.workdir(), &empty);
    assert_eq!(lost.code.as_str(), "board::config::not_found");
    let hint = format!(
        "; to run from a repository a board mounts, list that board in `{}` as \
         {{\"boards\": [\"<board directory>\"]}}",
        file(&empty).display()
    );
    let lost_hint = lost.hint.unwrap();
    assert!(lost_hint.ends_with(&hint), "{lost_hint}");
}

#[test]
fn a_linked_worktree_of_a_mounted_repository_opens_its_board() {
    let library = library();
    let board = mounting(&library);
    let xdg = listing(&[&board]);
    let pinned = library.commit(&[("x.json", "1")]);
    // A linked worktree as `git worktree add --detach` lays it out.
    let linked = format!("{}/linked", library.path());
    let git_dir = format!("{}/.git/worktrees/linked", library.path());
    library
        .write(
            ".git/worktrees/linked/HEAD",
            Item::File(&format!("{pinned}\n")),
        )
        .write(".git/worktrees/linked/commondir", Item::File("../..\n"))
        .write(
            ".git/worktrees/linked/gitdir",
            Item::File(&format!("{linked}/.git\n")),
        )
        .write("linked/.git", Item::File(&format!("gitdir: {git_dir}\n")))
        .write("linked/docs/a.md", Item::File("a"));
    let docs = Path::new(&linked).join("docs");
    assert_eq!(opened(&docs, &xdg, None).unwrap(), "/repos/lib/docs");
}

#[test]
fn two_known_boards_mounting_the_repository_are_refused_and_one_is_admitted() {
    let library = library();
    let (one, two) = (mounting(&library), mounting(&library));
    let both = listing(&[&one, &two]);
    let refusal = refused(library.workdir(), &both);
    assert_eq!(refusal.code.as_str(), "board::config::ambiguous");
    for board in [&one, &two] {
        let named = format!("{} at /repos/lib", board.path());
        assert!(refusal.message.contains(&named), "{}", refusal.message);
    }
    let hint = refusal.hint.unwrap();
    let named = format!("`{}`", file(&both).display());
    assert!(hint.contains(&named), "{hint}");
    let alone = listing(&[&one]);
    assert_eq!(
        opened(library.workdir(), &alone, None).unwrap(),
        "/repos/lib"
    );
}

#[test]
fn a_missing_or_empty_known_boards_file_finds_no_board_and_one_listing_the_board_finds_it() {
    let library = library();
    let board = mounting(&library);
    for xdg in [config(None), config(Some("")), config(Some("{}"))] {
        let lost = refused(library.workdir(), &xdg);
        assert_eq!(lost.code.as_str(), "board::config::not_found");
    }
    let found = opened(library.workdir(), &listing(&[&board]), None);
    assert_eq!(found.unwrap(), "/repos/lib");
}

#[test]
fn a_known_boards_file_that_is_not_a_list_is_refused_and_a_list_is_admitted() {
    let library = library();
    let board = mounting(&library);
    let field = config(Some(&json!({"board": [board.path()]}).to_string()));
    let refusal = refused(library.workdir(), &field);
    assert_eq!(refusal.code.as_str(), "board::config::invalid");
    let prefix = format!("{} is not a list of known boards: ", file(&field).display());
    assert!(refusal.message.starts_with(&prefix), "{}", refusal.message);
    let hint = format!(
        "write `{}` as {{\"boards\": [\"<board directory>\"], \"personal\": \"<board directory>\"}}, either key optional, or remove it",
        file(&field).display()
    );
    assert_eq!(refusal.hint.unwrap(), hint);
    let list = config(Some(&json!({"boards": [board.path()]}).to_string()));
    assert_eq!(
        opened(library.workdir(), &list, None).unwrap(),
        "/repos/lib"
    );
}

#[test]
fn outside_a_repository_the_known_boards_are_not_read_and_inside_one_they_are() {
    let library = library();
    let outside = tempfile::tempdir().unwrap();
    let unread = open(
        outside.path(),
        None,
        None,
        || panic!("read the known boards"),
        BuiltIn::default(),
    );
    let lost = *unread.unwrap_err();
    assert_eq!(lost.code.as_str(), "board::config::not_found");
    assert!(lost.hint.unwrap().starts_with("run `git init` first"));
    let xdg = config(Some("not json"));
    let refusal = refused(library.workdir(), &xdg);
    assert_eq!(refusal.code.as_str(), "board::config::invalid");
    let board = mounting(&library);
    let found = opened(library.workdir(), &listing(&[&board]), None);
    assert_eq!(found.unwrap(), "/repos/lib");
}

#[test]
fn a_known_boards_file_that_cannot_be_read_is_refused_and_a_missing_one_lists_none() {
    let library = library();
    let unreadable = Scenario::new();
    unreadable.write("board/config.json/inner", Item::File("a directory"));
    let refusal = refused(library.workdir(), &unreadable);
    assert_eq!(refusal.code.as_str(), "board::config::invalid");
    let missing = refused(library.workdir(), &config(None));
    assert_eq!(missing.code.as_str(), "board::config::not_found");
    let board = mounting(&library);
    let found = opened(library.workdir(), &listing(&[&board]), None);
    assert_eq!(found.unwrap(), "/repos/lib");
}

#[test]
fn one_board_listed_under_several_spellings_is_admitted_and_two_boards_are_ambiguous() {
    let library = library();
    let (one, two) = (mounting(&library), mounting(&library));
    let canonical = one.workdir().canonicalize().unwrap();
    let spellings = json!({"boards": [
        one.path(),
        canonical,
        format!("{}/", one.path()),
        one.workdir().join(".board"),
    ]});
    let xdg = config(Some(&spellings.to_string()));
    assert_eq!(opened(library.workdir(), &xdg, None).unwrap(), "/repos/lib");
    let refusal = refused(library.workdir(), &listing(&[&one, &two]));
    assert_eq!(refusal.code.as_str(), "board::config::ambiguous");
}

#[test]
fn known_boards_that_do_not_mount_the_repository_are_named_as_read_and_one_that_does_is_admitted() {
    let library = library();
    let board = mounting(&library);
    let nowhere = library.workdir().join("nowhere");
    let xdg = config(Some(
        &json!({"boards": [nowhere, board.path()]}).to_string(),
    ));
    let unmounted = Scenario::new();
    let lost = refused(unmounted.workdir(), &xdg);
    assert_eq!(lost.code.as_str(), "board::config::not_found");
    let read = format!(
        "; the known boards in `{}` were read and none has a mount or repo record for this \
         repository, and these could not be opened or refreshed: {}",
        file(&xdg).display(),
        nowhere.display()
    );
    assert!(lost.message.ends_with(&read), "{}", lost.message);
    let hint = lost.hint.unwrap();
    let put = "put a `board/repo/v1` record whose `remote` is this repository's origin";
    assert!(hint.starts_with(put), "{hint}");
    let all_opened = refused(unmounted.workdir(), &listing(&[&board]));
    let none = "none has a mount or repo record for this repository";
    assert!(all_opened.message.ends_with(none), "{}", all_opened.message);
    assert_eq!(opened(library.workdir(), &xdg, None).unwrap(), "/repos/lib");
}

#[test]
fn a_board_that_cannot_be_opened_is_passed_over() {
    let library = library();
    let board = mounting(&library);
    let nowhere = library.workdir().join("nowhere");
    let xdg = config(Some(
        &json!({"boards": [nowhere, board.path()]}).to_string(),
    ));
    assert_eq!(opened(library.workdir(), &xdg, None).unwrap(), "/repos/lib");
}

#[test]
fn a_known_board_that_is_there_but_cannot_be_opened_is_named_and_not_read_as_no_board() {
    let library = library();
    let board = mounting(&library);
    let broken = Scenario::new();
    broken.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "later_field": 1}"#),
    );
    let unmounted = Scenario::new();
    let xdg = listing(&[&broken, &board]);
    let refusal = refused(unmounted.workdir(), &xdg);
    assert_eq!(refusal.code.as_str(), "board::config::invalid");
    assert!(
        refusal
            .message
            .contains(&broken.workdir().display().to_string()),
        "{}",
        refusal.message
    );
    // It stops nothing when a later board matches.
    assert_eq!(
        opened(library.workdir(), &listing(&[&broken, &board]), None).unwrap(),
        "/repos/lib"
    );
    // The same board does not stop the repository it mounts from finding its
    // own, since that one is found before the list is read.
    assert_eq!(
        opened(library.workdir(), &listing(&[&board]), None).unwrap(),
        "/repos/lib"
    );
}

#[test]
fn discovery_answers_from_a_warm_index_as_from_a_cold_one_after_the_mount_moves() {
    let library = library();
    let board = mounting(&library);
    let xdg = listing(&[&board]);
    let cache = tempfile::tempdir().unwrap();
    let warm = || opened(library.workdir(), &xdg, Some(cache.path())).unwrap();
    let cold = || opened(library.workdir(), &xdg, None).unwrap();
    assert_eq!(warm(), "/repos/lib");
    assert_eq!(warm(), cold());
    let commit = library.commit(&[("x.json", "1")]);
    board.write("repos/lib.json", Item::Deleted).write(
        "vendor/lib.json",
        Item::Fresh(&mount_of(&library.path(), commit)),
    );
    assert_eq!(warm(), "/vendor/lib");
    assert_eq!(cold(), "/vendor/lib");
}

/// The refusal of `--personal` with `xdg`'s known boards.
fn no_personal(xdg: &Scenario) -> Refusal {
    *known(xdg).unwrap().personal(None).unwrap_err()
}

#[test]
fn personal_is_refused_when_the_known_boards_file_names_no_personal_board_and_admitted_when_it_does()
 {
    let personal = board();
    for xdg in [config(None), listing(&[&personal])] {
        let refusal = no_personal(&xdg);
        assert_eq!(refusal.code.as_str(), "board::config::not_found");
        let shown = file(&xdg).display().to_string();
        assert_eq!(
            refusal.message,
            format!("`{shown}` names no personal board")
        );
        let hint = format!(
            "run `board init --personal` in the personal board's directory, or name it in `{shown}` as {{\"personal\": \"<board directory>\"}}, the directory that holds .board/board.json"
        );
        assert_eq!(refusal.hint.unwrap(), hint);
    }
    let root = known(&naming(&personal)).unwrap().personal(None).unwrap();
    assert_eq!(root, personal.workdir());
}

#[test]
fn personal_naming_anything_but_a_boards_root_is_refused_and_the_root_is_admitted() {
    let library = library();
    let work = mounting(&library);
    let missing = work.workdir().join("missing");
    let below = work.workdir().join("projects");
    for named in [missing.as_path(), library.workdir(), below.as_path()] {
        let known_boards = json!({"boards": [work.path()], "personal": named});
        let xdg = config(Some(&known_boards.to_string()));
        let refusal = no_personal(&xdg);
        assert_eq!(refusal.code.as_str(), "board::config::not_found");
        let message = format!(
            "`personal` in `{}` names {}, which is not the root of a board",
            file(&xdg).display(),
            named.display()
        );
        assert_eq!(refusal.message, message);
        let hint = format!(
            "run `board init --personal` in the personal board's directory, or name it in `{}` as",
            file(&xdg).display()
        );
        assert!(refusal.hint.unwrap().starts_with(&hint));
    }
    let known_boards = json!({"boards": [work.path()], "personal": work.path()});
    let xdg = config(Some(&known_boards.to_string()));
    let root = known(&xdg).unwrap().personal(None).unwrap();
    assert_eq!(root, work.workdir());
}

#[test]
fn a_personal_board_whose_board_json_is_invalid_is_refused_as_invalid_and_a_valid_one_is_admitted()
{
    let personal = board();
    let xdg = naming(&personal);
    personal.write(".board/board.json", Item::File(r#"{"x": 1}"#));
    assert_eq!(no_personal(&xdg).code.as_str(), "board::config::invalid");
    let valid = r#"{"$type": "board/config/v1"}"#;
    personal.write(".board/board.json", Item::File(valid));
    let root = known(&xdg).unwrap().personal(None).unwrap();
    assert_eq!(root, personal.workdir());
}

#[test]
fn a_relative_personal_path_is_read_against_the_known_boards_files_directory() {
    let personal = board();
    let name = personal.workdir().file_name().unwrap();
    let relative = Path::new("../..").join(name);
    let xdg = config(Some(&json!({"personal": relative}).to_string()));
    assert_eq!(xdg.workdir().parent(), personal.workdir().parent());
    let root = known(&xdg).unwrap().personal(None).unwrap();
    assert_eq!(
        root.canonicalize().unwrap(),
        personal.workdir().canonicalize().unwrap()
    );
}

#[test]
fn a_day_start_that_is_not_hh_mm_is_refused_and_one_that_is_or_is_null_is_admitted() {
    for start in ["7am", "24:00", "07:60", "7:00"] {
        let xdg = config(Some(&json!({"day_start": start}).to_string()));
        let refusal = *known(&xdg).unwrap_err();
        assert_eq!(refusal.code.as_str(), "board::config::invalid", "{start}");
        let reason = format!("day_start {start:?} is not HH:MM, such as \"07:00\"");
        assert!(refusal.message.contains(&reason), "{}", refusal.message);
    }
    for (start, wanted) in [(json!("07:00"), Some("07:00")), (Value::Null, None)] {
        let xdg = config(Some(&json!({"day_start": start}).to_string()));
        assert_eq!(known(&xdg).unwrap().day_start(), wanted);
    }
}

#[test]
fn an_owner_names_the_person_from_me_means_and_one_that_is_blank_or_absent_names_none() {
    for (owner, wanted) in [
        (json!("olive"), Some("olive")),
        (json!(" Olive "), Some("Olive")),
        (json!(" "), None),
        (Value::Null, None),
    ] {
        let xdg = config(Some(&json!({"owner": owner}).to_string()));
        assert_eq!(known(&xdg).unwrap().owner(), wanted, "{owner}");
    }
    assert_eq!(config_owner(None), None);
}

/// The owner of a known boards file holding `text`, or of none.
fn config_owner(text: Option<&str>) -> Option<String> {
    known(&config(text)).unwrap().owner().map(str::to_owned)
}

/// A clone with `url` as its `origin` and a `docs` directory.
fn clone_of(url: &str) -> Scenario {
    let clone = library();
    let remote = format!("[remote \"origin\"]\n\turl = {url}\n");
    clone.write(".git/config", Item::Appended(&remote));
    clone
}

/// A board holding a repo record with no checkout for `remote` at `at`.
fn recording(remote: &str, at: &str) -> Scenario {
    let scenario = board();
    let record = json!({"$type": "board/repo/v1", "remote": remote}).to_string();
    scenario.write(at, Item::File(&record));
    scenario
}

#[test]
fn an_unmounted_clone_runs_with_its_repo_records_path_and_one_with_no_record_finds_no_board() {
    let clone = clone_of("git@github.com:example-org/lib.git");
    let stranger = clone_of("git@github.com:example-org/other.git");
    let board = recording("example-org/lib", "repos/lib.json");
    let xdg = listing(&[&board]);
    assert_eq!(opened(clone.workdir(), &xdg, None).unwrap(), "/repos/lib");
    let docs = clone.workdir().join("docs");
    assert_eq!(opened(&docs, &xdg, None).unwrap(), "/repos/lib");
    let lost = refused(stranger.workdir(), &xdg);
    assert_eq!(lost.code.as_str(), "board::config::not_found");
    assert!(lost.hint.unwrap().contains("board/repo/v1"));
}

#[test]
fn two_known_boards_with_a_repo_record_for_one_remote_are_ambiguous_and_one_is_admitted() {
    let clone = clone_of("https://github.com/example-org/lib.git");
    let one = recording("example-org/lib", "repos/lib.json");
    let two = recording("example-org/lib", "work/lib.json");
    let refusal = refused(clone.workdir(), &listing(&[&one, &two]));
    assert_eq!(refusal.code.as_str(), "board::config::ambiguous");
    assert!(
        refusal.message.contains("mount or repo record"),
        "{}",
        refusal.message
    );
    let admitted = opened(clone.workdir(), &listing(&[&one]), None).unwrap();
    assert_eq!(admitted, "/repos/lib");
}

#[test]
fn a_board_that_mounts_the_clone_wins_over_its_own_repo_record_by_remote() {
    let library = clone_of("git@github.com:example-org/lib.git");
    let commit = library.commit(&[("x.json", "1")]);
    let scenario = board();
    let record = json!({"$type": "board/repo/v1", "remote": "example-org/lib",
        "checkout": {"repo": library.path(), "follow": "main", "commit": commit.to_string()}});
    scenario.write("repos/lib.json", Item::File(&record.to_string()));
    let xdg = listing(&[&scenario]);
    let docs = library.workdir().join("docs");
    assert_eq!(opened(&docs, &xdg, None).unwrap(), "/repos/lib/docs");
}

#[test]
fn a_clone_one_board_mounts_runs_there_though_another_has_its_repo_record() {
    let library = clone_of("git@github.com:example-org/lib.git");
    let mounted = mounting(&library);
    let recorded = recording("example-org/lib", "repos/lib.json");
    let both = listing(&[&recorded, &mounted]);
    let docs = library.workdir().join("docs");
    let (_, prefix) = open(&docs, None, None, || known(&both), BuiltIn::default()).unwrap();
    assert_eq!(prefix.unwrap().unwrap().as_str(), "/repos/lib/docs");
}

/// A repository with `url` as its `origin`, a commit of `files` and a
/// `docs` directory, and that commit.
fn committed(url: &str, files: &[(&str, &str)]) -> (Scenario, board_model::ObjectId) {
    let repository = clone_of(url);
    let commit = repository.commit(files);
    (repository, commit)
}

#[test]
fn a_separate_clone_with_a_mounts_origin_opens_its_board_and_one_with_another_origin_finds_none() {
    let url = "git@github.com:example-org/lib.git";
    let (library, commit) = committed(url, &[("y.json", "1")]);
    let board = board();
    board.write(
        "repos/lib.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    let xdg = listing(&[&board]);
    let (clone, _) = committed("https://github.com/example-org/lib", &[("y.json", "1")]);
    let docs = clone.workdir().join("docs");
    assert_eq!(opened(&docs, &xdg, None).unwrap(), "/repos/lib/docs");
    let (stranger, _) = committed("git@github.com:example-org/other.git", &[("y.json", "1")]);
    let lost = refused(stranger.workdir(), &xdg);
    assert_eq!(lost.code.as_str(), "board::config::not_found");
}

#[test]
fn two_mounts_of_one_origin_open_the_one_whose_commit_the_clone_holds_and_are_ambiguous_when_it_holds_neither()
 {
    let url = "git@github.com:example-org/lib.git";
    let (one, first) = committed(url, &[("y.json", "1")]);
    let (two, second) = committed(url, &[("y.json", "2")]);
    assert_ne!(first, second);
    let board = board();
    board
        .write("repos/one.json", Item::File(&mount_of(&one.path(), first)))
        .write("repos/two.json", Item::File(&mount_of(&two.path(), second)));
    let xdg = listing(&[&board]);
    let (holding, held) = committed(url, &[("y.json", "2")]);
    assert_eq!(held, second, "the clone holds the second mount's commit");
    assert_eq!(opened(holding.workdir(), &xdg, None).unwrap(), "/repos/two");
    let (neither, _) = committed(url, &[("y.json", "3")]);
    let refusal = refused(neither.workdir(), &xdg);
    assert_eq!(refusal.code.as_str(), "board::config::ambiguous");
    for mount in ["/repos/one", "/repos/two"] {
        assert!(refusal.message.contains(mount), "{}", refusal.message);
    }
}

#[test]
fn a_mount_of_the_directorys_own_repository_wins_over_another_boards_mount_of_a_clone_with_its_origin()
 {
    let url = "git@github.com:example-org/lib.git";
    let (library, commit) = committed(url, &[("y.json", "1")]);
    let own = board();
    own.write(
        "repos/lib.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    let (other, second) = committed(url, &[("y.json", "2")]);
    let cloned = board();
    cloned.write(
        "repos/lib.json",
        Item::File(&mount_of(&other.path(), second)),
    );
    let docs = library.workdir().join("docs");
    let (board, prefix) = open(
        &docs,
        None,
        None,
        || known(&listing(&[&cloned, &own])),
        BuiltIn::default(),
    )
    .unwrap();
    assert_eq!(prefix.unwrap().unwrap().as_str(), "/repos/lib/docs");
    assert_eq!(
        board.repository().path(),
        own.workdir().canonicalize().unwrap()
    );
    let (stranger, _) = committed(url, &[("y.json", "3")]);
    let refusal = refused(stranger.workdir(), &listing(&[&cloned, &own]));
    assert_eq!(refusal.code.as_str(), "board::config::ambiguous");
}

#[test]
fn two_boards_mounting_clones_of_one_origin_open_the_one_whose_commit_the_clone_holds() {
    let url = "git@github.com:example-org/lib.git";
    let (one, first) = committed(url, &[("y.json", "1")]);
    let (two, second) = committed(url, &[("y.json", "2")]);
    let (a, b) = (board(), board());
    a.write("repos/lib.json", Item::File(&mount_of(&one.path(), first)));
    b.write("repos/lib.json", Item::File(&mount_of(&two.path(), second)));
    let (holding, _) = committed(url, &[("y.json", "2")]);
    let (board, prefix) = open(
        holding.workdir(),
        None,
        None,
        || known(&listing(&[&a, &b])),
        BuiltIn::default(),
    )
    .unwrap();
    assert_eq!(prefix.unwrap().unwrap().as_str(), "/repos/lib");
    assert_eq!(
        board.repository().path(),
        b.workdir().canonicalize().unwrap()
    );
}

#[test]
fn a_mount_of_a_clone_with_its_origin_wins_over_another_boards_repo_record_and_the_record_alone_is_used()
 {
    let url = "git@github.com:example-org/lib.git";
    let (library, commit) = committed(url, &[("y.json", "1")]);
    let mounted = board();
    mounted.write(
        "repos/lib.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    let recorded = recording("example-org/lib", "work/lib.json");
    let (clone, _) = committed(url, &[("y.json", "1")]);
    let docs = clone.workdir().join("docs");
    let both = listing(&[&recorded, &mounted]);
    assert_eq!(opened(&docs, &both, None).unwrap(), "/repos/lib/docs");
    let alone = listing(&[&recorded]);
    assert_eq!(opened(&docs, &alone, None).unwrap(), "/work/lib");
}

#[test]
fn a_checkout_one_board_mounts_beneath_a_done_change_runs_as_the_board_with_a_standing_mount_of_its_origin()
 {
    let url = "git@github.com:example-org/lib.git";
    let (library, commit) = committed(url, &[("y.json", "1")]);
    let (other, same) = committed(url, &[("y.json", "1")]);
    let standing = mount_of(&other.path(), same);
    let (a, b) = (board(), board());
    a.write("repos/lib.json", Item::File(&standing));
    let done = json!({"$type": "changes/change/v2", "phase": "done"}).to_string();
    b.write("changes/old.json", Item::File(&done)).write(
        "changes/old/source.json",
        Item::File(&mount_of(&library.path(), commit)),
    );
    let both = listing(&[&b, &a]);
    let (board, prefix) = open(
        library.workdir(),
        None,
        None,
        || known(&both),
        BuiltIn::default(),
    )
    .unwrap();
    assert_eq!(prefix.unwrap().unwrap().as_str(), "/repos/lib");
    assert_eq!(
        board.repository().path(),
        a.workdir().canonicalize().unwrap()
    );
    // With a standing mount of that origin in each board, neither wins.
    b.write("repos/lib.json", Item::File(&standing));
    let refusal = refused(library.workdir(), &both);
    assert_eq!(refusal.code.as_str(), "board::config::ambiguous");
}

/// A board whose `origin` is `url`.
fn originated(url: &str) -> Scenario {
    let scenario = board();
    let remote = format!("[remote \"origin\"]\n\turl = {url}\n");
    scenario.write(".git/config", Item::Appended(&remote));
    scenario
}

/// The board a URI names among `xdg`'s known boards, and the record's path,
/// or the refusal.
fn by_uri(uri: &str, xdg: &Scenario) -> Result<(PathBuf, String), Box<Refusal>> {
    let (root, path) = known(xdg)?.by_uri_from(uri, (None, BuiltIn::default()), None, None)?;
    Ok((root, path.to_string()))
}

#[test]
fn a_uri_runs_as_the_known_board_with_its_remote_and_one_with_another_remote_is_not_found() {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = listing(&[&team]);
    let (root, path) = by_uri("board://acme/team-board/tasks/fix-login", &xdg).unwrap();
    assert_eq!(root, PathBuf::from(team.path()));
    assert_eq!(path, "/tasks/fix-login");
    let lost = *by_uri("board://acme/other-board/tasks/fix-login", &xdg).unwrap_err();
    assert_eq!(lost.code.as_str(), "board::uri::not_found");
    assert!(lost.message.contains("acme/team-board"), "{}", lost.message);
    let hint = lost.hint.unwrap();
    assert!(hint.contains("`acme/other-board`"), "{hint}");
    assert!(hint.contains(&file(&xdg).display().to_string()), "{hint}");
}

#[test]
fn a_uri_takes_the_longest_known_remote_that_ends_at_a_slash() {
    let outer = originated("https://git.example.com/team");
    let inner = originated("https://git.example.com/team/board");
    let xdg = listing(&[&outer, &inner]);
    let uri = "board://https://git.example.com/team/board/tasks/a";
    let (root, path) = by_uri(uri, &xdg).unwrap();
    assert_eq!(
        (root, path.as_str()),
        (PathBuf::from(inner.path()), "/tasks/a")
    );
    let uri = "board://https://git.example.com/team/boarding/tasks/a";
    let (root, path) = by_uri(uri, &xdg).unwrap();
    assert_eq!(
        (root, path.as_str()),
        (PathBuf::from(outer.path()), "/boarding/tasks/a")
    );
}

#[test]
fn two_known_boards_with_one_remote_are_ambiguous_for_a_uri_and_one_is_admitted() {
    let one = originated("https://github.com/acme/team-board.git");
    let two = originated("git@github.com:acme/team-board.git");
    let uri = "board://acme/team-board/tasks/a";
    let refusal = *by_uri(uri, &listing(&[&one, &two])).unwrap_err();
    assert_eq!(refusal.code.as_str(), "board::uri::ambiguous");
    for board in [&one, &two] {
        assert!(
            refusal.message.contains(&board.path()),
            "{}",
            refusal.message
        );
    }
    assert!(by_uri(uri, &listing(&[&one])).is_ok());
}

#[test]
fn a_uri_without_a_remote_and_a_path_is_invalid_and_one_with_both_is_admitted() {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = listing(&[&team]);
    for uri in [
        "board://",
        "board://acme",
        "board://acme/team-board",
        "board://acme/team-board/tasks/../a",
        "https://acme/team-board/tasks/a",
    ] {
        let refusal = *by_uri(uri, &xdg).unwrap_err();
        assert_eq!(refusal.code.as_str(), "board::uri::invalid", "{uri}");
        assert!(refusal.message.contains(uri), "{}", refusal.message);
    }
    let (_, path) = by_uri("board://acme/team-board/", &xdg).unwrap();
    assert_eq!(path, "/");
}

/// The URI of the record at `path` in `board`, from the stored form of its
/// origin.
fn uri_in(board: &Scenario, path: &str) -> Option<String> {
    let opened = Board::open(board.workdir(), None).unwrap();
    let remote = opened.repository().remote()?;
    Some(format!("{}{remote}{path}", board_model::URI_SCHEME))
}

#[test]
fn a_github_remote_matches_a_uri_in_any_case_and_another_remote_matches_only_in_its_own() {
    let team = originated("git@github.com:Acme/Team-Board.git");
    assert_eq!(
        uri_in(&team, "/tasks/a").unwrap(),
        "board://Acme/Team-Board/tasks/a"
    );
    let xdg = listing(&[&team]);
    let (root, path) = by_uri("board://acme/team-board/tasks/a", &xdg).unwrap();
    assert_eq!(
        (root, path.as_str()),
        (PathBuf::from(team.path()), "/tasks/a")
    );
    let other = originated("https://git.example.com/Team");
    let xdg = listing(&[&other]);
    let lost = *by_uri("board://https://git.example.com/team/tasks/a", &xdg).unwrap_err();
    assert_eq!(lost.code.as_str(), "board::uri::not_found");
    assert!(by_uri("board://https://git.example.com/Team/tasks/a", &xdg).is_ok());
}

#[test]
fn a_uri_path_with_a_trailing_slash_is_read_as_the_same_plain_path_is() {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = listing(&[&team]);
    let (_, path) = by_uri("board://acme/team-board/tasks/", &xdg).unwrap();
    assert_eq!(path, "/tasks");
    let refused = *by_uri("board://acme/team-board/tasks//", &xdg).unwrap_err();
    assert_eq!(refused.code.as_str(), "board::uri::invalid");
}

#[test]
fn a_relative_origin_gives_an_absolute_uri_that_resolves_back_to_its_board() {
    let team = originated("../team.git");
    let uri = uri_in(&team, "/tasks/a").unwrap();
    assert!(!uri.contains(".."), "{uri}");
    assert!(uri.ends_with("/team.git/tasks/a"), "{uri}");
    let (root, path) = by_uri(&uri, &listing(&[&team])).unwrap();
    assert_eq!(
        (root, path.as_str()),
        (PathBuf::from(team.path()), "/tasks/a")
    );
}

#[test]
fn a_remote_that_is_not_on_github_is_named_in_the_hint_as_the_part_before_the_path() {
    let team = originated("git@github.com:acme/team-board.git");
    let xdg = listing(&[&team]);
    let uri = "board://https://git.example.com/team/tasks/a";
    let lost = *by_uri(uri, &xdg).unwrap_err();
    assert_eq!(lost.code.as_str(), "board::uri::not_found");
    let hint = lost.hint.unwrap();
    assert!(hint.contains(&format!("`{uri}`")), "{hint}");
    assert!(hint.contains("before the record's path"), "{hint}");
}

#[test]
fn a_known_board_that_cannot_be_opened_is_named_when_a_uri_is_not_found_or_ambiguous() {
    let team = originated("git@github.com:acme/team-board.git");
    let twin = originated("https://github.com/acme/team-board.git");
    let broken = Scenario::new();
    let xdg = listing(&[&broken, &team]);
    let lost = *by_uri("board://acme/other/tasks/a", &xdg).unwrap_err();
    assert_eq!(lost.code.as_str(), "board::uri::not_found");
    assert!(lost.message.contains(&broken.path()), "{}", lost.message);
    let both = listing(&[&broken, &team, &twin]);
    let ambiguous = *by_uri("board://acme/team-board/tasks/a", &both).unwrap_err();
    assert_eq!(ambiguous.code.as_str(), "board::uri::ambiguous");
    assert!(
        ambiguous.message.contains(&broken.path()),
        "{}",
        ambiguous.message
    );
    assert!(by_uri("board://acme/team-board/tasks/a", &xdg).is_ok());
}

/// Opens the board for `start` with `xdg`'s known boards, reading mounts
/// `at`, through the board `through` names if any, and gives the opened
/// board's root and the logical path the run starts at, or the refusal.
fn through(
    start: &Path,
    xdg: &Scenario,
    at: MountsAt,
    board: Option<&Path>,
) -> Result<(PathBuf, String), Box<Refusal>> {
    let (opened, prefix) = open_at(
        start,
        None,
        None,
        || known(xdg),
        at,
        board,
        BuiltIn::default(),
    )?;
    let prefix = match prefix {
        Some(Ok(path)) => path.to_string(),
        other => format!("{other:?}"),
    };
    Ok((opened.repository().path().to_path_buf(), prefix))
}

/// `scenario`'s root as an opened board names it.
fn root(scenario: &Scenario) -> PathBuf {
    scenario.workdir().canonicalize().unwrap()
}

#[test]
fn a_chosen_board_reads_its_mount_though_another_known_board_mounts_the_repository_and_without_one_it_is_ambiguous()
 {
    let library = library();
    let (one, two) = (mounting(&library), mounting(&library));
    let both = listing(&[&one, &two]);
    for at in [MountsAt::Pins, MountsAt::Checkout] {
        let refusal = *through(library.workdir(), &both, at, None).unwrap_err();
        assert_eq!(refusal.code.as_str(), "board::config::ambiguous");
        let hint = refusal.hint.unwrap();
        assert!(hint.contains("`board --board <dir> "), "{hint}");
        assert!(
            hint.contains(&format!("`{}`", file(&both).display())),
            "{hint}"
        );
        for chosen in [&one, &two] {
            let opened = through(library.workdir(), &both, at, Some(chosen.workdir()));
            assert_eq!(opened.unwrap(), (root(chosen), "/repos/lib".to_owned()));
        }
    }
}

#[test]
fn a_chosen_directory_that_is_not_a_boards_root_is_refused_naming_it_and_a_boards_root_is_admitted()
{
    let library = library();
    let board = mounting(&library);
    let xdg = listing(&[&board]);
    let inside = board.workdir().join(".board");
    let missing = board.workdir().join("missing");
    for chosen in [library.workdir(), inside.as_path(), missing.as_path()] {
        let refusal = *through(library.workdir(), &xdg, MountsAt::Pins, Some(chosen)).unwrap_err();
        assert_eq!(
            refusal.code.as_str(),
            "board::config::not_found",
            "{chosen:?}"
        );
        let named = chosen.display().to_string();
        assert!(refusal.message.contains(&named), "{}", refusal.message);
        assert!(refusal.message.contains("--board"), "{}", refusal.message);
    }
    let opened = through(
        library.workdir(),
        &xdg,
        MountsAt::Pins,
        Some(board.workdir()),
    );
    assert_eq!(opened.unwrap(), (root(&board), "/repos/lib".to_owned()));
}

#[test]
fn a_chosen_board_that_does_not_mount_the_repository_is_refused_naming_it_and_one_that_does_is_admitted()
 {
    let library = library();
    let (mounts, other) = (mounting(&library), board());
    let xdg = listing(&[&mounts, &other]);
    for at in [MountsAt::Pins, MountsAt::Checkout] {
        let refusal = *through(library.workdir(), &xdg, at, Some(other.workdir())).unwrap_err();
        assert_eq!(refusal.code.as_str(), "board::config::not_found");
        let named = other.workdir().display().to_string();
        assert!(refusal.message.contains(&named), "{}", refusal.message);
        let opened = through(library.workdir(), &xdg, at, Some(mounts.workdir()));
        assert_eq!(opened.unwrap(), (root(&mounts), "/repos/lib".to_owned()));
    }
}

#[test]
fn with_checkout_a_boards_own_tree_reads_the_known_board_that_mounts_it_and_without_it_opens_as_itself()
 {
    let inner = board();
    let outer = mounting(&inner);
    let xdg = listing(&[&outer]);
    let start = inner.workdir();
    let own = through(start, &xdg, MountsAt::Pins, None).unwrap();
    assert_eq!(own, (root(&inner), "/".to_owned()));
    let mounted = through(start, &xdg, MountsAt::Checkout, None).unwrap();
    assert_eq!(mounted, (root(&outer), "/repos/lib".to_owned()));
    let unmounted = *through(start, &listing(&[]), MountsAt::Checkout, None).unwrap_err();
    assert_eq!(unmounted.code.as_str(), "board::cli::usage");
    assert!(
        unmounted.message.contains("is in the board's own tree"),
        "{}",
        unmounted.message
    );
}

#[test]
fn without_checkout_a_boards_own_tree_chosen_as_itself_opens_as_itself_and_through_a_board_that_mounts_it_reads_that_mount()
 {
    let inner = board();
    let outer = mounting(&inner);
    let xdg = listing(&[&outer]);
    let start = inner.workdir();
    let itself = through(start, &xdg, MountsAt::Pins, Some(start)).unwrap();
    assert_eq!(itself, (root(&inner), "/".to_owned()));
    let mounted = through(start, &xdg, MountsAt::Pins, Some(outer.workdir())).unwrap();
    assert_eq!(mounted, (root(&outer), "/repos/lib".to_owned()));
}

/// A board that mounts `library` at `/repos/lib` and enables `plans`.
fn enabling_plans(library: &Scenario) -> Scenario {
    let board = mounting(library);
    let config = r#"{"$type": "board/config/v1", "plugins": ["plans"]}"#;
    board.write(".board/board.json", Item::File(config));
    board
}

/// A linked worktree of `repository`, as `git worktree add --detach` lays
/// it out, holding the board's own `.board/board.json`.
fn linked_board(repository: &Scenario) -> PathBuf {
    let head = repository.commit(&[("x.json", "1")]);
    let linked = format!("{}/linked", repository.path());
    let git_dir = format!("{}/.git/worktrees/linked", repository.path());
    repository
        .write(
            ".git/worktrees/linked/HEAD",
            Item::File(&format!("{head}\n")),
        )
        .write(".git/worktrees/linked/commondir", Item::File("../..\n"))
        .write(
            ".git/worktrees/linked/gitdir",
            Item::File(&format!("{linked}/.git\n")),
        )
        .write("linked/.git", Item::File(&format!("gitdir: {git_dir}\n")))
        .write(
            "linked/.board/board.json",
            Item::File(r#"{"$type": "board/config/v1"}"#),
        );
    PathBuf::from(linked).canonicalize().unwrap()
}

/// The known boards in `xdg` other than the one at `opened` that hold
/// `start` and enable plans.
fn plans_enabled_elsewhere(xdg: &Scenario, opened: &Path, start: &Path) -> Vec<PathBuf> {
    let plans: PluginName = "plans".parse().unwrap();
    enabling(
        &known(xdg).unwrap(),
        opened,
        start,
        &plans,
        None,
        None,
        BuiltIn::default(),
    )
}

#[test]
fn the_known_board_that_mounts_a_linked_worktree_of_a_boards_own_tree_and_enables_the_plugin_is_found()
 {
    let own = board();
    let linked = linked_board(&own);
    let mounts = enabling_plans(&own);
    let (opened, _) = open(
        &linked,
        None,
        None,
        || known(&listing(&[&mounts])),
        BuiltIn::default(),
    )
    .unwrap();
    let opened = opened.repository().path().to_path_buf();
    assert_eq!(opened, linked);
    let xdg = listing(&[&mounts]);
    assert_eq!(
        plans_enabled_elsewhere(&xdg, &opened, &linked),
        vec![mounts.workdir().to_path_buf()]
    );
    // A board that mounts the repository but does not enable the plugin, and
    // one that enables it but does not mount the repository, are left out.
    let (disabled, unmounting) = (mounting(&own), board());
    let config = r#"{"$type": "board/config/v1", "plugins": ["plans"]}"#;
    unmounting.write(".board/board.json", Item::File(config));
    let others = listing(&[&disabled, &unmounting]);
    assert_eq!(
        plans_enabled_elsewhere(&others, &opened, &linked),
        Vec::<PathBuf>::new()
    );
}

#[test]
fn the_opened_board_and_boards_that_cannot_be_opened_or_are_no_board_are_left_out() {
    let own = board();
    let linked = linked_board(&own);
    let mounts = enabling_plans(&own);
    // The opened board itself, though it were listed and enabled the plugin.
    let config = r#"{"$type": "board/config/v1", "plugins": ["plans"]}"#;
    own.write("linked/.board/board.json", Item::File(config));
    let broken = Scenario::new();
    broken.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "later_field": 1}"#),
    );
    let gone = Scenario::new();
    let nowhere = own.workdir().join("nowhere");
    let xdg = config_listing(&[
        linked.clone(),
        broken.workdir().to_path_buf(),
        gone.workdir().to_path_buf(),
        nowhere,
        mounts.workdir().to_path_buf(),
    ]);
    assert_eq!(
        plans_enabled_elsewhere(&xdg, &linked, &linked),
        vec![mounts.workdir().to_path_buf()]
    );
}

#[test]
fn outside_a_git_repository_no_known_board_is_found() {
    let own = board();
    let mounts = enabling_plans(&own);
    let outside = tempfile::tempdir().unwrap();
    let outside = outside.path().canonicalize().unwrap();
    let xdg = listing(&[&mounts]);
    assert_eq!(
        plans_enabled_elsewhere(&xdg, &root(&own), &outside),
        Vec::<PathBuf>::new()
    );
}

/// The known boards file listing `roots`.
fn config_listing(roots: &[PathBuf]) -> Scenario {
    config(Some(&json!({"boards": roots}).to_string()))
}

/// A board the known boards file lists by a relative path is read against
/// the file's directory, and one listed by an absolute path as it is.
#[test]
fn the_boards_a_known_boards_file_lists_are_read_against_its_directory() {
    let xdg = config(Some(r#"{"boards": ["boards/a", "/srv/b"]}"#));
    let directory = file(&xdg).parent().unwrap().to_path_buf();
    assert_eq!(
        known(&xdg).unwrap().boards(),
        [directory.join("boards/a"), PathBuf::from("/srv/b")]
    );
}
