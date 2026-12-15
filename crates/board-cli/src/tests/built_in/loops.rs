//! The loops plugin through the binary: what the shipped schemas admit,
//! what `board check` reports for a run's references, what `loops.list`
//! says is due or stale at the boundaries, what `loops.show` gives, and
//! what `loops.check` finds.

use super::*;

const INVALID: Option<&str> = Some("board::record::invalid");
const DANGLING: Option<&str> = Some("board::ref::dangling");
const DAY: i64 = 86_400;

/// A board that enables loops, whose plugin runs the built `board`.
fn board() -> Fixture {
    let mut board = Fixture::enabling(&["loops"]);
    board.runs_board = true;
    board
}

/// A `loops/loop/v1` record with `cadence`, reviewed `reviewed`, and
/// `fields` added or replacing its own, as Markdown.
fn looped(cadence: &str, reviewed: &str, fields: &Value) -> String {
    let mut record = json!({
        "$type": "loops/loop/v1",
        "cadence": cadence,
        "owner": "agent",
        "runs_by": "by hand",
        "status": "active",
        "reviewed": reviewed,
    });
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    let lines: Vec<String> = (record.as_object().unwrap().iter())
        .map(|(key, value)| format!("{key}: {value}"))
        .collect();
    format!(
        "---\n{}\n---\n\n# Review\n\n## Purpose\n\nKeep things true.\n",
        lines.join("\n")
    )
}

/// A run of `loop` that read `blob`, started at `started`, done, with
/// `fields` added or replacing its own.
fn run(loop_path: &str, blob: &str, started: &str, fields: &Value) -> String {
    record(
        json!({
            "$type": "loops/run/v1",
            "loop": loop_path,
            "loop_blob": blob,
            "by": {"agent": "weekly scheduler"},
            "started": started,
            "outcome": "done",
        }),
        fields,
    )
}

/// The UTC time `seconds` before now, to the second.
fn ago(seconds: i64) -> String {
    let now = jiff::Timestamp::now().as_second();
    jiff::Timestamp::from_second(now - seconds)
        .unwrap()
        .to_string()
}

/// The UTC date `days` before today.
fn days_ago(days: i64) -> String {
    let today = jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date();
    today
        .checked_sub(jiff::Span::new().days(days))
        .unwrap()
        .to_string()
}

/// The blob `board get --json` gives for `path`.
fn blob(board: &Fixture, path: &str) -> String {
    let report = board.json(&["get", path]);
    report["data"][0]["blob"].as_str().unwrap().to_owned()
}

/// `loops.list`'s row for `path`.
fn listed(board: &Fixture, path: &str) -> Value {
    let output = board.call("loops.list", &[]);
    (output["loops"].as_array().unwrap().iter())
        .find(|row| row["path"] == path)
        .unwrap_or_else(|| panic!("{path} is not listed: {output}"))
        .clone()
}

const SOME_BLOB: &str = "0123456789abcdef0123456789abcdef01234567";

#[test]
fn a_run_needs_its_loop_blob_and_a_partial_or_skipped_run_needs_a_note() {
    let board = board();
    let started = "2026-12-15T07:00:00Z";
    let without_blob = {
        let mut run: Value =
            serde_json::from_str(&run("/loops/a.md", SOME_BLOB, started, &json!({}))).unwrap();
        run.as_object_mut().unwrap().remove("loop_blob");
        run.to_string()
    };
    board
        .write("loops/a.md", &looped("weekly", "2026-12-15", &json!({})))
        .write(
            "loops/a/runs/done.json",
            &run("/loops/a.md", SOME_BLOB, started, &json!({})),
        )
        .write("loops/a/runs/no-blob.json", &without_blob)
        .write(
            "loops/a/runs/partial.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                started,
                &json!({"outcome": "partial"}),
            ),
        )
        .write(
            "loops/a/runs/partial-noted.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                started,
                &json!({"outcome": "partial", "note": "Ran out of time."}),
            ),
        )
        .write(
            "loops/a/runs/skipped.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                started,
                &json!({"outcome": "skipped"}),
            ),
        )
        .write(
            "loops/a/runs/skipped-noted.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                started,
                &json!({"outcome": "skipped", "note": "A holiday."}),
            ),
        )
        .write(
            "loops/a/runs/local-time.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                "2026-12-15T08:00:00+01:00",
                &json!({}),
            ),
        );
    assert_eq!(
        board.checked("/loops/"),
        codes(&[
            ("/loops/a.md", None),
            ("/loops/a/runs/done", None),
            ("/loops/a/runs/no-blob", INVALID),
            ("/loops/a/runs/partial", INVALID),
            ("/loops/a/runs/partial-noted", None),
            ("/loops/a/runs/skipped", INVALID),
            ("/loops/a/runs/skipped-noted", None),
            ("/loops/a/runs/local-time", INVALID),
        ])
    );
}

#[test]
fn put_refuses_a_run_without_its_loop_blob_and_writes_one_with_it_under_the_loop_s_runs() {
    let board = board();
    board.write("loops/a.md", &looped("weekly", "2026-12-15", &json!({})));
    let mut without: Value = serde_json::from_str(&run(
        "/loops/a.md",
        SOME_BLOB,
        "2026-12-15T07:00:00Z",
        &json!({}),
    ))
    .unwrap();
    without.as_object_mut().unwrap().remove("loop_blob");
    let refused = board.run_with(
        &["--json", "put", "--new", "--var", "loop=a"],
        &without.to_string(),
    );
    assert_ne!(refused.code, 0, "{}", text(&refused.stdout));
    assert_eq!(json(&refused)["code"], "board::record::invalid");
    let with = run("/loops/a.md", SOME_BLOB, "2026-12-15T07:00:00Z", &json!({}));
    let written = board.run_with(&["--json", "put", "--new", "--var", "loop=a"], &with);
    assert_eq!(written.code, 0, "{}", text(&written.stdout));
    let listed = board.json(&["ls", "/loops/a/runs"]);
    let entries = listed["data"].to_string();
    assert!(entries.contains("/loops/a/runs/"), "{entries}");
}

#[test]
fn board_check_reports_a_run_whose_loop_or_created_path_reaches_nothing() {
    let board = board();
    let started = "2026-12-15T07:00:00Z";
    board
        .write("loops/a.md", &looped("weekly", "2026-12-15", &json!({})))
        .write("tasks/made.md", "A task.\n")
        .write(
            "loops/a/runs/fine.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                started,
                &json!({"created": ["/tasks/made.md"], "changed": ["/loops/a.md"]}),
            ),
        )
        .write(
            "loops/a/runs/lost-loop.json",
            &run("/loops/gone.md", SOME_BLOB, started, &json!({})),
        )
        .write(
            "loops/a/runs/lost-created.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                started,
                &json!({"created": ["/tasks/never.md"]}),
            ),
        )
        .write(
            "loops/a/runs/lost-changed.json",
            &run(
                "/loops/a.md",
                SOME_BLOB,
                started,
                &json!({"changed": ["/tasks/never.md"]}),
            ),
        );
    assert_eq!(
        board.checked("/loops/a/runs/"),
        codes(&[
            ("/loops/a/runs/fine", None),
            ("/loops/a/runs/lost-loop", DANGLING),
            ("/loops/a/runs/lost-created", DANGLING),
            ("/loops/a/runs/lost-changed", DANGLING),
        ])
    );
}

#[test]
fn list_says_a_loop_is_stale_only_after_14_days_for_daily_and_45_for_weekly_or_monthly() {
    let board = board();
    for (name, cadence, days) in [
        ("daily-14", "daily", 14),
        ("daily-15", "daily", 15),
        ("weekly-45", "weekly", 45),
        ("weekly-46", "weekly", 46),
        ("monthly-45", "monthly", 45),
        ("monthly-46", "monthly", 46),
    ] {
        board.write(
            &format!("loops/{name}.md"),
            &looped(cadence, &days_ago(days), &json!({})),
        );
    }
    for (name, stale) in [
        ("daily-14", false),
        ("daily-15", true),
        ("weekly-45", false),
        ("weekly-46", true),
        ("monthly-45", false),
        ("monthly-46", true),
    ] {
        let row = listed(&board, &format!("/loops/{name}.md"));
        assert_eq!(row["stale"], stale, "{row}");
    }
}

#[test]
fn list_says_a_loop_is_due_once_its_latest_run_is_one_cadence_old_and_not_before() {
    let board = board();
    let today = days_ago(0);
    let cases = [
        ("daily-day", "daily", DAY),
        ("daily-under", "daily", DAY - 120),
        ("weekly-week", "weekly", 7 * DAY),
        ("weekly-under", "weekly", 7 * DAY - 120),
        ("monthly-month", "monthly", 30 * DAY),
        ("monthly-under", "monthly", 30 * DAY - 120),
    ];
    for (name, cadence, age) in cases {
        let path = format!("/loops/{name}.md");
        board
            .write(
                &format!("loops/{name}.md"),
                &looped(cadence, &today, &json!({})),
            )
            .write(
                &format!("loops/{name}/runs/older.json"),
                &run(&path, SOME_BLOB, &ago(age + 10 * DAY), &json!({})),
            )
            .write(
                &format!("loops/{name}/runs/latest.json"),
                &run(
                    &path,
                    SOME_BLOB,
                    &ago(age),
                    &json!({"outcome": "partial", "note": "Half."}),
                ),
            );
    }
    board
        .write("loops/never.md", &looped("daily", &today, &json!({})))
        .write(
            "loops/retired.md",
            &looped("daily", &today, &json!({"status": "retired"})),
        );
    for (name, due) in [
        ("daily-day", true),
        ("daily-under", false),
        ("weekly-week", true),
        ("weekly-under", false),
        ("monthly-month", true),
        ("monthly-under", false),
        ("never", true),
        ("retired", false),
    ] {
        let row = listed(&board, &format!("/loops/{name}.md"));
        assert_eq!(row["due"], due, "{row}");
    }
    let row = listed(&board, "/loops/daily-day.md");
    assert_eq!(row["latest"]["path"], "/loops/daily-day/runs/latest");
    assert_eq!(row["latest"]["outcome"], "partial");
    assert_eq!(row["latest"]["finished"], Value::Null);
    assert_eq!(listed(&board, "/loops/never.md")["latest"], Value::Null);
}

#[test]
fn list_answers_from_a_warm_index_as_from_a_cold_one_after_a_run_is_written() {
    let board = board();
    board.write("loops/a.md", &looped("daily", &days_ago(0), &json!({})));
    let before = board.call("loops.list", &[]);
    board.write(
        "loops/a/runs/r.json",
        &run("/loops/a.md", SOME_BLOB, &ago(60), &json!({})),
    );
    let warm = board.answer("loops.list", &[], false);
    assert_ne!(warm, before, "the change is seen");
    assert_eq!(warm, board.answer("loops.list", &[], true));
}

#[test]
fn show_gives_the_blob_board_get_gives_with_the_text_and_latest_run() {
    let board = board();
    let text = looped("weekly", "2026-12-15", &json!({}));
    board.write("loops/review/weekly.md", &text).write(
        "loops/review/runs/r.json",
        &run(
            "/loops/review/weekly.md",
            SOME_BLOB,
            "2026-12-15T07:00:00Z",
            &json!({"finished": "2026-12-15T07:20:00Z"}),
        ),
    );
    for flag in ["/loops/review/weekly.md", "/loops/review/weekly"] {
        let shown = board.call("loops.show", &["--loop", flag]);
        assert_eq!(shown["path"], "/loops/review/weekly.md");
        assert_eq!(shown["blob"], blob(&board, "/loops/review/weekly.md"));
        assert_eq!(shown["text"], text);
        assert_eq!(shown["cadence"], "weekly");
        assert_eq!(
            shown["latest"],
            json!({
                "path": "/loops/review/runs/r",
                "started": "2026-12-15T07:00:00Z",
                "finished": "2026-12-15T07:20:00Z",
                "outcome": "done",
            })
        );
    }
}

#[test]
fn show_refuses_a_path_with_nothing_there_or_with_no_loop_and_shows_a_loop() {
    let board = board();
    board
        .write("loops/a.md", &looped("weekly", "2026-12-15", &json!({})))
        .write("notes/plain.md", "No type.\n");
    let missing = board.refusal("loops.show", &["--loop", "/loops/gone.md"]);
    assert_eq!(missing["code"], "loops::show::not_found", "{missing}");
    let plain = board.refusal("loops.show", &["--loop", "/notes/plain.md"]);
    assert_eq!(plain["code"], "loops::show::not_a_loop", "{plain}");
    assert_eq!(
        board.call("loops.show", &["--loop", "/loops/a.md"])["path"],
        "/loops/a.md"
    );
}

#[test]
fn check_reports_a_loop_whose_path_names_another_cadence_and_passes_one_that_matches() {
    let board = board();
    board
        .write(
            "loops/review/weekly.md",
            &looped("weekly", "2026-12-15", &json!({})),
        )
        .write(
            "loops/review/daily.md",
            &looped("weekly", "2026-12-15", &json!({})),
        )
        .write(
            "loops/plain.md",
            &looped("monthly", "2026-12-15", &json!({})),
        );
    assert_eq!(
        board.call("loops.check", &[]),
        json!({"findings": [{
            "path": "/loops/review/daily.md",
            "code": "loops::loop::cadence_mismatch",
            "says": "/loops/review/daily.md names the cadence daily in its path, but its cadence is weekly",
            "hint": "move the loop to /loops/<name>/weekly.md, or set its cadence to daily",
        }]})
    );
    board.delete("loops/review/daily.md");
    assert_eq!(board.call("loops.check", &[]), json!({"findings": []}));
}

#[test]
fn check_passes_a_run_that_read_the_current_or_a_committed_version_and_reports_one_that_read_neither()
 {
    let board = board();
    board.write("loops/a.md", &looped("weekly", "2026-12-01", &json!({})));
    let current = blob(&board, "/loops/a.md");
    board.write(
        "loops/a/runs/now.json",
        &run("/loops/a.md", &current, "2026-12-01T07:00:00Z", &json!({})),
    );
    assert_eq!(
        board.call("loops.check", &[]),
        json!({"findings": []}),
        "an uncommitted loop's current blob is a version of it"
    );
    board.committing();
    // A longer file, so git's index never takes the rewrite, made in the
    // same second at the same size, for the committed version.
    let longer = json!({"runs_by": "a scheduled task, Mondays"});
    board.write("loops/a.md", &looped("weekly", "2026-12-15", &longer));
    board.committing();
    let newer = blob(&board, "/loops/a.md");
    assert_ne!(newer, current);
    board
        .write(
            "loops/a/runs/later.json",
            &run("/loops/a.md", &newer, "2026-12-15T07:00:00Z", &json!({})),
        )
        .write(
            "loops/a/runs/forged.json",
            &run("/loops/a.md", SOME_BLOB, "2026-12-15T08:00:00Z", &json!({})),
        );
    assert_eq!(
        board.call("loops.check", &[]),
        json!({"findings": [{
            "path": "/loops/a/runs/forged",
            "code": "loops::run::unknown_revision",
            "says": format!("/loops/a/runs/forged names the loop blob {SOME_BLOB}, which is no version of /loops/a.md"),
            "hint": "set the run's loop_blob to the blob `board loops show /loops/a.md` gives",
        }]})
    );
}

#[test]
fn check_refuses_to_judge_a_run_s_blob_when_the_loop_s_history_is_cut_short_before_it() {
    let board = board();
    board.write("loops/a.md", &looped("weekly", "2026-12-01", &json!({})));
    board.committing();
    let older = blob(&board, "/loops/a.md");
    let longer = json!({"runs_by": "a scheduled task, Mondays"});
    board.write("loops/a.md", &looped("weekly", "2026-12-15", &longer));
    let newer = blob(&board, "/loops/a.md");
    board
        .write(
            "loops/a/runs/old.json",
            &run("/loops/a.md", &older, "2026-12-01T07:00:00Z", &json!({})),
        )
        .write(
            "loops/a/runs/new.json",
            &run("/loops/a.md", &newer, "2026-12-15T07:00:00Z", &json!({})),
        );
    board.committing();
    assert_eq!(
        board.call("loops.check", &[]),
        json!({"findings": []}),
        "the whole history holds both versions"
    );
    // The commit that wrote the newer version becomes shallow, so the walk
    // ends there and never reaches the older version.
    let log = board.json(&["log", "/loops/a.md"]);
    let cut = log["data"][0]["commit"].as_str().unwrap().to_owned();
    board.write(".git/shallow", &format!("{cut}\n"));
    let refused = board.refusal("loops.check", &[]);
    assert_eq!(
        refused["code"], "loops::check::history_cut_short",
        "{refused}"
    );
    assert_eq!(
        refused["message"],
        format!(
            "board log stopped before the start of the history of /loops/a.md, so the loops check cannot tell whether the loop blob {older} that /loops/a/runs/old names is a version of it"
        )
    );
    let fields = &refused["fields"];
    assert_eq!(fields["loop"], "/loops/a.md", "{refused}");
    assert_eq!(fields["run"], "/loops/a/runs/old", "{refused}");
    assert_eq!(fields["loop_blob"], older, "{refused}");
}

#[test]
fn board_check_lists_a_cadence_mismatch_and_an_unknown_revision_and_exits_1() {
    let board = board();
    board
        .write(
            "loops/review/daily.md",
            &looped("weekly", "2026-12-15", &json!({})),
        )
        .write("loops/a.md", &looped("weekly", "2026-12-15", &json!({})))
        .write(
            "loops/a/runs/forged.json",
            &run("/loops/a.md", SOME_BLOB, "2026-12-15T08:00:00Z", &json!({})),
        );
    board.committing();
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    assert_eq!(report["schema"], "board/check-report/v3", "{report}");
    let findings: Vec<(&str, &str, &str)> = (report["data"].as_array().unwrap().iter())
        .filter(|item| item["kind"] == "finding")
        .map(|item| {
            let field = |name: &str| item[name].as_str().unwrap();
            (field("plugin"), field("code"), field("path"))
        })
        .collect();
    assert_eq!(
        findings,
        [
            (
                "loops",
                "loops::loop::cadence_mismatch",
                "/loops/review/daily.md"
            ),
            (
                "loops",
                "loops::run::unknown_revision",
                "/loops/a/runs/forged"
            ),
        ]
    );
    let summary = &report["summary"];
    assert_eq!(summary["findings"], 2, "{report}");
    assert_eq!(summary["plugins_failed"], 0, "{report}");
    let shown = board.run(&["check"]);
    assert_eq!(shown.code, 1);
    let stdout = text(&shown.stdout);
    assert!(
        stdout.contains(
            "finding loops::loop::cadence_mismatch /loops/review/daily.md /loops/review/daily.md names the cadence daily in its path, but its cadence is weekly\n"
        ),
        "{stdout}"
    );
    let stderr = text(&shown.stderr);
    assert!(
        stderr.contains(
            "hint: /loops/a/runs/forged: set the run's loop_blob to the blob `board loops show /loops/a.md` gives"
        ),
        "{stderr}"
    );
    // Fixed, the board checks clean.
    board.delete("loops/review/daily.md");
    board.delete("loops/a/runs/forged.json");
    let clean = board.run(&["check"]);
    assert_eq!(clean.code, 0, "{}", text(&clean.stdout));
}

#[test]
fn check_may_run_300_seconds_for_its_board_logs_and_list_and_show_30() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/loops");
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("plugin.json")).unwrap()).unwrap();
    let timeouts: BTreeMap<&str, &Value> = (manifest["capabilities"].as_array().unwrap().iter())
        .map(|capability| (capability["name"].as_str().unwrap(), &capability["timeout"]))
        .collect();
    assert_eq!(
        timeouts,
        BTreeMap::from([
            ("check", &json!(300)),
            ("list", &json!(30)),
            ("show", &json!(30))
        ])
    );
}

#[test]
fn the_manifest_description_is_the_skill_description() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/loops");
    let manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("plugin.json")).unwrap()).unwrap();
    let skill = std::fs::read_to_string(root.join("SKILL.md")).unwrap();
    let description = manifest["description"].as_str().unwrap();
    assert!(
        skill.contains(&format!("description: '{description}'")),
        "{skill}"
    );
}
