//! `board upgrade check` and `board upgrade apply` from the command line.

use std::ffi::OsString;
use std::path::Path;

use board_model::BINARY_NAME;
use board_ops::Applying;
use board_scenario::{Item, Scenario};

use super::{board, board_environment, context_in, json, text};
use crate::config::Context;
use crate::report::Output;
use crate::run::run;
use crate::timing::Ran;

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

/// The test board, set not to commit, already upgraded to 0.1.11, so apply
/// runs no step of 0.1.8 or 0.1.11, whose plugins the test leaves out.
fn uncommitted() -> Scenario {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "commit_on_put": false, "min_board": "0.1.11"}"#,
        ),
    );
    scenario
}

#[test]
fn check_prints_the_machine_the_newest_release_and_each_recent_note_and_writes_nothing() {
    let scenario = uncommitted();
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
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
fn the_0_1_8_release_row_enables_its_plugins_and_runs_its_migration_on_a_board_with_no_min_board() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(r#"{"$type": "board/config/v1", "commit_on_put": false}"#),
    );
    let mut opened = board_ops::Board::open(scenario.workdir(), None).unwrap();
    opened.build_in(board_plugins::BUILT_IN.0);
    opened.running("0.1.10", None);
    let plugins = board_ops::Plugins::default();
    let applied = opened
        .upgrade_apply(&Applying {
            plugins: &plugins,
            cache: None,
            commands: &[],
            machine: Some("studio".to_owned()),
            today: jiff::Zoned::now().date(),
            rows: board_ops::RELEASE_ROWS,
            newest: None,
        })
        .unwrap();
    assert_eq!(applied.refused, Vec::<String>::new());
    assert_eq!(applied.enabled, ["changes", "github", "rules"]);
    assert_eq!(applied.migrated, ["github.migrate"]);
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    let config = std::fs::read_to_string(scenario.workdir().join(".board/board.json")).unwrap();
    let config: serde_json::Value = serde_json::from_str(&config).unwrap();
    assert_eq!(config["min_board"]["version"], "0.1.10");
    let id = config["min_board"]["board_id"].as_str().unwrap();
    assert!(id.parse::<board_model::BoardId>().is_ok(), "{config}");
    for plugin in ["rules", "changes", "github"] {
        let listed = config["plugins"].as_array().unwrap();
        assert!(listed.contains(&serde_json::json!(plugin)), "{config}");
    }
}

#[test]
fn the_0_1_11_release_row_enables_the_built_in_workflow_plugin_on_a_board_at_0_1_10() {
    let scenario = board();
    scenario.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "commit_on_put": false, "min_board": "0.1.10"}"#,
        ),
    );
    let mut opened = board_ops::Board::open(scenario.workdir(), None).unwrap();
    opened.build_in(board_plugins::BUILT_IN.0);
    opened.running("0.1.11", None);
    let plugins = board_ops::Plugins::default();
    let applied = opened
        .upgrade_apply(&Applying {
            plugins: &plugins,
            cache: None,
            commands: &[],
            machine: Some("studio".to_owned()),
            today: jiff::Zoned::now().date(),
            rows: board_ops::RELEASE_ROWS,
            newest: None,
        })
        .unwrap();
    assert_eq!(applied.refused, Vec::<String>::new());
    assert_eq!(applied.enabled, ["workflow"]);
    assert_eq!(applied.raised.as_deref(), Some("0.1.11"));
    let config = std::fs::read_to_string(scenario.workdir().join(".board/board.json")).unwrap();
    let config: serde_json::Value = serde_json::from_str(&config).unwrap();
    assert_eq!(
        config["plugins"],
        serde_json::json!(["workflow"]),
        "{config}"
    );
}

/// Runs `board` on the machine `studio`, with the cache in `cache` and the
/// home directory `home`.
fn at_home(home: &Path, cache: &Scenario, directory: &Path, arguments: &[&str]) -> Output {
    let context = Context {
        home: Some(home.to_path_buf()),
        cache: Some(cache.workdir().to_path_buf()),
        environment: board_plugin::Environment {
            path: Some("/usr/bin:/bin".into()),
            inherited: [(OsString::from("BOARD_MACHINE"), OsString::from("studio"))]
                .into_iter()
                .collect(),
            ..board_plugin::Environment::default()
        },
        ..context_in(directory)
    };
    let arguments = std::iter::once(BINARY_NAME)
        .chain(arguments.iter().copied())
        .map(OsString::from);
    run(arguments, &context, &mut &b""[..], &mut Ran::default())
}

/// The commands of the steps `upgrade check --json` printed.
fn step_commands(output: &Output) -> Vec<String> {
    let report = json(output);
    (report["data"]["steps"].as_array().unwrap().iter())
        .map(|step| step["command"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn after_an_install_that_stopped_before_the_skills_check_names_the_skills_step() {
    let scenario = uncommitted();
    let cache = cached("0.1.9");
    let home = Scenario::new();
    let skill = crate::skills::SKILLS[0].name;
    // Crash point 1: the binary is new and a Board skill folder is old.
    let marker = format!("board 0.1.8 {skill}\n");
    home.write(
        &format!(".claude/skills/{skill}/.board-skill"),
        Item::File(&marker),
    )
    .write(
        &format!(".claude/skills/{skill}/SKILL.md"),
        Item::File("an older skill\n"),
    );
    let run = |arguments: &[&str]| at_home(home.workdir(), &cache, scenario.workdir(), arguments);
    let checked = run(&["upgrade", "check", "--json"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stderr));
    assert!(
        step_commands(&checked).contains(&"board skills install".to_owned()),
        "{}",
        text(&checked.stdout)
    );
    // With no folder that is not Board's, there is nothing for the person.
    assert_eq!(json(&checked)["data"]["notices"], serde_json::json!([]));
    let installed = run(&["skills", "install"]);
    assert_eq!(installed.code, 0, "{}", text(&installed.stderr));
    let checked = run(&["upgrade", "check", "--json"]);
    assert!(
        !step_commands(&checked).contains(&"board skills install".to_owned()),
        "{}",
        text(&checked.stdout)
    );
}

#[test]
fn with_a_folder_that_is_not_boards_at_a_skills_name_check_names_no_install_step_and_tells_the_person_the_folder()
 {
    let scenario = uncommitted();
    let cache = cached("0.1.9");
    let home = Scenario::new();
    let stale = crate::skills::SKILLS[0].name;
    let foreign = crate::skills::SKILLS[1].name;
    home.write(
        &format!(".claude/skills/{stale}/.board-skill"),
        Item::File(&format!("board 0.1.8 {stale}\n")),
    )
    .write(
        &format!(".claude/skills/{stale}/SKILL.md"),
        Item::File("an older skill\n"),
    )
    .write(
        &format!(".claude/skills/{foreign}/SKILL.md"),
        Item::File("someone else's skill\n"),
    );
    let run = |arguments: &[&str]| at_home(home.workdir(), &cache, scenario.workdir(), arguments);
    let checked = run(&["upgrade", "check", "--json"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stderr));
    // No step an agent runs at session start moves the person's folder.
    let commands = step_commands(&checked);
    assert!(
        (commands.iter()).all(|command| !command.starts_with("board skills install")),
        "{commands:?}"
    );
    let report = json(&checked);
    let notices = report["data"]["notices"].as_array().unwrap();
    assert_eq!(notices.len(), 1, "{notices:?}");
    let notice = notices[0].as_str().unwrap();
    assert!(
        notice.contains(foreign) && notice.contains(stale),
        "{notice}"
    );
    assert!(!notice.contains('`'), "a notice names no command: {notice}");
    assert!(text(&run(&["upgrade", "check"]).stdout).contains(notice));
}

#[test]
fn check_names_no_skills_step_for_a_home_with_no_board_skills() {
    let scenario = uncommitted();
    let cache = cached("0.1.9");
    let home = Scenario::new();
    let checked = at_home(
        home.workdir(),
        &cache,
        scenario.workdir(),
        &["upgrade", "check", "--json"],
    );
    assert_eq!(checked.code, 0, "{}", text(&checked.stderr));
    assert!(
        !step_commands(&checked).contains(&"board skills install".to_owned()),
        "{}",
        text(&checked.stdout)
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

#[test]
fn apply_dates_its_note_by_the_utc_day_whatever_the_machines_time_zone() {
    let scenario = uncommitted();
    let cache = cached("0.1.9");
    let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::UTC);
    // Before 12:00 UTC the day 12 hours west of UTC is the day before;
    // from 10:00 UTC the day 14 hours east is the day after. So the local
    // day this offset gives always differs from the UTC day.
    let offset = if now.hour() < 12 { -12 } else { 14 } * 3600;
    let environment = board_plugin::Environment {
        path: Some("/usr/bin:/bin".into()),
        inherited: [(OsString::from("BOARD_MACHINE"), OsString::from("studio"))]
            .into_iter()
            .collect(),
        utc_offset: offset,
        ..board_plugin::Environment::default()
    };
    let arguments = ["upgrade", "apply", "--json"];
    let directory = scenario.workdir();
    let applied = board_environment(
        directory,
        Some(cache.workdir()),
        None,
        environment,
        &arguments,
        b"",
    );
    assert_eq!(applied.code, 0, "{}", text(&applied.stderr));
    let report = json(&applied);
    let note = report["data"]["note"].as_str().unwrap().to_owned();
    let utc_day = format!("/notes/{}-board-", now.date());
    assert!(note.starts_with(&utc_day), "{note} for offset {offset}");
}

/// A fresh board's `min_board` holds only its id, which check prints as
/// the board's id and no floor, in text and in JSON.
#[test]
fn check_on_a_fresh_board_names_its_id_and_no_floor() {
    let scenario = Scenario::new();
    let cache = cached("0.1.9");
    let run = |arguments: &[&str]| on("studio", &cache, scenario.workdir(), arguments);
    let made = run(&["init"]);
    assert_eq!(made.code, 0, "{}", text(&made.stderr));
    let config = std::fs::read_to_string(scenario.workdir().join(".board/board.json")).unwrap();
    let config: serde_json::Value = serde_json::from_str(&config).unwrap();
    let id = config["min_board"]["board_id"].as_str().unwrap().to_owned();
    let expected = format!("no version or build date; board id {id}");
    let checked = run(&["upgrade", "check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stderr));
    let printed = text(&checked.stdout);
    assert!(
        printed.contains(&format!("min_board: {expected}\n")),
        "{printed}"
    );
    let report = json(&run(&["upgrade", "check", "--json"]));
    assert_eq!(report["data"]["min_board"], expected.as_str());
}

/// Apply that raised `min_board` but drew no id says so in a note, and one
/// that drew it prints no such note.
#[test]
fn apply_that_left_the_board_with_no_id_says_so_and_one_that_drew_it_does_not() {
    let printer = || crate::render::Printer::of(false, usize::MAX, &["upgrade", "apply"]);
    let applied = |no_board_id| board_ops::Applied {
        machine: "mini".to_owned(),
        raised: Some("0.1.10".to_owned()),
        no_board_id,
        ..board_ops::Applied::default()
    };
    let without = crate::run::upgrade::apply(printer(), &applied(true));
    assert!(
        text(&without.stderr).contains("board id show --apply"),
        "{}",
        text(&without.stderr)
    );
    let drawn = crate::run::upgrade::apply(printer(), &applied(false));
    assert!(!text(&drawn.stderr).contains("board id show --apply"));
}
