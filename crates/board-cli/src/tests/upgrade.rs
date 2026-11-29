//! `board upgrade check` and `board upgrade apply` from the command line.

use std::ffi::OsString;
use std::path::Path;

use board_scenario::{Item, Scenario};

use super::{board, board_environment, json, text};
use crate::report::Output;

/// A cache directory whose release file names `release`, checked just now,
/// so no run asks the network.
fn cached(release: &str) -> Scenario {
    let checked = jiff::Timestamp::now().to_string();
    let body = serde_json::json!({"release": release, "checked": checked}).to_string();
    let cache = Scenario::new();
    cache.write("board/release.json", Item::File(&body));
    cache
}

/// Runs `board` on the machine `machine`, with the cache in `cache`.
fn on(machine: &str, cache: &Scenario, directory: &Path, arguments: &[&str]) -> Output {
    let environment = board_plugin::Environment {
        path: Some("/usr/bin:/bin".into()),
        inherited: [(OsString::from("BOARD_MACHINE"), OsString::from(machine))]
            .into_iter()
            .collect(),
        ..board_plugin::Environment::default()
    };
    let cache = Some(cache.workdir());
    board_environment(directory, cache, None, environment, arguments, b"")
}

/// The test board, set not to commit, already upgraded to 0.1.8, so apply
/// runs no step of that release, whose plugins the test leaves out.
fn uncommitted() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false, "min_board": "0.1.8"}"#),
    );
    scenario
}

#[test]
fn check_prints_the_machine_the_newest_release_and_each_recent_note_and_writes_nothing() {
    let scenario = uncommitted();
    let today = jiff::Zoned::now().date();
    let note = format!("notes/{today}-board-0.1.9-on-mini.md");
    scenario.write(&note, Item::File("# Board 0.1.9 is installed on mini\n"));
    let cache = cached("0.1.9");
    let run = |arguments: &[&str]| on("studio", &cache, scenario.workdir(), arguments);
    let checked = run(&["upgrade", "check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stderr));
    let printed = text(&checked.stdout);
    assert!(printed.contains("runs on studio"), "{printed}");
    assert!(printed.contains("the newest release is 0.1.9"), "{printed}");
    assert!(
        printed.contains("# Board 0.1.9 is installed on mini"),
        "{printed}"
    );
    let report = json(&run(&["upgrade", "check", "--json"]));
    assert_eq!(report["schema"], "board/upgrade-check-report/v1");
    assert_eq!(report["data"]["machine"], "studio");
    assert_eq!(report["data"]["newest"]["version"], "0.1.9");
    assert_eq!(report["data"]["notes"][0]["path"], format!("/{note}"));
    assert_eq!(
        scenario.workdir().join("notes").read_dir().unwrap().count(),
        1
    );
}

#[test]
fn apply_writes_this_machines_note_and_a_rerun_writes_nothing() {
    let scenario = uncommitted();
    let cache = cached("0.1.9");
    let run = |arguments: &[&str]| on("studio", &cache, scenario.workdir(), arguments);
    let applied = run(&["upgrade", "apply", "--json"]);
    assert_eq!(applied.code, 0, "{}", text(&applied.stderr));
    let report = json(&applied);
    assert_eq!(report["schema"], "board/upgrade-apply-report/v1");
    let note = report["data"]["note"].as_str().unwrap().to_owned();
    assert!(
        note.starts_with("/notes/") && note.ends_with("-on-studio.md"),
        "{note}"
    );
    let written = std::fs::read_to_string(scenario.workdir().join(&note[1..])).unwrap();
    assert!(written.contains("is installed on studio"), "{written}");
    let again = json(&run(&["upgrade", "apply", "--json"]));
    assert_eq!(again["data"]["note"], serde_json::Value::Null);
    assert_eq!(
        scenario.workdir().join("notes").read_dir().unwrap().count(),
        1
    );
}

#[test]
fn apply_names_its_note_after_the_machine_board_machine_names() {
    let scenario = uncommitted();
    let cache = cached("0.1.9");
    for machine in ["mini", "studio"] {
        let applied = on(machine, &cache, scenario.workdir(), &["upgrade", "apply"]);
        assert_eq!(applied.code, 0, "{}", text(&applied.stderr));
        let printed = text(&applied.stdout);
        assert!(printed.contains(&format!("-on-{machine}.md")), "{printed}");
    }
}
