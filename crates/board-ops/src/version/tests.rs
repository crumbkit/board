//! Reading versions, and comparing them with a board's `min_board`.

use board_model::Code;
use board_scenario::{Item, Scenario};
use board_tree::LOCK_WAIT;

use super::Version;
use crate::Expect;
use crate::put::{Referrers, Removing, Unmatched};
use crate::tests::{board, open, task};

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

/// The test board with `min_board` set to the JSON `min_board`, or not set
/// when `None`.
fn gated(min_board: Option<&str>) -> Scenario {
    let scenario = board();
    let config = match min_board {
        Some(json) => format!(r#"{{"$type": "board/config/v1", "min_board": {json}}}"#),
        None => r#"{"$type": "board/config/v1"}"#.to_owned(),
    };
    scenario.write(".board/board.json", Item::File(&config));
    scenario.identified();
    scenario
}

fn running(scenario: &Scenario, version: &str) -> crate::Board {
    let mut board = open(scenario);
    board.running_as(version.parse().unwrap());
    board
}

fn put_as(scenario: &Scenario, version: &str) -> Result<(), Code> {
    let path = "/tasks/a".parse().unwrap();
    let record = task(r#", "project": "/projects/p""#);
    running(scenario, version)
        .put(&path, Expect::Any, record.as_bytes())
        .map(|_| ())
        .map_err(|error| error.code())
}

fn sync_as(scenario: &Scenario, version: &str) -> Result<(), Code> {
    running(scenario, version)
        .sync(false, board_tree::GIT_DEADLINE)
        .map(|_| ())
        .map_err(|error| error.code())
}

fn rm_as(scenario: &Scenario, version: &str) -> Result<(), Code> {
    let path = "/projects/p".parse().unwrap();
    running(scenario, version)
        .remove_waiting(
            &path,
            Removing::File(Expect::Any),
            Unmatched::Refuse,
            Referrers::LeaveDangling,
            None,
            LOCK_WAIT,
        )
        .map(|_| ())
        .map_err(|error| error.code())
}

fn batch_as(scenario: &Scenario, version: &str) -> Result<(), Code> {
    let record = task(r#", "project": "/projects/p""#);
    let line = format!(r#"{{"path": "/tasks/a", "record": {record}}}"#) + "\n";
    running(scenario, version)
        .put_batch(&mut line.as_bytes())
        .map(|_| ())
        .map_err(|error| error.code())
}

const REFUSED: Result<(), Code> = Err(Code::ConfigBoardTooOld);

#[test]
fn a_version_reads_major_minor_patch_and_ignores_a_suffix() {
    assert_eq!(version("1.2.3").to_string(), "1.2.3");
    assert_eq!(version("0.0.0+45aafa9"), version("0.0.0"));
    assert_eq!(version("1.2.3-rc1"), version("1.2.3-rc1"));
    assert!(version("1.10.0") > version("1.9.9"));
    for bad in ["", "1", "1.2", "1.2.3.4", "1.x.3", "v1.2.3", "1.2.-3"] {
        assert!(bad.parse::<Version>().is_err(), "{bad}");
    }
}

#[test]
fn a_pre_release_is_older_than_the_release_it_precedes() {
    assert!(version("1.2.0-rc1") < version("1.2.0"));
    assert!(version("1.2.0-rc1") > version("1.1.9"));
    let scenario = gated(Some(r#"{"version": "1.2.0"}"#));
    assert_eq!(put_as(&scenario, "1.2.0-rc1"), REFUSED);
    assert_eq!(put_as(&scenario, "1.2.0"), Ok(()));
}

#[test]
fn a_version_written_as_two_numbers_or_with_a_v_is_explained_in_the_write_refusal() {
    for (bad, json) in [
        ("1.0", r#"{"version": "1.0"}"#),
        ("v0.4.0", r#"{"version": "v0.4.0"}"#),
    ] {
        let error = bad.parse::<Version>().unwrap_err();
        assert!(error.contains("a version is major.minor.patch"), "{error}");
        let scenario = gated(Some(json));
        let path = "/tasks/a".parse().unwrap();
        let error = running(&scenario, "9.9.9")
            .put(&path, Expect::Any, b"{}")
            .unwrap_err();
        assert_eq!(error.code(), Code::ConfigMinBoardUnreadable, "{json}");
        assert!(
            error.to_string().contains("major.minor.patch"),
            "{json}: {error}"
        );
    }
}

#[test]
fn an_older_version_is_refused_a_put_and_an_equal_or_newer_one_is_admitted() {
    let scenario = gated(Some(r#"{"version": "1.2.0"}"#));
    assert_eq!(put_as(&scenario, "1.1.9"), REFUSED);
    assert_eq!(put_as(&scenario, "1.2.0+abc"), Ok(()));
    assert_eq!(put_as(&scenario, "1.3.0"), Ok(()));
}

#[test]
fn an_older_version_is_refused_a_sync_and_an_equal_or_newer_one_is_not() {
    let scenario = gated(Some(r#"{"version": "1.2.0"}"#));
    assert_eq!(sync_as(&scenario, "1.1.9"), REFUSED);
    // The board has no remote, so a sync that is admitted stops later, for
    // another reason.
    assert_ne!(sync_as(&scenario, "1.2.0"), REFUSED);
    assert_ne!(sync_as(&scenario, "1.3.0"), REFUSED);
}

#[test]
fn an_older_version_is_refused_an_rm_and_an_equal_one_is_admitted() {
    let scenario = gated(Some(r#"{"version": "1.2.0"}"#));
    assert_eq!(rm_as(&scenario, "1.1.9"), REFUSED);
    assert_eq!(rm_as(&scenario, "1.2.0"), Ok(()));
}

#[test]
fn an_older_version_is_refused_a_batch_and_an_equal_one_is_admitted() {
    let scenario = gated(Some(r#"{"version": "1.2.0"}"#));
    assert_eq!(batch_as(&scenario, "1.1.9"), REFUSED);
    assert_eq!(batch_as(&scenario, "1.2.0"), Ok(()));
}

#[test]
fn an_older_version_still_reads() {
    let scenario = gated(Some(r#"{"version": "1.2.0"}"#));
    let board = running(&scenario, "1.1.9");
    assert!(board.get(&"/projects/p".parse().unwrap()).is_ok());
}

#[test]
fn a_board_without_min_board_admits_every_version() {
    let scenario = gated(None);
    assert_eq!(put_as(&scenario, "0.0.1"), Ok(()));
}

#[test]
fn a_build_numbered_0_0_0_is_refused_by_a_version_and_admitted_by_0_0_0() {
    let scenario = gated(Some(r#"{"version": "0.1.0"}"#));
    assert_eq!(put_as(&scenario, "0.0.0+45aafa9"), REFUSED);
    let scenario = gated(Some(r#"{"version": "0.0.0"}"#));
    assert_eq!(put_as(&scenario, "0.0.0+45aafa9"), Ok(()));
}

/// Every `min_board` this Board cannot read.
pub(crate) const UNREADABLE: [&str; 12] = [
    r#""soon""#,
    r#""1.0.0""#,
    r#""2026-11-13T00:00:00Z""#,
    "{}",
    r#"{"version": "1.0.0", "ids": true}"#,
    r#"{"version": "x"}"#,
    r#"{"version": "1.0"}"#,
    r#"{"version": 1}"#,
    r#"{"version": "1.0.0", "built": "2026-11-13T00:00:00Z"}"#,
    r#"{"since": "1.0.0"}"#,
    r#"{"version": "1.0.0", "commit": "abc"}"#,
    "3",
];

#[test]
fn a_min_board_this_board_cannot_read_still_opens_the_board_and_reads_it() {
    for json in UNREADABLE {
        let scenario = gated(Some(json));
        let board = crate::Board::open(scenario.workdir(), None)
            .unwrap_or_else(|error| panic!("{json} stopped the board opening: {error}"));
        assert!(board.get(&"/projects/p".parse().unwrap()).is_ok(), "{json}");
    }
}

#[test]
fn a_min_board_this_board_cannot_read_refuses_every_write_naming_the_field() {
    for json in UNREADABLE {
        let scenario = gated(Some(json));
        assert_eq!(
            put_as(&scenario, "9.9.9"),
            Err(Code::ConfigMinBoardUnreadable),
            "{json}"
        );
        assert_eq!(
            batch_as(&scenario, "9.9.9"),
            Err(Code::ConfigMinBoardUnreadable),
            "{json}"
        );
        assert_eq!(
            rm_as(&scenario, "9.9.9"),
            Err(Code::ConfigMinBoardUnreadable),
            "{json}"
        );
        assert_eq!(
            sync_as(&scenario, "9.9.9"),
            Err(Code::ConfigMinBoardUnreadable),
            "{json}"
        );
    }
}

#[test]
fn a_locked_board_gives_the_hand_edit_steps_in_its_refusal_of_the_put_that_would_repair_it() {
    for (json, why) in [
        (r#""0.4.0""#, r#""0.4.0" is not an object"#),
        (
            r#"{"version": "0.4.0", "ids": true}"#,
            r#"the key "ids" is not one of `version` and `board_id`"#,
        ),
    ] {
        let scenario = gated(Some(json));
        let path = "/.board/board".parse().unwrap();
        let repair = br#"{"$type": "board/config/v1", "min_board": {"version": "0.4.0"}}"#;
        let error = running(&scenario, "9.9.9")
            .put(&path, Expect::Any, repair)
            .unwrap_err();
        assert_eq!(error.code(), Code::ConfigMinBoardUnreadable, "{json}");
        let message = error.to_string();
        assert!(
            message.contains("`min_board` in `.board/board.json`") && message.contains(why),
            "{message}"
        );
        assert!(message.contains("reads still work"), "{message}");
        let hint = Code::ConfigMinBoardUnreadable.hint(&board_model::Fields::default());
        for step in [
            "install a newer Board",
            "edit the file by hand",
            r#"such as {"version": "0.4.0"}"#,
            "keep the `board_id` it holds",
            "commit the file with git",
        ] {
            assert!(message.contains(step), "{step}: {message}");
            assert!(hint.contains(step), "{step}: {hint}");
        }
        // The twin: the same put once the file was edited as the steps say.
        scenario.write(
            ".board/board.json",
            Item::File(r#"{"$type": "board/config/v1", "min_board": {"version": "0.4.0"}}"#),
        );
        let repaired = br#"{"$type": "board/config/v1", "min_board": {"version": "0.5.0"}}"#;
        running(&scenario, "9.9.9")
            .put(&path, Expect::Any, repaired)
            .unwrap();
    }
}

#[test]
fn the_refusal_names_what_the_board_needs_and_what_is_running() {
    let message = refusal(r#"{"version": "1.2.0"}"#, "1.1.0");
    assert!(
        message.starts_with("this board needs a Board with version 1.2.0 or newer to write it, and this is Board 1.1.0; reads still work"),
        "{message}"
    );
}

fn refusal(min_board: &str, version: &str) -> String {
    let scenario = gated(Some(min_board));
    let path = "/tasks/a".parse().unwrap();
    running(&scenario, version)
        .put(&path, Expect::Any, b"{}")
        .unwrap_err()
        .to_string()
}

#[test]
fn the_refusal_prints_the_commit_of_the_running_build() {
    let message = refusal(r#"{"version": "0.4.0"}"#, "0.0.0+45aafa9");
    assert!(message.contains("this is Board 0.0.0+45aafa9"), "{message}");
}

#[test]
fn the_refusal_names_the_step_that_installs_a_release() {
    let message = refusal(r#"{"version": "1.2.0"}"#, "1.1.0");
    assert!(
        message.contains(
            "install a release of version 1.2.0 or newer (README.md, \"Installing a release\")"
        ),
        "{message}"
    );
    assert!(
        message.contains("`brew upgrade crumbkit/tap/board && board skills install`"),
        "the refusal names the step that installs it: {message}"
    );
}

/// A board in a repository of its own that sets `min_board`, committed and
/// tracked, and a test board that mounts it at `/vendor`. The test board
/// itself sets no `min_board`.
fn nested(min_board: &str) -> (Scenario, Scenario) {
    let library = Scenario::new();
    let config = format!(r#"{{"$type": "board/config/v1", "min_board": {min_board}}}"#);
    let files = [
        (".board/board.json", config.as_str()),
        (
            ".board/types/lr/task/v1.schema.json",
            crate::tests::TASK_SCHEMA,
        ),
        (
            ".board/types/lr/project/v1.schema.json",
            crate::tests::PROJECT_SCHEMA,
        ),
        ("projects/p.json", r#"{"$type": "lr/project/v1"}"#),
    ];
    for (at, text) in files {
        library.write(at, Item::File(text));
    }
    let commit = library.commit(&files);
    library.track(commit).identified();
    let root = board();
    root.write(
        "vendor.json",
        Item::File(&board_scenario::seed::mount_of(&library.path(), commit)),
    );
    root.identified();
    (root, library)
}

fn put_through(root: &Scenario, version: &str) -> Result<(), crate::PutError> {
    let record = task(r#", "project": "/projects/p""#);
    running(root, version)
        .put(
            &"/vendor/tasks/a".parse().unwrap(),
            Expect::Any,
            record.as_bytes(),
        )
        .map(|_| ())
}

#[test]
fn a_put_through_a_mount_obeys_the_min_board_of_the_mounted_board() {
    let (root, library) = nested(r#"{"version": "1.2.0"}"#);
    let head = library.head().unwrap().id;
    let error = put_through(&root, "1.1.0").unwrap_err();
    assert_eq!(error.code(), Code::ConfigBoardTooOld);
    assert!(
        error.to_string().contains("version 1.2.0 or newer"),
        "{error}"
    );
    assert_eq!(library.head().unwrap().id, head, "the mounted board moved");
    assert!(put_through(&root, "1.2.0").is_ok());
    assert_ne!(library.head().unwrap().id, head);
}

#[test]
fn a_put_through_a_mount_whose_min_board_cannot_be_read_is_refused_for_that_field() {
    let (root, library) = nested(r#"{"since": "1.0.0"}"#);
    let head = library.head().unwrap().id;
    let error = put_through(&root, "9.9.9").unwrap_err();
    assert_eq!(error.code(), Code::ConfigMinBoardUnreadable);
    assert_eq!(library.head().unwrap().id, head);
}

#[test]
fn the_min_board_of_the_root_board_also_refuses_a_write_through_its_mounts() {
    let (root, library) = nested(r#"{"version": "0.0.0"}"#);
    let config = r#"{"$type": "board/config/v1", "min_board": {"version": "1.2.0"}}"#;
    root.write(".board/board.json", Item::File(config));
    root.identified();
    let head = library.head().unwrap().id;
    let error = put_through(&root, "1.1.0").unwrap_err();
    assert_eq!(error.code(), Code::ConfigBoardTooOld);
    assert_eq!(library.head().unwrap().id, head);
}

#[test]
fn a_put_through_a_mount_whose_config_is_invalid_is_refused_as_invalid() {
    let (root, library) = nested(r#"{"version": "0.0.0"}"#);
    let broken = r#"{"$type": "board/config/v1", "commit_on_put": 1}"#;
    library.write(".board/board.json", Item::File(broken));
    let error = put_through(&root, "0.0.0").unwrap_err();
    assert_eq!(error.code(), Code::ConfigInvalid, "{error}");
}

#[test]
fn a_put_through_a_mount_whose_config_has_unknown_fields_succeeds_and_honors_min_board() {
    let (root, library) = nested(r#"{"version": "0.0.0"}"#);
    let future =
        r#"{"$type": "board/config/v1", "min_board": {"version": "1.2.0"}, "future_option": true}"#;
    library.write(".board/board.json", Item::File(future));
    let refused = put_through(&root, "1.1.0").unwrap_err();
    assert_eq!(refused.code(), Code::ConfigBoardTooOld, "{refused}");
    put_through(&root, "1.2.0").unwrap();
}

/// A board id, as `.board/board.json` holds one.
const BOARD_ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";

#[test]
fn a_min_board_that_holds_a_board_id_beside_a_version_gates_by_the_version_and_names_the_id() {
    let scenario = gated(Some(&format!(
        r#"{{"version": "1.2.0", "board_id": "{BOARD_ID}"}}"#
    )));
    assert_eq!(put_as(&scenario, "1.1.0"), REFUSED);
    assert_eq!(put_as(&scenario, "1.2.0"), Ok(()));
    let board = open(&scenario);
    assert_eq!(
        board.config().board_id().map(ToString::to_string),
        Some(BOARD_ID.to_owned())
    );
}

#[test]
fn a_min_board_that_holds_only_a_board_id_admits_every_build_and_names_the_id() {
    let scenario = gated(Some(&format!(r#"{{"board_id": "{BOARD_ID}"}}"#)));
    assert_eq!(put_as(&scenario, "0.0.0"), Ok(()));
    assert_eq!(
        open(&scenario).config().board_id().map(ToString::to_string),
        Some(BOARD_ID.to_owned())
    );
    let scenario = gated(Some(r#"{"version": "1.0.0"}"#));
    assert_eq!(open(&scenario).config().board_id(), None);
}

#[test]
fn a_key_a_newer_board_adds_beside_the_board_id_refuses_writes_and_still_reads() {
    let scenario = gated(Some(&format!(
        r#"{{"version": "1.0.0", "board_id": "{BOARD_ID}", "owner": "x"}}"#
    )));
    assert_eq!(
        put_as(&scenario, "9.9.9"),
        Err(Code::ConfigMinBoardUnreadable)
    );
    let board = open(&scenario);
    assert!(board.get(&"/projects/p".parse().unwrap()).is_ok());
}

#[test]
fn a_malformed_board_id_refuses_writes_and_still_reads_and_a_canonical_one_writes() {
    for malformed in [r#""team""#, "3", r#""01H8XGJWBWBKPHMQ0AQFJ1KZY6""#] {
        let scenario = gated(Some(&format!(
            r#"{{"version": "1.0.0", "board_id": {malformed}}}"#
        )));
        assert_eq!(
            put_as(&scenario, "9.9.9"),
            Err(Code::ConfigMinBoardUnreadable),
            "{malformed}"
        );
        let board = open(&scenario);
        assert!(
            board.get(&"/projects/p".parse().unwrap()).is_ok(),
            "{malformed}"
        );
        assert_eq!(board.config().board_id(), None);
        let path = "/tasks/a".parse().unwrap();
        let refused = running(&scenario, "9.9.9")
            .put(&path, Expect::Any, task("").as_bytes())
            .unwrap_err();
        let message = refused.to_string();
        assert!(message.contains("board_id"), "{message}");
        // Both the message and the hint name the restore of the earlier file.
        let hint = Code::ConfigMinBoardUnreadable.hint(&board_model::Fields::default());
        for text in [&message, &hint] {
            assert!(text.contains("board log /.board/board"), "{text}");
            assert!(
                text.contains("git checkout <commit> -- .board/board.json"),
                "{text}"
            );
        }
    }
    let scenario = gated(Some(&format!(
        r#"{{"version": "1.0.0", "board_id": "{BOARD_ID}"}}"#
    )));
    assert_eq!(put_as(&scenario, "9.9.9"), Ok(()));
}
