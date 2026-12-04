//! Finding the newest release, checking what a machine and a board need,
//! and applying the board-side steps behind the notes every machine leaves.

use std::cell::Cell;
use std::path::PathBuf;

use board_scenario::{Item, Scenario};
use jiff::civil::date;

use super::notes::parse_note_name;
use super::*;
use crate::tests::open;

const TODAY: Date = date(2026, 11, 29);

fn at(text: &str) -> jiff::Timestamp {
    text.parse().unwrap()
}

/// An ask that answers `tags` and counts how often it was asked.
fn asking<'a>(
    tags: &[&str],
    asked: &'a Cell<u32>,
) -> impl Fn() -> Result<Vec<String>, String> + 'a {
    let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
    move || {
        asked.set(asked.get() + 1);
        Ok(tags.clone())
    }
}

fn offline() -> Result<Vec<String>, String> {
    Err("could not resolve host: github.com".to_owned())
}

#[test]
fn the_newest_release_is_the_greatest_release_tag_and_a_fresh_cache_answers_without_asking() {
    let cache = tempfile::tempdir().unwrap();
    let asked = Cell::new(0);
    let ask = asking(
        &["v0.1.8", "v0.1.10", "v0.1.9", "v0.2.0-rc1", "latest"],
        &asked,
    );
    let now = at("2026-11-29T10:00:00Z");
    let found = newest_release(Some(cache.path()), now, &ask).unwrap();
    assert_eq!(found.version, "0.1.10");
    assert!(!found.cached);
    let later = at("2026-11-30T09:59:00Z");
    let again = newest_release(Some(cache.path()), later, &ask).unwrap();
    assert_eq!((again.version.as_str(), again.cached), ("0.1.10", true));
    assert_eq!(asked.get(), 1, "a cache under 24 hours old answers");
    let next_day = at("2026-11-30T10:01:00Z");
    newest_release(Some(cache.path()), next_day, &ask).unwrap();
    assert_eq!(asked.get(), 2, "a cache 24 hours old is asked again");
}

#[test]
fn offline_a_cache_under_seven_days_answers_and_an_older_one_is_unreachable() {
    let cache = tempfile::tempdir().unwrap();
    let asked = Cell::new(0);
    let now = at("2026-11-20T10:00:00Z");
    newest_release(Some(cache.path()), now, &asking(&["v0.1.9"], &asked)).unwrap();
    let six_days = at("2026-11-26T10:00:00Z");
    let kept = newest_release(Some(cache.path()), six_days, &offline).unwrap();
    assert_eq!((kept.version.as_str(), kept.cached), ("0.1.9", true));
    let eight_days = at("2026-11-28T10:00:00Z");
    let refused = newest_release(Some(cache.path()), eight_days, &offline).unwrap_err();
    assert_eq!(refused.code(), Code::UpgradeReleaseUnreachable);
    assert!(refused.to_string().contains("github.com"), "{refused}");
    let none = newest_release(None, now, &offline).unwrap_err();
    assert_eq!(none.code(), Code::UpgradeReleaseUnreachable);
}

const MANIFEST: &str = r#"{"$type": "board/plugin-manifest/v1", "name": "notes", "version": "1.0.0",
  "description": "Notes.", "run": ["./run"], "types": ["notes/note/v1"]}"#;

const SHIPPED: &str = r#"{"type": "object", "required": ["title"]}"#;

const SCHEMA_AT: &str = ".board/types/notes/note/v1.schema.json";

/// A board that enables notes and holds an older copy of its schema, with
/// `min_board` set to `min_board`, and a plugins directory holding notes.
fn behind(min_board: &str) -> (Scenario, Scenario, PathBuf) {
    let board = Scenario::new();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["notes"], "min_board": {min_board}}}"#
    );
    board
        .write(".board/board.json", Item::File(&config))
        .write(SCHEMA_AT, Item::File(r#"{"type": "object"}"#));
    let data = Scenario::new();
    data.write("plugins/notes/plugin.json", Item::File(MANIFEST))
        .write(
            "plugins/notes/types/notes/note/v1.schema.json",
            Item::File(SHIPPED),
        );
    let plugins = data.workdir().join("plugins");
    (board, data, plugins)
}

fn running(board: &Scenario, version: &str) -> Board {
    let mut opened = open(board);
    opened.running(version, None);
    opened
}

fn apply(board: &Board, plugins: &Path, machine: &str) -> Result<Applied, UpgradeError> {
    apply_rows(board, plugins, machine, RELEASE_ROWS)
}

/// Applies with the release rows `rows` in place of Board's own.
fn apply_rows(
    board: &Board,
    plugins: &Path,
    machine: &str,
    rows: &[ReleaseRow],
) -> Result<Applied, UpgradeError> {
    apply_knowing(board, plugins, machine, rows, None)
}

/// Applies with the release rows `rows`, knowing `newest` as the newest
/// release check found.
fn apply_knowing(
    board: &Board,
    plugins: &Path,
    machine: &str,
    rows: &[ReleaseRow],
    newest: Option<Release>,
) -> Result<Applied, UpgradeError> {
    let plugins = Plugins {
        directory: Some(plugins),
        ..Plugins::default()
    };
    board.upgrade_apply(&Applying {
        plugins: &plugins,
        cache: None,
        commands: &[],
        machine: Some(machine.to_owned()),
        today: TODAY,
        rows,
        newest,
    })
}

/// The newest release `version`, as a check at 10:00 UTC today found it.
fn release_today(version: &str) -> Release {
    Release {
        version: version.to_owned(),
        checked: "2026-11-29T10:00:00Z".to_owned(),
        cached: false,
    }
}

/// The board of `behind`, where mini has left a note for 0.1.10, so a
/// 0.1.10 apply on laptop waits for no machine.
fn noted() -> (Scenario, Scenario, PathBuf) {
    let (board, data, plugins) = behind(r#""0.1.8""#);
    board.write(
        "notes/2026-11-28-board-0.1.10-on-mini.md",
        Item::File("# Board 0.1.10 is installed on mini\n"),
    );
    (board, data, plugins)
}

#[test]
fn once_apply_raises_min_board_an_older_board_reads_and_its_writes_name_the_install_step() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(floor(&board), "0.1.10");
    let older = running(&board, "0.1.9");
    assert!(
        older.get(&"/.board/board".parse().unwrap()).is_ok(),
        "reads still work"
    );
    let path: LogicalPath = "/tasks/a".parse().unwrap();
    let refused = older.put(&path, Expect::Any, b"{}").unwrap_err();
    assert_eq!(refused.code(), Code::ConfigBoardTooOld);
    let message = refused.to_string();
    assert!(message.contains(BREW_STEP), "{message}");
    assert!(
        Code::ConfigBoardTooOld
            .hint(&board_model::Fields::default())
            .contains("board upgrade check")
    );
}

#[test]
fn an_enable_that_fails_keeps_min_board_so_a_rerun_takes_the_release_row_again() {
    let (board, data, plugins) = noted();
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &["extra"],
        migrate: &[],
    }];
    let failed = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap_err();
    assert_eq!(failed.code(), Code::PluginNotInstalled, "{failed}");
    assert_eq!(floor(&board), "0.1.8", "min_board is raised last");
    let manifest = (MANIFEST.replace(r#""name": "notes""#, r#""name": "extra""#))
        .replace("notes/note/v1", "extra/thing/v1");
    data.write("plugins/extra/plugin.json", Item::File(&manifest))
        .write(
            "plugins/extra/types/extra/thing/v1.schema.json",
            Item::File(SHIPPED),
        );
    let applied = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows);
    let applied = applied.unwrap();
    assert!(applied.enabled.contains(&"extra".to_owned()), "{applied:?}");
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    assert_eq!(floor(&board), "0.1.10");
}

#[test]
fn an_apply_that_enables_a_renamed_plugin_writes_its_name_in_place_of_the_former_one_listed() {
    let (board, data, plugins) = noted();
    board.write(
        ".board/board.json",
        Item::File(
            r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["notes", "older"], "min_board": "0.1.8"}"#,
        ),
    );
    let manifest = (MANIFEST.replace(
        r#""name": "notes""#,
        r#""name": "extra", "former_names": ["older"]"#,
    ))
    .replace("notes/note/v1", "extra/thing/v1");
    data.write("plugins/extra/plugin.json", Item::File(&manifest))
        .write(
            "plugins/extra/types/extra/thing/v1.schema.json",
            Item::File(SHIPPED),
        );
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &["extra"],
        migrate: &[],
    }];
    let applied = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert!(applied.enabled.contains(&"extra".to_owned()), "{applied:?}");
    assert_eq!(
        config(&board)["plugins"],
        serde_json::json!(["notes", "extra"])
    );
}

#[test]
fn a_migration_that_fails_is_listed_keeps_min_board_and_runs_again_on_a_rerun() {
    let (board, _data, plugins) = noted();
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &[],
        migrate: &[("notes.migrate", r#"{"apply": true}"#)],
    }];
    let applied = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert_eq!(applied.migrated, ["notes.migrate"]);
    assert!(
        applied
            .refused
            .iter()
            .any(|line| line.starts_with("notes.migrate: ")),
        "{applied:?}"
    );
    assert_eq!(applied.raised, None);
    assert_eq!(floor(&board), "0.1.8");
    let note = applied.note.unwrap();
    assert!(read(&board, &note[1..]).contains("notes.migrate: "));
    let again = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert_eq!(again.migrated, ["notes.migrate"], "the rerun runs it again");
    assert_eq!(again.raised, None);
}

/// Whether `checked` names `board upgrade apply` as a step.
fn names_apply(checked: &UpgradeCheck) -> bool {
    (checked.steps.iter()).any(|step| step.command == "board upgrade apply")
}

#[test]
fn after_a_migration_refuses_check_names_apply_while_min_board_is_below_the_release() {
    let (board, _data, plugins) = noted();
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &[],
        migrate: &[("notes.migrate", r#"{"apply": true}"#)],
    }];
    let applied = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert_eq!(applied.raised, None);
    assert!(applied.note.is_some());
    // The note is written and the schemas are current, so only min_board
    // below the release says apply has more to do.
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.schemas, SchemaState::Current);
    let step = (checked.steps.iter()).find(|step| step.command == "board upgrade apply");
    let step = step.unwrap_or_else(|| panic!("{:?}", checked.steps));
    assert!(step.why.contains("min_board is 0.1.8"), "{}", step.why);
}

#[test]
fn once_apply_raises_min_board_to_the_release_check_names_no_apply_step() {
    let (board, _data, plugins) = noted();
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert!(!names_apply(&checked), "{:?}", checked.steps);
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test removes the note a crash would not have written"
)]
#[test]
fn a_rerun_after_min_board_was_raised_and_the_note_was_not_written_writes_only_the_note() {
    let (board, _data, plugins) = noted();
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    // Crash point 4: the process stopped after the raise, before the note.
    let note = applied.note.unwrap();
    std::fs::remove_file(board.workdir().join(&note[1..])).unwrap();
    let schema = read(&board, SCHEMA_AT);
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert!(names_apply(&checked), "{:?}", checked.steps);
    let again = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(again.note.as_deref(), Some(note.as_str()));
    assert_eq!(again.raised, None);
    assert_eq!(again.enabled, Vec::<String>::new());
    assert_eq!(again.migrated, Vec::<String>::new());
    assert_eq!(read(&board, SCHEMA_AT), schema);
    assert_eq!(floor(&board), "0.1.10");
}

#[test]
fn an_apply_that_refuses_below_0_1_10_leaves_the_schemas_it_enabled_unstamped() {
    let (board, _data, plugins) = noted();
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &[],
        migrate: &[("notes.migrate", r#"{"apply": true}"#)],
    }];
    let applied = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert_eq!(applied.enabled, ["notes"]);
    assert_eq!(applied.raised, None);
    // min_board is still 0.1.8, which admits Boards that refuse a stamp.
    let schema: Value = serde_json::from_str(&read(&board, SCHEMA_AT)).unwrap();
    assert_eq!(schema.get("x-board-release"), None, "{schema}");
}

#[test]
fn a_schema_a_newer_board_stamped_is_refused_in_the_list_and_keeps_min_board() {
    let (board, _data, plugins) = noted();
    board.write(
        SCHEMA_AT,
        Item::File(r#"{"type": "object", "x-board-release": "0.2.0"}"#),
    );
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &["notes"],
        migrate: &[],
    }];
    let applied = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert!(
        (applied.refused.iter()).any(|line| line.contains("board::plugin::schema_newer")),
        "{applied:?}"
    );
    assert_eq!(applied.raised, None);
    assert_eq!(floor(&board), "0.1.8");
    assert!(applied.note.is_some(), "the note is still written");
}

/// A plugins directory holding the notes plugin of a newer release, whose
/// schema adds `body`.
fn newer_plugins() -> (Scenario, PathBuf) {
    let data = Scenario::new();
    data.write("plugins/notes/plugin.json", Item::File(MANIFEST))
        .write(
            "plugins/notes/types/notes/note/v1.schema.json",
            Item::File(r#"{"type": "object", "required": ["title", "body"]}"#),
        );
    let plugins = data.workdir().join("plugins");
    (data, plugins)
}

/// The fields the stored notes schema requires.
fn required(board: &Scenario) -> Value {
    let schema: Value = serde_json::from_str(&read(board, SCHEMA_AT)).unwrap();
    schema["required"].clone()
}

#[test]
fn an_older_board_never_replaces_the_unstamped_schemas_a_newer_release_wrote_below_0_1_10() {
    let (board, _data, plugins) = noted();
    let (_newer, newer_plugins) = newer_plugins();
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &[],
        migrate: &[("notes.migrate", r#"{"apply": true}"#)],
    }];
    // studio runs 0.1.11; its migration refuses, so min_board stays 0.1.8
    // and the schemas it enables are unstamped.
    let newer = apply_rows(&running(&board, "0.1.11"), &newer_plugins, "studio", &rows);
    let newer = newer.unwrap();
    assert_eq!(newer.enabled, ["notes"]);
    assert_eq!(newer.raised, None);
    assert_eq!(required(&board), serde_json::json!(["title", "body"]));
    // laptop runs 0.1.10. Its check names the install step and no apply.
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.schemas, SchemaState::Newer);
    assert_eq!(checked.state, MachineState::Behind);
    assert!(!names_apply(&checked), "{:?}", checked.steps);
    let install = (checked.steps.iter()).find(|step| step.command == BREW_STEP);
    let install = install.unwrap_or_else(|| panic!("{:?}", checked.steps));
    assert!(install.why.contains("0.1.11"), "{}", install.why);
    // The way out after a rollback names the note that holds the guard.
    let note = "/notes/2026-11-29-board-0.1.11-on-studio.md";
    assert!(install.why.contains(note), "{}", install.why);
    // Its apply lists notes as refused, with the install step and the note,
    // runs no migration, and leaves the newer schema.
    let older = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert_eq!(older.enabled, Vec::<String>::new());
    assert_eq!(older.migrated, Vec::<String>::new());
    let line = (older.refused.iter()).find(|line| line.starts_with("plugin notes: "));
    let line = line.unwrap_or_else(|| panic!("{older:?}"));
    assert!(line.contains("0.1.11") && line.contains(note), "{line}");
    assert!(line.contains(BREW_STEP), "{line}");
    assert_eq!(required(&board), serde_json::json!(["title", "body"]));
    // studio's next apply finds its own schemas and replaces nothing.
    let again = apply_rows(&running(&board, "0.1.11"), &newer_plugins, "studio", &rows);
    assert_eq!(again.unwrap().enabled, Vec::<String>::new());
    let checked = check(&running(&board, "0.1.11"), &newer_plugins, "0.1.11");
    assert_eq!(checked.schemas, SchemaState::Current);
}

#[test]
fn a_note_for_an_older_release_leaves_apply_free_to_replace_older_schemas() {
    let (board, _data, plugins) = noted();
    board.write(
        "notes/2026-11-20-board-0.1.9-on-studio.md",
        Item::File("# Board 0.1.9 is installed on studio\n"),
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.schemas, SchemaState::Older);
    assert!(names_apply(&checked), "{:?}", checked.steps);
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.enabled, ["notes"]);
    assert_eq!(required(&board), serde_json::json!(["title"]));
}

/// Writes the note `name` naming the release and machine its name gives.
fn note(board: &Scenario, name: &str, text: &str) {
    board.write(&format!("notes/{name}"), Item::File(text));
}

#[test]
fn at_min_board_0_1_10_a_note_naming_a_newer_release_never_stops_apply() {
    let (board, _data, plugins) = behind(r#""0.1.10""#);
    // The review's probe: a far-future note, and a recent one as well.
    note(
        &board,
        "2025-01-01-board-9.0.0-on-ghost.md",
        "# Board 9.0.0 is installed on ghost\n",
    );
    note(
        &board,
        "2026-11-28-board-0.1.12-on-studio.md",
        "# Board 0.1.12 is installed on studio\n",
    );
    let checked = check(&running(&board, "0.1.11"), &plugins, "0.1.11");
    assert_eq!(checked.state, MachineState::Current);
    assert_eq!(checked.schemas, SchemaState::Older);
    assert!(names_apply(&checked), "{:?}", checked.steps);
    let applied = apply(&running(&board, "0.1.11"), &plugins, "laptop").unwrap();
    assert_eq!(applied.enabled, ["notes"]);
    assert_eq!(applied.refused, Vec::<String>::new());
    assert_eq!(applied.raised.as_deref(), Some("0.1.11"));
    assert_eq!(required(&board), serde_json::json!(["title"]));
}

#[test]
fn below_0_1_10_a_note_naming_a_release_above_the_newest_tag_from_before_the_check_is_ignored() {
    let (board, _data, plugins) = noted();
    note(
        &board,
        "2026-11-28-board-9.0.0-on-ghost.md",
        "# Board 9.0.0 is installed on ghost\n",
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.state, MachineState::Current);
    assert_eq!(checked.schemas, SchemaState::Older);
    let newest = Some(release_today("0.1.10"));
    let applied = apply_knowing(
        &running(&board, "0.1.10"),
        &plugins,
        "laptop",
        RELEASE_ROWS,
        newest,
    );
    assert_eq!(applied.unwrap().enabled, ["notes"]);
    assert_eq!(required(&board), serde_json::json!(["title"]));
}

#[test]
fn below_0_1_10_a_note_from_the_day_of_the_check_guards_though_it_is_above_the_newest_tag() {
    let (board, _data, plugins) = noted();
    // A release tagged after this machine's check reached studio today.
    note(
        &board,
        "2026-11-29-board-0.1.11-on-studio.md",
        "# Board 0.1.11 is installed on studio\n",
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.schemas, SchemaState::Newer);
    let newest = Some(release_today("0.1.10"));
    let applied = apply_knowing(
        &running(&board, "0.1.10"),
        &plugins,
        "laptop",
        RELEASE_ROWS,
        newest,
    );
    assert_eq!(applied.unwrap().enabled, Vec::<String>::new());
    assert_eq!(read(&board, SCHEMA_AT), r#"{"type": "object"}"#);
}

#[test]
fn below_0_1_10_a_note_older_than_ninety_days_naming_a_newer_release_is_ignored() {
    let (board, _data, plugins) = noted();
    note(
        &board,
        "2026-08-01-board-0.1.11-on-studio.md",
        "# Board 0.1.11 is installed on studio\n",
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.schemas, SchemaState::Older);
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.enabled, ["notes"]);
}

#[test]
fn below_0_1_10_a_note_dated_after_today_naming_a_newer_release_is_ignored() {
    let (board, _data, plugins) = noted();
    // The review's probe: a clock-skewed machine or a hand-written note.
    note(
        &board,
        "2099-01-01-board-9.0.0-on-ghost.md",
        "# Board 9.0.0 is installed on ghost\n",
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.schemas, SchemaState::Older);
    assert!(names_apply(&checked), "{:?}", checked.steps);
    let newest = Some(release_today("0.1.10"));
    let applied = apply_knowing(
        &running(&board, "0.1.10"),
        &plugins,
        "laptop",
        RELEASE_ROWS,
        newest,
    )
    .unwrap();
    assert_eq!(applied.enabled, ["notes"]);
    assert_eq!(applied.refused, Vec::<String>::new());
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    assert_eq!(required(&board), serde_json::json!(["title"]));
}

#[test]
fn below_0_1_10_a_note_dated_yesterday_naming_a_tagged_newer_release_guards_the_board() {
    let (board, _data, plugins) = noted();
    note(
        &board,
        "2026-11-28-board-0.1.11-on-studio.md",
        "# Board 0.1.11 is installed on studio\n",
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.11");
    assert_eq!(checked.schemas, SchemaState::Newer);
    let newest = Some(release_today("0.1.11"));
    let applied = apply_knowing(
        &running(&board, "0.1.10"),
        &plugins,
        "laptop",
        RELEASE_ROWS,
        newest,
    )
    .unwrap();
    assert_eq!(applied.enabled, Vec::<String>::new());
    assert_eq!(applied.raised, None);
    assert_eq!(read(&board, SCHEMA_AT), r#"{"type": "object"}"#);
}

#[test]
fn a_newer_note_guards_only_the_plugins_it_planned_to_enable() {
    let (board, _data, plugins) = noted();
    note(
        &board,
        "2026-11-28-board-0.1.11-on-studio.md",
        "# Board 0.1.11 is installed on studio\n\n- Plugins to enable: rules\n",
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.schemas, SchemaState::Older);
    assert!(names_apply(&checked), "{:?}", checked.steps);
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.enabled, ["notes"]);
    assert_eq!(required(&board), serde_json::json!(["title"]));
    // min_board stays below 0.1.10 while the note guards the board, so the
    // guard still holds for the schemas studio may have written.
    assert_eq!(applied.raised, None);
    assert_eq!(floor(&board), "0.1.8");
}

#[test]
fn while_a_newer_note_guards_the_board_apply_runs_no_migration_and_lists_each_as_refused() {
    let (board, _data, plugins) = noted();
    note(
        &board,
        "2026-11-28-board-0.1.11-on-studio.md",
        "# Board 0.1.11 is installed on studio\n\n- Plugins to enable: none\n",
    );
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &[],
        migrate: &[("notes.migrate", r#"{"apply": true}"#)],
    }];
    let applied = apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &rows).unwrap();
    assert_eq!(applied.migrated, Vec::<String>::new());
    let line = (applied.refused.iter()).find(|line| line.starts_with("notes.migrate: "));
    let line = line.unwrap_or_else(|| panic!("{applied:?}"));
    assert!(line.contains("0.1.11"), "{line}");
    assert_eq!(applied.raised, None);
}

#[test]
fn a_newer_apply_that_stops_after_an_enable_has_already_written_the_note_that_guards_it() {
    let (board, _data, plugins) = noted();
    let (newer, newer_plugins) = newer_plugins();
    let rows = [ReleaseRow {
        release: "0.1.9",
        enable: &["zzz"],
        migrate: &[],
    }];
    // studio runs 0.1.11. It enables notes and stops at zzz, which is not
    // installed, as a crash between two enables would stop it.
    let stopped = apply_rows(&running(&board, "0.1.11"), &newer_plugins, "studio", &rows);
    assert_eq!(stopped.unwrap_err().code(), Code::PluginNotInstalled);
    assert_eq!(required(&board), serde_json::json!(["title", "body"]));
    let name = "notes/2026-11-29-board-0.1.11-on-studio.md";
    assert!(
        read(&board, name).contains(PENDING),
        "{}",
        read(&board, name)
    );
    // laptop runs 0.1.10 and leaves the schema studio wrote.
    let older = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(older.enabled, Vec::<String>::new());
    assert_eq!(required(&board), serde_json::json!(["title", "body"]));
    // studio's rerun, once zzz is installed, finishes and rewrites its note.
    let manifest = (MANIFEST.replace(r#""name": "notes""#, r#""name": "zzz""#))
        .replace("notes/note/v1", "zzz/thing/v1");
    newer
        .write("plugins/zzz/plugin.json", Item::File(&manifest))
        .write(
            "plugins/zzz/types/zzz/thing/v1.schema.json",
            Item::File(SHIPPED),
        );
    let again = apply_rows(&running(&board, "0.1.11"), &newer_plugins, "studio", &rows);
    let again = again.unwrap();
    assert_eq!(again.enabled, ["zzz"]);
    assert_eq!(again.note.as_deref(), Some(&format!("/{name}")[..]));
    assert!(
        !read(&board, name).contains(PENDING),
        "{}",
        read(&board, name)
    );
}

#[test]
fn a_raise_that_finds_a_min_board_it_cannot_read_refuses_with_put_stale_and_leaves_it() {
    let (board, _data, plugins) = noted();
    let opened = running(&board, "0.1.10");
    // A newer machine's min_board, in a form this Board cannot read, arrives
    // between the open and the raise.
    let unreadable = r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["notes"], "min_board": {"version": "0.1.12", "lanes": 2}}"#;
    board.write(".board/board.json", Item::File(unreadable));
    let refused = apply(&opened, &plugins, "laptop").unwrap_err();
    assert_eq!(refused.code(), Code::PutStale, "{refused}");
    assert_eq!(
        config(&board)["min_board"],
        serde_json::json!({"version": "0.1.12", "lanes": 2})
    );
}

#[test]
fn a_raise_that_finds_min_board_already_at_or_above_the_release_leaves_it() {
    let (board, _data, plugins) = noted();
    let opened = running(&board, "0.1.10");
    // Another machine's raise arrives between the open and the raise.
    let raised = r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["notes"], "min_board": "0.1.11"}"#;
    board.write(".board/board.json", Item::File(raised));
    let applied = apply(&opened, &plugins, "laptop").unwrap();
    assert_eq!(applied.raised, None, "{applied:?}");
    assert_eq!(floor(&board), "0.1.11");
}

#[test]
fn a_raise_that_finds_min_board_still_below_the_release_writes_it() {
    let (board, _data, plugins) = noted();
    let opened = running(&board, "0.1.10");
    let lower = r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["notes"], "min_board": "0.1.9"}"#;
    board.write(".board/board.json", Item::File(lower));
    let applied = apply(&opened, &plugins, "laptop").unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"), "{applied:?}");
    assert_eq!(floor(&board), "0.1.10");
}

fn read(board: &Scenario, path: &str) -> String {
    std::fs::read_to_string(board.workdir().join(path)).unwrap()
}

fn config(board: &Scenario) -> Value {
    serde_json::from_str(&read(board, ".board/board.json")).unwrap()
}

/// The version `min_board` names, written as a string or as an object's
/// `version`.
fn floor(board: &Scenario) -> Value {
    match &config(board)["min_board"] {
        Value::Object(pair) => pair["version"].clone(),
        other => other.clone(),
    }
}

#[test]
fn apply_raises_min_board_while_another_machine_has_no_note_and_names_it_in_the_note() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    board.write(
        "notes/2026-11-01-board-0.1.9-on-mini.md",
        Item::File("# Board 0.1.9 is installed on mini\n"),
    );
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    // The owner chose no waiting rule: mini installs 0.1.10 before it
    // writes the board again.
    assert_eq!(applied.waiting, ["mini"]);
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    assert_eq!(applied.enabled, ["notes"]);
    assert_eq!(floor(&board), "0.1.10");
    let note = applied.note.unwrap();
    assert_eq!(note, "/notes/2026-11-29-board-0.1.10-on-laptop.md");
    let text = read(&board, &note[1..]);
    assert!(
        text.starts_with("# Board 0.1.10 is installed on laptop\n"),
        "{text}"
    );
    assert!(
        text.contains("installs it before it writes the board again: mini"),
        "{text}"
    );
    assert!(text.contains("board upgrade check"), "{text}");
}

#[test]
fn apply_raising_min_board_to_0_1_10_enables_unstamped_and_a_rerun_writes_nothing() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    board.write(
        "notes/2026-11-28-board-0.1.10-on-mini.md",
        Item::File("# Board 0.1.10 is installed on mini\n"),
    );
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.waiting, Vec::<String>::new());
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    assert_eq!(applied.enabled, ["notes"]);
    assert_eq!(floor(&board), "0.1.10");
    // The enable ran while min_board was 0.1.8, which admits Boards that
    // refuse a stamp, so the stamps start with the next release's apply.
    let schema: Value = serde_json::from_str(&read(&board, SCHEMA_AT)).unwrap();
    assert_eq!(schema.get("x-board-release"), None, "{schema}");
    assert_eq!(schema["required"], serde_json::json!(["title"]));
    // A rerun finds the note for this machine and release, and writes nothing.
    let again = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!((again.note, again.raised), (None, None));
    assert_eq!(again.enabled, Vec::<String>::new());
}

#[test]
fn with_min_board_at_0_1_10_apply_raises_it_and_enables_with_a_stamp() {
    let (board, _data, plugins) = behind(r#""0.1.10""#);
    let applied = apply(&running(&board, "0.1.11"), &plugins, "laptop").unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.11"));
    assert_eq!(applied.enabled, ["notes"]);
    let schema: Value = serde_json::from_str(&read(&board, SCHEMA_AT)).unwrap();
    assert_eq!(schema["x-board-release"], "0.1.11");
    let checked = check(&running(&board, "0.1.11"), &plugins, "0.1.11");
    assert_eq!(checked.schemas, SchemaState::Current);
}

#[test]
fn a_release_below_0_1_10_raises_min_board_and_enables_unstamped() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    board.write(
        "notes/2026-11-28-board-0.1.9-on-mini.md",
        Item::File("# Board 0.1.9 is installed on mini\n"),
    );
    let applied = apply(&running(&board, "0.1.9"), &plugins, "laptop").unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.9"));
    assert_eq!(applied.enabled, ["notes"]);
    let schema: Value = serde_json::from_str(&read(&board, SCHEMA_AT)).unwrap();
    assert_eq!(schema.get("x-board-release"), None, "{schema}");
    assert_eq!(schema["required"], serde_json::json!(["title"]));
}

#[test]
fn a_machine_with_a_join_or_a_recent_note_is_waited_for_and_one_silent_for_ninety_days_is_not() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    board
        .write(
            "notes/2026-08-01-board-0.1.5-on-old.md",
            Item::File("# Board 0.1.5 is installed on old\n"),
        )
        .write(
            "places/studio/ws/changes/c.json",
            Item::File(r#"{"$type": "places/join/v1"}"#),
        );
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.waiting, ["studio"]);
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    board.write(
        "notes/2026-08-01-board-0.1.5-on-old.md",
        Item::File("# Board 0.1.5 is installed on old\n"),
    );
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.waiting, Vec::<String>::new());
}

#[test]
fn apply_below_min_board_is_refused_before_any_write_and_at_it_runs() {
    let (board, _data, plugins) = behind(r#""0.1.11""#);
    let refused = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap_err();
    assert_eq!(refused.code(), Code::ConfigBoardTooOld);
    assert!(!board.workdir().join("notes").exists());
    assert_eq!(read(&board, SCHEMA_AT), r#"{"type": "object"}"#);
    let applied = apply(&running(&board, "0.1.11"), &plugins, "laptop").unwrap();
    assert_eq!(applied.enabled, ["notes"]);
}

#[test]
fn a_source_build_writes_its_note_and_never_a_schema_or_min_board() {
    let (board, _data, plugins) = behind(r#""0.0.0""#);
    let applied = apply(&running(&board, "0.0.0+abc"), &plugins, "laptop").unwrap();
    assert_eq!((applied.raised, applied.enabled.len()), (None, 0));
    assert_eq!(read(&board, SCHEMA_AT), r#"{"type": "object"}"#);
    assert!(applied.note.is_some());
}

#[test]
fn raising_min_board_keeps_the_build_date_and_the_ids_key_it_names() {
    let (board, _data, plugins) =
        behind(r#"{"version": "0.1.8", "built": "2026-11-13T10:00:00Z", "ids": true}"#);
    apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    let mut min_board = config(&board)["min_board"].clone();
    let id = min_board.as_object_mut().unwrap().remove("board_id");
    assert!(id.is_some(), "the raise writes a board id beside them");
    assert_eq!(
        min_board,
        serde_json::json!({"version": "0.1.10", "built": "2026-11-13T10:00:00Z", "ids": true})
    );
}

fn check(board: &Board, plugins: &Path, newest: &str) -> UpgradeCheck {
    let release = Release {
        version: newest.to_owned(),
        checked: "2026-11-29T10:00:00Z".to_owned(),
        cached: false,
    };
    let machine = Some("laptop".to_owned());
    (board.upgrade_check(Some(plugins), Ok(release), machine, TODAY)).unwrap()
}

#[test]
fn check_names_the_install_step_when_a_newer_release_exists_and_none_when_current() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    let checked = check(&running(&board, "0.1.9"), &plugins, "0.1.10");
    assert_eq!(checked.state, MachineState::Behind);
    assert_eq!(checked.steps[0].command, BREW_STEP);
    let current = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(current.state, MachineState::Current);
    assert!(current.steps.iter().all(|step| step.command != BREW_STEP));
}

#[test]
fn check_below_min_board_is_too_old_and_names_only_the_install_step() {
    let (board, _data, plugins) = behind(r#""0.1.10""#);
    let checked = check(&running(&board, "0.1.9"), &plugins, "0.1.10");
    assert_eq!(checked.state, MachineState::TooOld);
    let commands: Vec<&str> = (checked.steps.iter())
        .map(|step| step.command.as_str())
        .collect();
    assert_eq!(commands, [BREW_STEP]);
}

#[test]
fn check_lists_each_plugin_behind_and_each_machine_with_no_note() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    board.write(
        "notes/2026-11-20-board-0.1.9-on-mini.md",
        Item::File("# Board 0.1.9 is installed on mini\n"),
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.plugins.len(), 1);
    assert_eq!(checked.plugins[0].plugin, "notes");
    assert_eq!(
        checked.plugins[0].schemas[0].code,
        Code::PluginSchemaDiffers
    );
    assert_eq!(checked.schemas, SchemaState::Older);
    assert_eq!(checked.waiting, ["mini"]);
    let apply = |checked: &UpgradeCheck| {
        (checked.steps.iter()).any(|step| step.command == "board upgrade apply")
    };
    assert!(apply(&checked));
    board.write(
        "notes/2026-11-21-board-0.1.10-on-mini.md",
        Item::File("# Board 0.1.10 is installed on mini\n"),
    );
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    assert_eq!(checked.waiting, Vec::<String>::new());
    assert!(apply(&checked));
}

#[test]
fn check_prints_the_notes_of_the_last_fourteen_days_newest_first() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    board
        .write(
            "notes/2026-11-14-a.md",
            Item::File("# Older than 14 days\n"),
        )
        .write("notes/2026-11-15-b.md", Item::File("# Fourteen days old\n"))
        .write("notes/2026-11-28-c.md", Item::File("# Yesterday\n"))
        .write("notes/undated.md", Item::File("# No date\n"));
    let checked = check(&running(&board, "0.1.10"), &plugins, "0.1.10");
    let paths: Vec<&str> = (checked.notes.iter())
        .map(|note| note.path.as_str())
        .collect();
    assert_eq!(paths, ["/notes/2026-11-28-c.md", "/notes/2026-11-15-b.md"]);
    assert_eq!(checked.notes[0].text, "# Yesterday\n");
    assert_eq!(checked.notes[0].date, "2026-11-28");
}

#[test]
fn a_note_name_gives_its_date_version_and_machine_and_another_name_gives_none() {
    let (day, version, machine) =
        parse_note_name("2026-11-29-board-0.1.10-on-quokka-mini.md").unwrap();
    assert_eq!(day, TODAY);
    assert_eq!(version.to_string(), "0.1.10");
    assert_eq!(machine, "quokka-mini");
    assert!(parse_note_name("2026-11-29-a-plain-note.md").is_none());
    assert!(parse_note_name("2026-11-29-board-0.1-on-mini.md").is_none());
}

#[test]
fn apply_on_an_unnamed_machine_is_refused_before_any_write_and_a_named_one_writes() {
    let (board, _data, plugins) = behind(r#""0.1.8""#);
    let opened = running(&board, "0.1.10");
    let plugins = Plugins {
        directory: Some(&plugins),
        ..Plugins::default()
    };
    let mut applying = Applying {
        plugins: &plugins,
        cache: None,
        commands: &[],
        machine: None,
        today: TODAY,
        rows: RELEASE_ROWS,
        newest: None,
    };
    let refused = opened.upgrade_apply(&applying).unwrap_err();
    assert_eq!(refused.code(), Code::UpgradeMachineUnnamed);
    assert_eq!(floor(&board), "0.1.8");
    assert!(!board.workdir().join("notes").exists());
    applying.machine = Some("mini".to_owned());
    assert!(opened.upgrade_apply(&applying).unwrap().note.is_some());
}

/// The board id `min_board` holds, if it holds one.
fn board_id(board: &Scenario) -> Option<String> {
    config(board)["min_board"]["board_id"]
        .as_str()
        .map(str::to_owned)
}

const HELD: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";

#[test]
fn apply_writes_one_board_id_with_the_raise_and_a_rerun_writes_nothing() {
    let (board, _data, plugins) = noted();
    assert_eq!(board_id(&board), None);
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    let id = board_id(&board).expect("the raise writes a board id");
    assert!(id.parse::<board_model::BoardId>().is_ok(), "{id}");
    assert_eq!(
        config(&board)["min_board"],
        serde_json::json!({"version": "0.1.10", "board_id": id})
    );
    let written = read(&board, ".board/board.json");
    let again = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(again.raised, None);
    assert_eq!(read(&board, ".board/board.json"), written);
}

/// A raise on a machine whose random source cannot be read writes no id
/// and says so in what apply reports; its twin draws one and says nothing.
#[test]
fn a_raise_with_an_unreadable_random_source_reports_that_it_wrote_no_board_id() {
    let (board, _data, plugins) = noted();
    crate::id::RANDOM_UNREADABLE.set(true);
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop");
    crate::id::RANDOM_UNREADABLE.set(false);
    let applied = applied.unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    assert!(applied.no_board_id);
    assert_eq!(board_id(&board), None);
    let (board, _data, plugins) = noted();
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert!(!applied.no_board_id);
    assert!(board_id(&board).is_some());
}

#[test]
fn a_raise_keeps_the_board_id_the_board_holds_and_a_date_it_names() {
    let (board, _data, plugins) = behind(&format!(
        r#"{{"version": "0.1.8", "built": "2026-11-01T00:00:00Z", "board_id": "{HELD}"}}"#
    ));
    board.write(
        "notes/2026-11-28-board-0.1.10-on-mini.md",
        Item::File("# Board 0.1.10 is installed on mini\n"),
    );
    let applied = apply(&running(&board, "0.1.10"), &plugins, "laptop").unwrap();
    assert_eq!(applied.raised.as_deref(), Some("0.1.10"));
    assert_eq!(
        config(&board)["min_board"],
        serde_json::json!({"version": "0.1.10", "built": "2026-11-01T00:00:00Z", "board_id": HELD})
    );
}

#[test]
fn a_raise_over_a_date_written_as_a_string_keeps_the_date_beside_the_new_board_id() {
    let (board, _data, plugins) = noted();
    let dated = r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["notes"], "min_board": "2026-11-01T00:00:00Z"}"#;
    board.write(".board/board.json", Item::File(dated));
    apply_rows(&running(&board, "0.1.10"), &plugins, "laptop", &[]).unwrap();
    let min_board = &config(&board)["min_board"];
    assert_eq!(min_board["version"], "0.1.10");
    assert_eq!(min_board["built"], "2026-11-01T00:00:00Z");
    assert!(board_id(&board).is_some(), "{min_board}");
}

/// A board at `min_board` 0.1.11 that enables `enabled`, holds handoff's
/// shipped schema, and where laptop has left its note for 0.1.11, with a
/// plugins directory holding handoff and workflow.
fn handoff_board(enabled: &str) -> (Scenario, Scenario, PathBuf) {
    let board = Scenario::new();
    let config = format!(
        r#"{{"$type": "board/config/v1", "commit_on_put": false, "plugins": [{enabled}], "min_board": "0.1.11"}}"#
    );
    board
        .write(".board/board.json", Item::File(&config))
        .write(HANDOFF_AT, Item::File(SHIPPED))
        .write(
            "notes/2026-11-28-board-0.1.11-on-laptop.md",
            Item::File("# Board 0.1.11 is installed on laptop\n"),
        );
    let data = Scenario::new();
    for (name, record_type) in [
        ("handoff", "handoff/handoff/v1"),
        ("workflow", "workflow/flow/v1"),
    ] {
        let manifest = format!(
            r#"{{"$type": "board/plugin-manifest/v1", "name": "{name}", "version": "1.0.0",
  "description": "A plugin.", "run": ["./run"], "types": ["{record_type}"]}}"#
        );
        data.write(
            &format!("plugins/{name}/plugin.json"),
            Item::File(&manifest),
        )
        .write(
            &format!("plugins/{name}/types/{record_type}.schema.json"),
            Item::File(SHIPPED),
        );
    }
    let plugins = data.workdir().join("plugins");
    (board, data, plugins)
}

const HANDOFF_AT: &str = ".board/types/handoff/handoff/v1.schema.json";

const WORKFLOW_AT: &str = ".board/types/workflow/flow/v1.schema.json";

fn enables(board: &Scenario) -> Value {
    config(board)["plugins"].clone()
}

#[test]
fn apply_enables_workflow_on_a_board_that_enables_handoff_and_not_workflow() {
    let (board, _data, plugins) = handoff_board(r#""handoff""#);
    let applied = apply_rows(&running(&board, "0.1.11"), &plugins, "laptop", &[]).unwrap();
    assert_eq!(applied.enabled, ["workflow"], "{applied:?}");
    assert_eq!(applied.refused, Vec::<String>::new());
    assert_eq!(enables(&board), serde_json::json!(["handoff", "workflow"]));
    assert!(board.workdir().join(WORKFLOW_AT).exists());
}

#[test]
fn apply_enables_no_workflow_on_a_board_that_already_enables_handoff_and_workflow() {
    let (board, _data, plugins) = handoff_board(r#""handoff", "workflow""#);
    board.write(WORKFLOW_AT, Item::File(SHIPPED));
    let applied = apply_rows(&running(&board, "0.1.11"), &plugins, "laptop", &[]).unwrap();
    assert_eq!(applied.enabled, Vec::<String>::new(), "{applied:?}");
    assert_eq!(enables(&board), serde_json::json!(["handoff", "workflow"]));
}

#[test]
fn apply_enables_no_workflow_on_a_board_that_does_not_enable_handoff() {
    let (board, _data, plugins) = handoff_board("");
    let applied = apply_rows(&running(&board, "0.1.11"), &plugins, "laptop", &[]).unwrap();
    assert_eq!(applied.enabled, Vec::<String>::new(), "{applied:?}");
    assert_eq!(enables(&board), serde_json::json!([]));
    assert!(!board.workdir().join(WORKFLOW_AT).exists());
}

#[test]
fn check_names_apply_on_a_board_that_enables_handoff_and_not_workflow() {
    let (board, _data, plugins) = handoff_board(r#""handoff""#);
    let checked = check(&running(&board, "0.1.11"), &plugins, "0.1.11");
    let step = (checked.steps.iter()).find(|step| step.command == "board upgrade apply");
    let step = step.unwrap_or_else(|| panic!("{:?}", checked.steps));
    assert_eq!(
        step.why,
        "the board enables handoff and not workflow, which handoff needs; apply enables workflow"
    );
}

#[test]
fn check_names_no_apply_on_a_board_that_enables_handoff_and_workflow() {
    let (board, _data, plugins) = handoff_board(r#""handoff", "workflow""#);
    board.write(WORKFLOW_AT, Item::File(SHIPPED));
    let checked = check(&running(&board, "0.1.11"), &plugins, "0.1.11");
    assert!(!names_apply(&checked), "{:?}", checked.steps);
}

#[test]
fn a_second_apply_after_enabling_workflow_changes_nothing() {
    let (board, _data, plugins) = handoff_board(r#""handoff""#);
    let first = apply_rows(&running(&board, "0.1.11"), &plugins, "laptop", &[]).unwrap();
    assert_eq!(first.enabled, ["workflow"]);
    let (config_before, schema_before) =
        (read(&board, ".board/board.json"), read(&board, WORKFLOW_AT));
    let again = apply_rows(&running(&board, "0.1.11"), &plugins, "laptop", &[]).unwrap();
    assert_eq!(again.enabled, Vec::<String>::new(), "{again:?}");
    assert_eq!((again.note, again.raised), (None, None));
    assert_eq!(read(&board, ".board/board.json"), config_before);
    assert_eq!(read(&board, WORKFLOW_AT), schema_before);
    let checked = check(&running(&board, "0.1.11"), &plugins, "0.1.11");
    assert!(!names_apply(&checked), "{:?}", checked.steps);
}
