//! A board's `min_board` makes this build refuse to write it, and not to
//! read it (docs/architecture/writes/minimum.md). The binary is a source
//! build numbered 0.0.0, so a board that asks for 1.0.0 is newer than it.
#![cfg(test)]
#![cfg_attr(test, allow(clippy::disallowed_methods, reason = "BASE-5: test code"))]

use std::io::Write;
use std::process::{Command, Output, Stdio};

use board_scenario::{Item, Scenario};

/// Runs `board` in `scenario`'s board with `args`, giving it `input` on
/// stdin when there is some and a closed stdin otherwise, so that no write
/// races a child that never reads.
fn run_with(
    scenario: &Scenario,
    home: &std::path::Path,
    args: &[&str],
    input: Option<&[u8]>,
) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_board"))
        .args(args)
        .current_dir(scenario.workdir())
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home)
        .env("XDG_CACHE_HOME", home)
        .env("XDG_STATE_HOME", home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(input) = input {
        child.stdin.take().unwrap().write_all(input).unwrap();
    }
    child.wait_with_output().unwrap()
}

/// A command that reads no stdin.
fn run(scenario: &Scenario, home: &std::path::Path, args: &[&str]) -> Output {
    run_with(scenario, home, args, None)
}

/// A put, which reads its record from stdin.
fn put(scenario: &Scenario, home: &std::path::Path) -> Output {
    run_with(
        scenario,
        home,
        &["put", "/note", "--json"],
        Some(br#"{"$type": "lr/note/v1"}"#),
    )
}

fn board(min_board: &str) -> Scenario {
    let scenario = Scenario::board();
    scenario.write(
        ".board/board.json",
        Item::File(&format!(
            r#"{{"$type": "board/config/v1", "min_board": {min_board}}}"#
        )),
    );
    scenario.write(
        ".board/types/lr/note/v1.schema.json",
        Item::File(r#"{"type": "object"}"#),
    );
    scenario.identified();
    scenario
}

#[test]
fn a_build_older_than_min_board_is_refused_a_put_and_a_sync_but_reads() {
    let home = tempfile::tempdir().unwrap();
    let old = board(r#"{"version": "1.0.0"}"#);
    let put = put(&old, home.path());
    assert_eq!(put.status.code(), Some(1));
    let error: serde_json::Value = serde_json::from_slice(&put.stdout).unwrap();
    assert_eq!(error["code"], "board::config::board_too_old");
    assert!(!old.workdir().join("note.json").exists());

    let sync = run(&old, home.path(), &["sync", "--json"]);
    let error: serde_json::Value = serde_json::from_slice(&sync.stdout).unwrap();
    assert_eq!(error["code"], "board::config::board_too_old");

    assert!(run(&old, home.path(), &["check"]).status.success());
}

#[test]
fn a_build_at_min_board_is_admitted_a_put() {
    let home = tempfile::tempdir().unwrap();
    let admitted = board(r#"{"version": "0.0.0"}"#);
    let put = put(&admitted, home.path());
    assert_eq!(put.status.code(), Some(0), "{put:?}");
    assert!(admitted.workdir().join("note.json").exists());
}

#[test]
fn a_min_board_this_build_cannot_read_still_reads_and_refuses_a_write_naming_the_field() {
    for floor in [r#"{"version": "1.0.0", "commit": "abc"}"#, r#""0.0.0""#] {
        refused_naming_the_field(floor);
    }
}

fn refused_naming_the_field(floor: &str) {
    let home = tempfile::tempdir().unwrap();
    let future = board(floor);
    assert!(run(&future, home.path(), &["check"]).status.success());
    let put = put(&future, home.path());
    assert_eq!(put.status.code(), Some(1));
    let error: serde_json::Value = serde_json::from_slice(&put.stdout).unwrap();
    assert_eq!(
        error["code"], "board::config::min_board_unreadable",
        "{error}"
    );
    assert!(
        error["message"].as_str().unwrap().contains("`min_board`"),
        "{error}"
    );
}

#[test]
fn unknown_top_level_config_fields_open_and_warn_on_stderr_while_min_board_and_check_stay_strict() {
    let home = tempfile::tempdir().unwrap();
    let scenario = Scenario::board();
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "min_board": {"version": "1.0.0"}, "future_key": ["v"]}"#,
        ),
    );
    scenario.write("notes/a.md", Item::File("# readable\n"));
    scenario.identified();

    let got = run(&scenario, home.path(), &["get", "--json", "/notes/a.md"]);
    assert!(got.status.success(), "{got:?}");
    let body: serde_json::Value = serde_json::from_slice(&got.stdout).unwrap();
    assert_eq!(body["schema"], "board/get-report/v2");
    assert_eq!(body["data"][0]["location"]["display"], "/notes/a.md");
    assert_eq!(body["data"][0]["text"], "# readable\n");
    let stderr = String::from_utf8(got.stderr).unwrap();
    assert_eq!(
        stderr,
        "warning: .board/board.json contains unknown field(s) ignored by this version of Board: future_key (upgrade Board to use them)\n"
    );

    let checked = run(&scenario, home.path(), &["check", "--json"]);
    assert_eq!(checked.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert!(
        report["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == ".board/board.json"
                && entry["code"] == "board::config::invalid"),
        "{report}"
    );

    let put = put(&scenario, home.path());
    assert_eq!(put.status.code(), Some(1));
    let error: serde_json::Value = serde_json::from_slice(&put.stdout).unwrap();
    assert_eq!(error["code"], "board::config::board_too_old");
}
