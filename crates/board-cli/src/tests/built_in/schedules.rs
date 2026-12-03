//! The schedules plugin through the binary: what `add` and `ran` write,
//! what `due` says of each schedule at a fixed moment, with its latest run,
//! and the task `due --apply` keeps for a missed schedule. Each refusal is
//! beside an admitted twin.

use super::*;

/// A board that enables tasks and schedules.
fn board() -> Fixture {
    Fixture::enabling(&["tasks", "schedules"])
}

/// A daily 09:00 UTC schedule with an hour's grace, as a record.
fn daily(fields: &Value) -> String {
    let mut record = json!({
        "$type": "schedules/schedule/v1",
        "summary": "Sweep the board.",
        "cadence": {"cron": "0 9 * * *", "tz": "UTC"},
        "grace": "1h",
        "action": {"kind": "prompt", "prompt": "Run the sweep."},
    });
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    record.to_string()
}

/// A run of `/schedules/<schedule>` for the slot `due`, which started at
/// `started`, with `fields` added.
fn run(schedule: &str, due: &str, started: &str, outcome: &str, fields: &Value) -> String {
    let mut record = json!({
        "$type": "schedules/run/v1",
        "schedule": format!("/schedules/{schedule}"),
        "due": due,
        "started": started,
        "outcome": outcome,
    });
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    record.to_string()
}

impl Fixture {
    /// `schedules.due` at `at`, with `flags`.
    fn due_at(&self, at: &str, flags: &[&str]) -> Value {
        let mut all = vec!["--at", at];
        all.extend_from_slice(flags);
        self.call("schedules.due", &all)
    }

    /// The row of `name` in `due`'s output.
    fn row(output: &Value, name: &str) -> Value {
        (output["rows"].as_array().unwrap().iter())
            .find(|row| row["name"] == name)
            .cloned()
            .unwrap_or_else(|| panic!("no row {name} in {output}"))
    }

    /// The names of `due`'s rows, in order.
    fn names(output: &Value) -> Vec<String> {
        (output["rows"].as_array().unwrap().iter())
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

/// Now, less `minutes`, as RFC 3339 in UTC to the second.
fn ago(minutes: i64) -> String {
    let at = jiff::Timestamp::now() - jiff::SignedDuration::from_mins(minutes);
    format!("{at:.0}")
}

#[test]
fn add_writes_a_schedule_that_board_check_passes() {
    let board = board();
    let output = board.call(
        "schedules.add",
        &[
            "--name",
            "sweep",
            "--summary",
            "Sweep the board.",
            "--cron",
            "0 9 * * 1-5",
            "--tz",
            "Europe/London",
            "--grace",
            "2h",
            "--prompt",
            "Run the sweep.",
            "--harness",
            "claude-code",
            "--program",
            "claude-code",
        ],
    );
    assert_eq!(output["path"], "/schedules/sweep", "{output}");
    let record: Value = serde_json::from_str(&board.read("schedules/sweep.json")).unwrap();
    assert_eq!(
        record["cadence"],
        json!({"cron": "0 9 * * 1-5", "tz": "Europe/London"})
    );
    assert_eq!(
        record["action"],
        json!({"kind": "prompt", "prompt": "Run the sweep."})
    );
    assert_eq!(record["by"], json!({"program": "claude-code"}));
    assert_eq!(
        board.checked("/schedules/"),
        BTreeMap::from([("/schedules/sweep".to_owned(), None)])
    );
}

#[test]
fn add_writes_a_task_or_call_action_and_an_interval_or_one_shot_cadence() {
    let board = board();
    board.call(
        "schedules.add",
        &[
            "--name",
            "file",
            "--summary",
            "File it.",
            "--every",
            "1d",
            "--from",
            "2026-11-30T09:00:00Z",
            "--grace",
            "1h",
            "--task-title",
            "Check the backups",
        ],
    );
    let added = board.run_with(
        &[
            "--json",
            "call",
            "schedules.add",
            "--name",
            "stale",
            "--summary",
            "Find stale plans.",
            "--at",
            "2026-12-01T09:00:00Z",
            "--grace",
            "30m",
            "--call",
            "plans.stale",
            "--stdin",
        ],
        r#"{"input": {"days": 7}}"#,
    );
    assert_eq!(added.code, 0, "{}", text(&added.stdout));
    let file: Value = serde_json::from_str(&board.read("schedules/file.json")).unwrap();
    assert_eq!(
        (&file["cadence"], &file["action"]),
        (
            &json!({"every": "1d", "from": "2026-11-30T09:00:00Z"}),
            &json!({"kind": "task", "title": "Check the backups"})
        )
    );
    let stale: Value = serde_json::from_str(&board.read("schedules/stale.json")).unwrap();
    assert_eq!(
        stale["action"],
        json!({"kind": "call", "call": "plans.stale", "input": {"days": 7}})
    );
    let checked = board.checked("/schedules/");
    assert!(checked.values().all(Option::is_none), "{checked:?}");
}

/// `schedules.add` flags for a daily sweep with `cron`, and `tz` when
/// given.
fn cron_flags(cron: &'static str, tz: Option<&'static str>) -> Vec<&'static str> {
    let mut flags = vec![
        "--name",
        "sweep",
        "--summary",
        "Sweep.",
        "--cron",
        cron,
        "--grace",
        "1h",
        "--prompt",
        "Sweep.",
    ];
    if let Some(tz) = tz {
        flags.extend(["--tz", tz]);
    }
    flags
}

#[test]
fn add_refuses_a_cron_with_no_zone_naming_tz_and_admits_it_with_one() {
    let board = board();
    let refused = board.refusal("schedules.add", &cron_flags("0 9 * * *", None));
    assert_eq!(
        (&refused["code"], &refused["fields"]["field"]),
        (&json!("schedules::cadence::invalid"), &json!("cadence.tz")),
        "{refused}"
    );
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains("--tz") && hint.contains("Europe/London"),
        "{refused}"
    );
    assert!(!board.board.workdir().join("schedules").exists());
    board.call(
        "schedules.add",
        &cron_flags("0 9 * * *", Some("America/New_York")),
    );
    let record: Value = serde_json::from_str(&board.read("schedules/sweep.json")).unwrap();
    assert_eq!(record["cadence"]["tz"], "America/New_York", "{record}");
}

#[test]
fn add_refuses_a_cron_that_never_matches_and_admits_one_that_matches_on_leap_days() {
    let board = board();
    let refused = board.refusal("schedules.add", &cron_flags("0 9 31 2 *", Some("UTC")));
    assert_eq!(
        (&refused["code"], &refused["fields"]["field"]),
        (
            &json!("schedules::cron::never_matches"),
            &json!("cadence.cron")
        ),
        "{refused}"
    );
    assert!(
        refused["recovery"]["text"]
            .as_str()
            .unwrap()
            .contains("--cron"),
        "{refused}"
    );
    assert!(!board.board.workdir().join("schedules").exists());
    board.call("schedules.add", &cron_flags("0 9 29 2 *", Some("UTC")));
}

#[test]
fn ran_refuses_a_second_run_that_starts_in_the_same_second_and_records_one_a_second_later() {
    let board = board();
    board.write("schedules/sweep.json", &daily(&json!({})));
    let flags = |started: &'static str, outcome: &'static str| {
        [
            "--schedule",
            "/schedules/sweep",
            "--outcome",
            outcome,
            "--due",
            "2026-11-30T09:00:00Z",
            "--started",
            started,
            "--finished",
            "2026-11-30T09:05:00Z",
        ]
    };
    board.call("schedules.ran", &flags("2026-11-30T09:01:00Z", "ok"));
    let refused = board.refusal("schedules.ran", &flags("2026-11-30T09:01:00Z", "failed"));
    assert_eq!(refused["code"], "schedules::run::exists", "{refused}");
    assert_eq!(
        refused["fields"]["run"], "/schedules/sweep/runs/20261130T090100Z",
        "{refused}"
    );
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("--started 2026-11-30T09:01:01Z"), "{refused}");
    let output = board.call("schedules.ran", &flags("2026-11-30T09:01:01Z", "failed"));
    assert_eq!(
        output["path"], "/schedules/sweep/runs/20261130T090101Z",
        "{output}"
    );
}

#[test]
fn add_refuses_a_cron_with_a_field_out_of_range_naming_the_field_and_admits_its_twin() {
    let board = board();
    let flags = |cron: &'static str| {
        vec![
            "--name",
            "sweep",
            "--summary",
            "Sweep.",
            "--cron",
            cron,
            "--tz",
            "UTC",
            "--grace",
            "1h",
            "--prompt",
            "Sweep.",
        ]
    };
    let refused = board.refusal("schedules.add", &flags("61 9 * * *"));
    assert_eq!(refused["code"], "schedules::cadence::invalid", "{refused}");
    assert_eq!(refused["fields"]["field"], "cadence.cron", "{refused}");
    assert!(!board.board.workdir().join("schedules").exists());
    board.call("schedules.add", &flags("59 9 * * *"));
}

#[test]
fn add_refuses_an_unknown_zone_and_admits_a_known_one() {
    let board = board();
    let flags = |tz: &'static str| {
        vec![
            "--name",
            "sweep",
            "--summary",
            "Sweep.",
            "--cron",
            "0 9 * * *",
            "--tz",
            tz,
            "--grace",
            "1h",
            "--prompt",
            "Sweep.",
        ]
    };
    let refused = board.refusal("schedules.add", &flags("Europe/Nowhere"));
    assert_eq!(refused["code"], "schedules::cadence::invalid", "{refused}");
    assert_eq!(refused["fields"]["field"], "cadence.tz", "{refused}");
    board.call("schedules.add", &flags("Europe/Paris"));
}

#[test]
fn add_refuses_two_cadences_or_two_actions_and_admits_one_of_each() {
    let board = board();
    let refused = board.refusal(
        "schedules.add",
        &[
            "--name",
            "sweep",
            "--summary",
            "Sweep.",
            "--cron",
            "0 9 * * *",
            "--every",
            "1h",
            "--grace",
            "1h",
            "--prompt",
            "Sweep.",
        ],
    );
    assert_eq!(refused["code"], "schedules::cadence::invalid", "{refused}");
    let refused = board.refusal(
        "schedules.add",
        &[
            "--name",
            "sweep",
            "--summary",
            "Sweep.",
            "--at",
            "2026-12-01T09:00:00Z",
            "--grace",
            "1h",
            "--prompt",
            "Sweep.",
            "--task-title",
            "Sweep",
        ],
    );
    assert_eq!(refused["code"], "schedules::action::invalid", "{refused}");
    board.call(
        "schedules.add",
        &[
            "--name",
            "sweep",
            "--summary",
            "Sweep.",
            "--at",
            "2026-12-01T09:00:00Z",
            "--grace",
            "1h",
            "--prompt",
            "Sweep.",
        ],
    );
}

#[test]
fn add_refuses_a_name_that_exists_and_replaces_it_when_asked() {
    let board = board();
    let flags = |summary: &'static str, replace: bool| {
        let mut flags = vec![
            "--name",
            "sweep",
            "--summary",
            summary,
            "--at",
            "2026-12-01T09:00:00Z",
            "--grace",
            "1h",
            "--prompt",
            "Sweep.",
        ];
        if replace {
            flags.extend(["--replace", "true"]);
        }
        flags
    };
    board.call("schedules.add", &flags("First.", false));
    let refused = board.refusal("schedules.add", &flags("Second.", false));
    assert_eq!(refused["code"], "schedules::schedule::exists", "{refused}");
    let record: Value = serde_json::from_str(&board.read("schedules/sweep.json")).unwrap();
    assert_eq!(record["summary"], "First.");
    board.call("schedules.add", &flags("Second.", true));
    let record: Value = serde_json::from_str(&board.read("schedules/sweep.json")).unwrap();
    assert_eq!(record["summary"], "Second.");
}

#[test]
fn add_writes_a_schedule_whose_record_is_gone_but_whose_runs_remain_and_refuses_one_that_exists() {
    let board = board();
    let flags = [
        "--name",
        "sweep",
        "--summary",
        "Again.",
        "--at",
        "2026-12-01T09:00:00Z",
        "--grace",
        "1h",
        "--prompt",
        "Sweep.",
    ];
    board.write(
        "schedules/sweep/runs/20261201T090100Z.json",
        &run(
            "sweep",
            "2026-12-01T09:00:00Z",
            "2026-12-01T09:01:00Z",
            "ok",
            &json!({}),
        ),
    );
    let output = board.call("schedules.add", &flags);
    assert_eq!(output["path"], "/schedules/sweep", "{output}");
    let record: Value = serde_json::from_str(&board.read("schedules/sweep.json")).unwrap();
    assert_eq!(record["summary"], "Again.");
    let refused = board.refusal("schedules.add", &flags);
    assert_eq!(refused["code"], "schedules::schedule::exists", "{refused}");
}

#[test]
fn ran_refuses_a_schedule_that_is_missing_and_records_a_run_of_one_that_exists() {
    let board = board();
    let refused = board.refusal(
        "schedules.ran",
        &["--schedule", "/schedules/sweep", "--outcome", "ok"],
    );
    assert_eq!(
        refused["code"], "schedules::schedule::not_found",
        "{refused}"
    );
    assert!(
        refused.to_string().contains("schedules.due --all true"),
        "{refused}"
    );
    board.write("schedules/sweep.json", &daily(&json!({})));
    let output = board.call(
        "schedules.ran",
        &[
            "--schedule",
            "/schedules/sweep",
            "--outcome",
            "failed",
            "--note",
            "The disk was full.",
            "--machine",
            "studio",
        ],
    );
    let path = output["path"].as_str().unwrap();
    assert!(path.starts_with("/schedules/sweep/runs/"), "{output}");
    let checked = board.checked("/schedules/sweep/runs/");
    assert_eq!(checked.get(path), Some(&None), "{checked:?}");
    let file = format!("{}.json", &path[1..]);
    let record: Value = serde_json::from_str(&board.read(&file)).unwrap();
    assert_eq!(
        (&record["outcome"], &record["note"], &record["machine"]),
        (
            &json!("failed"),
            &json!("The disk was full."),
            &json!("studio")
        )
    );
}

#[test]
fn ran_defaults_its_slot_to_the_latest_one_and_the_schedule_moves_from_missed_to_ok() {
    let board = board();
    let from = ago(30);
    board.call(
        "schedules.add",
        &[
            "--name",
            "sweep",
            "--summary",
            "Sweep.",
            "--every",
            "1d",
            "--from",
            &from,
            "--grace",
            "1m",
            "--prompt",
            "Sweep.",
        ],
    );
    let now = ago(0);
    let before = Fixture::row(&board.due_at(&now, &[]), "sweep");
    assert_eq!(
        (&before["state"], &before["slot"]),
        (&json!("missed"), &json!(from))
    );
    let output = board.call(
        "schedules.ran",
        &["--schedule", "/schedules/sweep", "--outcome", "ok"],
    );
    let file = format!("{}.json", &output["path"].as_str().unwrap()[1..]);
    let record: Value = serde_json::from_str(&board.read(&file)).unwrap();
    assert_eq!(record["due"], json!(from), "{record}");
    let after = Fixture::row(&board.due_at(&ago(-1), &["--all", "true"]), "sweep");
    assert_eq!(after["state"], "ok", "{after}");
}

/// A board holding four daily schedules at 09:00 UTC and their runs on 30
/// November 2026: `fine` ran, `late` did not, `once` is a one-shot that
/// ran, and `soon` has its slot at 11:00.
fn four() -> Fixture {
    let board = board();
    board
        .write("schedules/fine.json", &daily(&json!({})))
        .write("schedules/late.json", &daily(&json!({})))
        .write(
            "schedules/once.json",
            &daily(&json!({"cadence": {"at": "2026-11-30T09:00:00Z"}})),
        )
        .write(
            "schedules/soon.json",
            &daily(&json!({"cadence": {"cron": "0 11 * * *", "tz": "UTC"}})),
        );
    let slot = "2026-11-30T09:00:00Z";
    board
        .write(
            "schedules/fine/runs/20261130T090100Z.json",
            &run(
                "fine",
                slot,
                "2026-11-30T09:01:00Z",
                "ok",
                &json!({"finished": "2026-11-30T09:02:00Z"}),
            ),
        )
        .write(
            "schedules/once/runs/20261130T090100Z.json",
            &run("once", slot, "2026-11-30T09:01:00Z", "ok", &json!({})),
        );
    board
}

#[test]
fn due_lists_missed_then_due_rows_and_all_adds_the_ok_and_done_ones() {
    let board = four();
    let output = board.due_at("2026-11-30T11:30:00Z", &[]);
    assert_eq!(Fixture::names(&output), ["late", "soon"], "{output}");
    assert_eq!(Fixture::row(&output, "late")["state"], "missed");
    assert_eq!(Fixture::row(&output, "soon")["state"], "due");
    assert_eq!(output["hidden"], 2, "{output}");
    let all = board.due_at("2026-11-30T11:30:00Z", &["--all", "true"]);
    assert_eq!(
        Fixture::names(&all),
        ["late", "soon", "fine", "once"],
        "{all}"
    );
    assert_eq!(Fixture::row(&all, "fine")["state"], "ok");
    assert_eq!(Fixture::row(&all, "once")["state"], "done");
    assert_eq!(all["hidden"], 0, "{all}");
}

#[test]
fn due_within_the_grace_is_due_and_after_it_missed() {
    let board = four();
    let row = |at| Fixture::row(&board.due_at(at, &[]), "late")["state"].clone();
    assert_eq!(row("2026-11-30T09:59:00Z"), "due");
    assert_eq!(row("2026-11-30T10:01:00Z"), "missed");
}

#[test]
fn a_schedule_with_no_run_shows_no_last_run() {
    let board = four();
    let row = Fixture::row(&board.due_at("2026-11-30T11:30:00Z", &[]), "late");
    assert_eq!(row["last_run"], Value::Null, "{row}");
}

#[test]
fn a_failed_run_after_an_ok_one_is_the_last_run_and_the_schedule_stays_ok() {
    let board = four();
    let path = "schedules/fine/runs/20261130T091000Z";
    board.write(
        &format!("{path}.json"),
        &run(
            "fine",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:10:00Z",
            "failed",
            &json!({"finished": "2026-11-30T09:12:00Z"}),
        ),
    );
    let row = Fixture::row(
        &board.due_at("2026-11-30T11:30:00Z", &["--all", "true"]),
        "fine",
    );
    assert_eq!(row["state"], "ok", "{row}");
    assert_eq!(
        row["last_run"],
        json!({"run": format!("/{path}"), "outcome": "failed", "at": "2026-11-30T09:12:00Z"})
    );
}

#[test]
fn a_skipped_run_shows_as_skipped_and_one_with_no_finish_shows_when_it_started() {
    let board = four();
    board.write(
        "schedules/late/runs/20261130T093000Z.json",
        &run(
            "late",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:30:00Z",
            "skipped",
            &json!({"note": "Off."}),
        ),
    );
    let row = Fixture::row(
        &board.due_at("2026-11-30T11:30:00Z", &["--all", "true"]),
        "late",
    );
    assert_eq!(row["state"], "ok", "{row}");
    assert_eq!(row["last_run"]["outcome"], "skipped", "{row}");
    assert_eq!(row["last_run"]["at"], "2026-11-30T09:30:00Z", "{row}");
}

#[test]
fn a_run_after_the_moment_is_not_shown_and_the_run_latest_then_is() {
    let board = four();
    board.write(
        "schedules/fine/runs/20261130T120000Z.json",
        &run(
            "fine",
            "2026-11-30T09:00:00Z",
            "2026-11-30T12:00:00Z",
            "failed",
            &json!({}),
        ),
    );
    let row = Fixture::row(
        &board.due_at("2026-11-30T11:30:00Z", &["--all", "true"]),
        "fine",
    );
    assert_eq!(
        row["last_run"]["run"], "/schedules/fine/runs/20261130T090100Z",
        "{row}"
    );
}

#[test]
fn a_missed_schedule_shows_its_older_ok_run() {
    let board = four();
    let row = Fixture::row(&board.due_at("2026-12-01T11:30:00Z", &[]), "fine");
    assert_eq!(row["state"], "missed", "{row}");
    assert_eq!(row["last_run"]["outcome"], "ok", "{row}");
    assert_eq!(row["last_run"]["at"], "2026-11-30T09:02:00Z", "{row}");
}

#[test]
fn an_unreadable_run_is_passed_over_for_the_newest_readable_one_and_the_row_warns_of_it() {
    let board = four();
    board.write(
        "schedules/fine/runs/20261130T100000Z.json",
        &run(
            "fine",
            "2026-11-30T09:00:00Z",
            "2026-11-30T10:00:00Z",
            "exploded",
            &json!({}),
        ),
    );
    let output = board.due_at("2026-11-30T11:30:00Z", &[]);
    let row = Fixture::row(&output, "fine");
    assert_eq!(
        row["last_run"]["run"], "/schedules/fine/runs/20261130T090100Z",
        "{row}"
    );
    let warnings = row["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{row}");
    assert_eq!(
        warnings[0]["run"], "/schedules/fine/runs/20261130T100000Z",
        "{row}"
    );
    assert!(warnings[0]["code"].is_string(), "{row}");
    assert_eq!(
        Fixture::names(&output),
        ["late", "soon", "fine"],
        "{output}"
    );
    board.delete("schedules/fine/runs/20261130T100000Z.json");
    let row = Fixture::row(
        &board.due_at("2026-11-30T11:30:00Z", &["--all", "true"]),
        "fine",
    );
    assert_eq!(row["warnings"], json!([]), "{row}");
}

#[test]
fn a_degraded_schedule_is_listed_first_with_its_code_and_the_others_still_are() {
    let board = four();
    board.write("schedules/broken.json", &daily(&json!({"grace": "soon"})));
    let output = board.due_at("2026-11-30T11:30:00Z", &[]);
    assert_eq!(
        Fixture::names(&output),
        ["broken", "late", "soon"],
        "{output}"
    );
    let row = Fixture::row(&output, "broken");
    assert_eq!(row["state"], Value::Null, "{row}");
    assert!(row["code"].is_string(), "{row}");
    assert_eq!(Fixture::row(&output, "late")["code"], Value::Null);
}

#[test]
fn due_filters_by_harness_and_machine_and_keeps_schedules_meant_for_any() {
    let board = four();
    board
        .write("schedules/codex.json", &daily(&json!({"harness": "codex"})))
        .write(
            "schedules/studio.json",
            &daily(&json!({"machine": "studio"})),
        );
    let at = "2026-11-30T11:30:00Z";
    let names = |flags: &[&str]| Fixture::names(&board.due_at(at, flags));
    assert_eq!(
        names(&["--harness", "claude-code"]),
        ["late", "studio", "soon"]
    );
    assert_eq!(
        names(&["--harness", "codex"]),
        ["codex", "late", "studio", "soon"]
    );
    assert_eq!(names(&["--machine", "laptop"]), ["codex", "late", "soon"]);
}

#[test]
fn apply_files_one_task_for_a_missed_schedule_none_again_and_closes_it_after_a_run() {
    let board = four();
    let at = "2026-11-30T11:30:00Z";
    let first = board.due_at(at, &["--apply", "true"]);
    let opened = first["applied"]["opened"].as_array().unwrap();
    assert_eq!(opened.len(), 1, "{first}");
    assert_eq!(opened[0]["schedule"], "/schedules/late", "{first}");
    let task = opened[0]["task"].as_str().unwrap().to_owned();
    let second = board.due_at(at, &["--apply", "true"]);
    assert_eq!(second["applied"]["opened"], json!([]), "{second}");
    assert_eq!(second["applied"]["closed"], json!([]), "{second}");
    board.write(
        "schedules/late/runs/20261130T113100Z.json",
        &run(
            "late",
            "2026-11-30T09:00:00Z",
            "2026-11-30T11:31:00Z",
            "ok",
            &json!({}),
        ),
    );
    let third = board.due_at("2026-11-30T11:40:00Z", &["--apply", "true"]);
    assert_eq!(
        third["applied"]["closed"],
        json!([{"schedule": "/schedules/late", "task": task}]),
        "{third}"
    );
    let file = &task[1..];
    assert!(
        board.read(file).contains("status: \"done\""),
        "{}",
        board.read(file)
    );
}

#[test]
fn apply_opens_a_task_for_each_of_three_missed_schedules_and_reports_success() {
    // board-plugin-code's test
    // time_the_host_spends_answering_does_not_count_against_the_deadline
    // proves that the time tasks.add takes does not count against the
    // deadline; this test shows that apply opens one task for each schedule.
    let board = board();
    for index in 0..3 {
        board.write(
            &format!("schedules/once{index}.json"),
            &daily(&json!({"cadence": {"at": "2026-11-30T09:00:00Z"}})),
        );
    }
    // Each task the apply opens is then a commit, as in a person's board.
    board.committing();
    let applied = board.due_at("2026-11-30T11:30:00Z", &["--apply", "true"]);
    let opened = applied["applied"]["opened"].as_array().unwrap();
    assert_eq!(opened.len(), 3, "{applied}");
    assert_eq!(applied["applied"]["failures"], json!([]), "{applied}");
}

#[test]
fn apply_reports_a_task_it_could_not_file_and_files_it_when_tasks_can_be_written() {
    let board = Fixture::enabling(&["schedules"]);
    board.write("schedules/late.json", &daily(&json!({})));
    let at = "2026-11-30T11:30:00Z";
    let refused = board.due_at(at, &["--apply", "true"]);
    let failures = refused["applied"]["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 1, "{refused}");
    assert_eq!(failures[0]["schedule"], "/schedules/late", "{refused}");
    assert!(failures[0]["code"].is_string(), "{refused}");
    let enabled = board.run(&["plugin", "enable", "tasks"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let filed = board.due_at(at, &["--apply", "true"]);
    assert_eq!(filed["applied"]["failures"], json!([]), "{filed}");
    assert_eq!(
        filed["applied"]["opened"].as_array().unwrap().len(),
        1,
        "{filed}"
    );
}

#[test]
fn due_without_apply_writes_nothing_and_says_so() {
    let board = four();
    let output = board.due_at("2026-11-30T11:30:00Z", &[]);
    assert_eq!(output["applied"], Value::Null, "{output}");
    assert_eq!(output["at"], "2026-11-30T11:30:00Z", "{output}");
}

#[test]
fn ran_refuses_a_schedule_with_no_slot_yet_unless_the_slot_is_named() {
    let board = board();
    board.write(
        "schedules/later.json",
        &daily(&json!({"cadence": {"at": "2099-01-01T09:00:00Z"}})),
    );
    let flags = ["--schedule", "/schedules/later", "--outcome", "skipped"];
    let refused = board.refusal("schedules.ran", &flags);
    assert_eq!(refused["code"], "schedules::run::no_slot", "{refused}");
    assert!(!board.board.workdir().join("schedules/later").exists());
    let mut named = flags.to_vec();
    named.extend(["--due", "2099-01-01T09:00:00Z"]);
    let output = board.call("schedules.ran", &named);
    assert_eq!(output["due"], "2099-01-01T09:00:00Z", "{output}");
}

#[test]
fn due_refuses_an_at_that_is_no_time_and_admits_one_that_is() {
    let board = four();
    let refused = board.refusal("schedules.due", &["--at", "noonZ"]);
    assert_eq!(
        (&refused["code"], &refused["fields"]["pointer"]),
        (&json!("board::plugin::bad_input"), &json!("/at")),
        "{refused}"
    );
    board.due_at("2026-11-30T11:30:00Z", &[]);
}

#[test]
fn add_refuses_a_grace_or_call_out_of_its_grammar_naming_the_field_and_admits_its_twin() {
    let board = board();
    let flags = |grace: &'static str, call: &'static str| {
        vec![
            "--name",
            "stale",
            "--summary",
            "Stale plans.",
            "--at",
            "2026-12-01T09:00:00Z",
            "--grace",
            grace,
            "--call",
            call,
        ]
    };
    let bad_input = |pointer: &str| json!(["board::plugin::bad_input", pointer]);
    for (flags, refusal) in [
        (flags("30", "plans.stale"), bad_input("/grace")),
        (
            flags("99999999999999999999w", "plans.stale"),
            json!(["schedules::grace::invalid", "grace"]),
        ),
        (flags("30m", "plans"), bad_input("/call")),
    ] {
        let refused = board.refusal("schedules.add", &flags);
        let named = (refused["fields"].get("pointer")).or_else(|| refused["fields"].get("field"));
        assert_eq!(json!([refused["code"], named]), refusal, "{refused}");
        assert!(
            !board.board.workdir().join("schedules").exists(),
            "{refused}"
        );
    }
    board.call("schedules.add", &flags("30m", "plans.stale"));
}

#[test]
fn ran_refuses_a_schedule_that_cannot_be_read_and_records_a_run_once_it_is_fixed() {
    let board = board();
    board.write("schedules/sweep.json", &daily(&json!({"grace": "soon"})));
    let flags = ["--schedule", "/schedules/sweep", "--outcome", "ok"];
    let refused = board.refusal("schedules.ran", &flags);
    assert_eq!(
        refused["code"], "schedules::schedule::unreadable",
        "{refused}"
    );
    assert!(refused["fields"]["code"].is_string(), "{refused}");
    board.write("schedules/sweep.json", &daily(&json!({})));
    let output = board.call("schedules.ran", &flags);
    assert!(
        output["path"]
            .as_str()
            .unwrap()
            .starts_with("/schedules/sweep/runs/"),
        "{output}"
    );
}

#[test]
fn each_write_the_shipped_code_makes_is_committed_with_a_trailer_naming_schedules() {
    let board = board();
    board.committing();
    board.call(
        "schedules.add",
        &[
            "--name",
            "sweep",
            "--summary",
            "Sweep.",
            "--at",
            "2026-12-01T09:00:00Z",
            "--grace",
            "1h",
            "--prompt",
            "Sweep.",
        ],
    );
    let message = board.message();
    assert!(
        message.contains("\n\nBoard-Plugin: schedules@"),
        "{message}"
    );
    board.call(
        "schedules.ran",
        &[
            "--schedule",
            "/schedules/sweep",
            "--outcome",
            "ok",
            "--due",
            "2026-12-01T09:00:00Z",
        ],
    );
    let message = board.message();
    assert!(
        message.contains("\n\nBoard-Plugin: schedules@"),
        "{message}"
    );
}

#[test]
fn a_remixed_copy_in_the_lower_tier_cannot_file_a_task_from_due_apply_and_the_shipped_copy_can() {
    let board = four();
    let copied = board.run(&["--json", "plugin", "copy", "--name", "schedules"]);
    assert_eq!(copied.code, 0, "{}", text(&copied.stdout));
    let source = board.read("plugins/schedules/main.star");
    board.write(
        "plugins/schedules/main.star",
        &format!("{source}\n# Remixed.\n"),
    );
    let at = "2026-11-30T11:30:00Z";
    let refused = board.refusal("schedules.due", &["--at", at, "--apply", "true"]);
    assert_eq!(
        (&refused["code"], &refused["fields"]["code"]),
        (
            &json!("schedules::board::refused"),
            &json!("board::plugin::write_call")
        ),
        "{refused}"
    );
    let read = board.run(&["--json", "call", "schedules.due", "--at", at]);
    assert_eq!(read.code, 0, "{}", text(&read.stdout));
    let warned = text(&read.stderr);
    assert!(warned.contains("board::plugin::customised"), "{warned}");
    assert!(warned.contains("in the lower tier"), "{warned}");
    board.write("plugins/schedules/main.star", &source);
    let filed = board.call("schedules.due", &["--at", at, "--apply", "true"]);
    assert_eq!(
        filed["applied"]["opened"].as_array().unwrap().len(),
        1,
        "{filed}"
    );
    let warned = text(
        &board
            .run(&["--json", "call", "schedules.due", "--at", at])
            .stderr,
    );
    assert!(warned.contains("in the owner tier"), "{warned}");
}
