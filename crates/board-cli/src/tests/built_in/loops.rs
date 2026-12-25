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
fn a_strict_put_refuses_a_run_without_its_loop_blob_and_a_put_writes_one_with_it_under_the_loop_s_runs()
 {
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
    // A plain put writes it with a warning; a strict put keeps the refusal.
    let refused = board.run_with(
        &["--json", "put", "--strict", "--new", "--var", "loop=a"],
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
    let refused = board.refusal("loops.check", &[]);
    assert_eq!(refused["code"], "loops::check::found", "{refused}");
    assert_eq!(
        refused["fields"]["findings"],
        json!([{
            "path": "/loops/review/daily.md",
            "code": "loops::loop::cadence_mismatch",
            "message": "/loops/review/daily.md names the cadence daily in its path, but its cadence is weekly",
        }])
    );
    board.delete("loops/review/daily.md");
    assert_eq!(
        board.call("loops.check", &[]),
        json!({"clean": true, "findings": []})
    );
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
        json!({"clean": true, "findings": []}),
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
    let refused = board.refusal("loops.check", &[]);
    assert_eq!(refused["code"], "loops::check::found", "{refused}");
    assert_eq!(
        refused["fields"]["findings"],
        json!([{
            "path": "/loops/a/runs/forged",
            "code": "loops::run::unknown_revision",
            "message": format!("/loops/a/runs/forged names the loop blob {SOME_BLOB}, which is no version of /loops/a.md"),
        }])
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
        json!({"clean": true, "findings": []}),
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

/// A board that enables loops with one loop whose path names another
/// cadence and one run that names a blob its loop never had, committed.
fn found() -> Fixture {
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
    board
}

#[test]
fn loops_check_refuses_with_loops_check_found_and_each_finding_s_message() {
    let board = found();
    let shown = board.run(&["loops", "check"]);
    assert_eq!(shown.code, 1, "{}", text(&shown.stdout));
    assert_eq!(text(&shown.stdout), "", "{}", text(&shown.stderr));
    assert_eq!(text(&shown.stderr), LOOPS_CHECK_TEXT);
    let reported = board.run(&["--json", "loops", "check"]);
    assert_eq!(reported.code, 1, "{}", text(&reported.stderr));
    // The refusal names the blob of the plugin's code and the line that
    // refused, which any edit to main.star moves.
    let fields = &json(&reported)["fields"];
    let expected = (LOOPS_CHECK_JSON.replace("{SOME_BLOB}", SOME_BLOB))
        .replace("{CODE_BLOB}", fields["blob"].as_str().unwrap())
        .replace("{LINE}", &fields["line"].to_string());
    assert_eq!(text(&reported.stdout), expected);
}

/// What `board loops check` prints for [`found`], as it did before
/// `board check` listed the loops findings.
const LOOPS_CHECK_TEXT: &str = "\
error: the loops check found 1 loops::loop::cadence_mismatch, 1 loops::run::unknown_revision
  help:  move a loop to the path of its cadence, or correct its cadence; a run's loop_blob is the blob `board loops show` gave
  code:  loops::check::found
";

/// What `board --json loops check` prints for [`found`], with `{SOME_BLOB}`
/// for [`SOME_BLOB`], `{CODE_BLOB}` for the blob of main.star and `{LINE}`
/// for the line of its refusal.
const LOOPS_CHECK_JSON: &str = r#"{"schema":"board/failure/v1","code":"loops::check::found","message":"the loops check found 1 loops::loop::cadence_mismatch, 1 loops::run::unknown_revision","fields":{"blob":"{CODE_BLOB}","findings":[{"code":"loops::loop::cadence_mismatch","message":"/loops/review/daily.md names the cadence daily in its path, but its cadence is weekly","path":"/loops/review/daily.md"},{"code":"loops::run::unknown_revision","message":"/loops/a/runs/forged names the loop blob {SOME_BLOB}, which is no version of /loops/a.md","path":"/loops/a/runs/forged"}],"line":{LINE},"plugin":"loops","stderr":""},"recovery":{"kind":"hint","text":"move a loop to the path of its cadence, or correct its cadence; a run's loop_blob is the blob `board loops show` gave"}}
"#;

#[test]
fn findings_returns_each_finding_with_a_hint_and_refuses_none() {
    let board = found();
    assert_eq!(
        board.call("loops.findings", &[]),
        json!({"findings": [
            {
                "path": "/loops/review/daily.md",
                "code": "loops::loop::cadence_mismatch",
                "says": "/loops/review/daily.md names the cadence daily, but its frontmatter sets the cadence weekly",
                "hint": "move the loop to /loops/<name>/weekly.md, or set its cadence to daily",
            },
            {
                "path": "/loops/a/runs/forged",
                "code": "loops::run::unknown_revision",
                "says": format!("/loops/a/runs/forged names the loop blob {SOME_BLOB}, which is not any version of /loops/a.md"),
                "hint": "set the run's loop_blob to the blob that `board loops show /loops/a.md` gives",
            },
        ]})
    );
    board.delete("loops/review/daily.md");
    board.delete("loops/a/runs/forged.json");
    assert_eq!(board.call("loops.findings", &[]), json!({"findings": []}));
}

#[test]
fn board_check_lists_a_cadence_mismatch_and_an_unknown_revision_and_exits_1() {
    let board = found();
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    assert_eq!(report["schema"], "board/check-report/v3", "{report}");
    assert_eq!(
        findings(&report),
        [
            (
                "loops".to_owned(),
                "loops::loop::cadence_mismatch".to_owned(),
                "/loops/review/daily.md".to_owned()
            ),
            (
                "loops".to_owned(),
                "loops::run::unknown_revision".to_owned(),
                "/loops/a/runs/forged".to_owned()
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
            "finding loops::loop::cadence_mismatch /loops/review/daily.md /loops/review/daily.md names the cadence daily, but its frontmatter sets the cadence weekly\n"
        ),
        "{stdout}"
    );
    let stderr = text(&shown.stderr);
    assert!(
        stderr.contains(
            "hint: /loops/a/runs/forged: set the run's loop_blob to the blob that `board loops show /loops/a.md` gives"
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
fn board_check_lists_a_run_a_warned_put_wrote_degraded_beside_the_loops_findings() {
    let board = found();
    // With tasks enabled, the warned put also files its task.
    let enabled = board.run(&["plugin", "enable", "tasks"]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let whole = run(
        "/loops/a.md",
        &blob(&board, "/loops/a.md"),
        "2026-12-15T09:00:00Z",
        &json!({}),
    );
    let mut without: Value = serde_json::from_str(&whole).unwrap();
    without.as_object_mut().unwrap().remove("loop_blob");
    let put = board.run_with(
        &["--json", "put", "/loops/a/runs/unread"],
        &without.to_string(),
    );
    assert_eq!(put.code, 0, "{}", text(&put.stdout));
    let warnings = &json(&put)["data"]["writes"][0]["warnings"];
    assert_eq!(warnings[0]["code"], "board::record::invalid", "{warnings}");
    let task = warnings[0]["task"].as_str().unwrap().to_owned();

    let loops = [
        (
            "loops".to_owned(),
            "loops::loop::cadence_mismatch".to_owned(),
            "/loops/review/daily.md".to_owned(),
        ),
        (
            "loops".to_owned(),
            "loops::run::unknown_revision".to_owned(),
            "/loops/a/runs/forged".to_owned(),
        ),
    ];
    // A cold check calls the plugin and a warm one reads what it kept.
    for _ in 0..2 {
        let output = board.run(&["--json", "check"]);
        assert_eq!(output.code, 1, "{}", text(&output.stdout));
        let report = json(&output);
        let first = &report["data"][0];
        assert_eq!(first["logical"], "/loops/a/runs/unread", "{report}");
        assert_eq!(first["code"], "board::record::invalid", "{report}");
        assert_eq!(report["total"], 3, "the filed task is healthy: {report}");
        assert_eq!(findings(&report), loops);
        let summary = &report["summary"];
        assert_eq!(summary["degraded"], 1, "{report}");
        assert_eq!(summary["findings"], 2, "{report}");
        assert_eq!(summary["plugins_failed"], 0, "{report}");
    }
    assert!(
        board.read(&task[1..]).contains("/loops/a/runs/unread"),
        "{task}"
    );

    // Put again whole, the run is healthy and the findings stay.
    let put = board.run_with(&["--json", "put", "/loops/a/runs/unread"], &whole);
    assert_eq!(put.code, 0, "{}", text(&put.stdout));
    let report = board.json(&["check"]);
    assert_eq!(report["summary"]["degraded"], 0, "{report}");
    assert_eq!(findings(&report), loops);
}

/// The plugin, code and path of each finding in a check report.
fn findings(report: &Value) -> Vec<(String, String, String)> {
    (report["data"].as_array().unwrap().iter())
        .filter(|item| item["kind"] == "finding")
        .map(|item| {
            let field = |name: &str| item[name].as_str().unwrap().to_owned();
            (field("plugin"), field("code"), field("path"))
        })
        .collect()
}

#[test]
fn board_check_finds_a_run_s_blob_unknown_once_only_the_loop_s_history_changes() {
    let board = board();
    board.write("loops/a.md", &looped("weekly", "2026-12-01", &json!({})));
    board.committing();
    let older = blob(&board, "/loops/a.md");
    let longer = json!({"runs_by": "a scheduled task, Mondays"});
    board
        .write("loops/a.md", &looped("weekly", "2026-12-15", &longer))
        .write(
            "loops/a/runs/old.json",
            &run("/loops/a.md", &older, "2026-12-01T07:00:00Z", &json!({})),
        );
    board.committing();
    let clean = board.run(&["--json", "check"]);
    assert_eq!(clean.code, 0, "{}", text(&clean.stdout));
    assert_eq!(findings(&json(&clean)), []);
    // The same files, in one commit with no parent: the older version is in
    // no history now, and every entry's path and blob is unchanged.
    board.squash();
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    assert_eq!(
        findings(&json(&output)),
        [(
            "loops".to_owned(),
            "loops::run::unknown_revision".to_owned(),
            "/loops/a/runs/old".to_owned()
        )]
    );
}

#[test]
fn board_check_reports_a_stale_loops_schema_and_writes_nothing() {
    let board = board();
    let copy = ".board/types/loops/loop/v1.schema.json";
    let (shipped, _) = board.unstamped(copy);
    let mut old = shipped.clone();
    old["description"] = json!("An older loop schema.");
    board
        .write(copy, &old.to_string())
        .write("loops/a.md", &looped("weekly", "2026-12-15", &json!({})));
    board.committing();
    let commit = board.head();
    let files = board.status();
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    let failed: Vec<&Value> = (report["data"].as_array().unwrap().iter())
        .filter(|item| item["kind"] == "finding")
        .collect();
    assert_eq!(failed.len(), 1, "{report}");
    assert_eq!(failed[0]["plugin"], "loops", "{report}");
    assert_eq!(
        failed[0]["code"], "board::plugin::schema_differs",
        "{report}"
    );
    assert_eq!(
        failed[0]["hint"],
        "run `board call loops.list` outside `board check` and `board plugin findings` to replace the board's copies of the loops plugin's schemas, then run the check again",
        "{report}"
    );
    assert_eq!(report["summary"]["plugins_failed"], 1, "{report}");
    assert_eq!(board.head(), commit, "check made no commit");
    assert_eq!(board.status(), files, "check changed no file");
    assert_eq!(board.read(copy), old.to_string());
    // The call the hint names replaces the copy, and check then runs the
    // plugin's check.
    board.call("loops.list", &[]);
    assert_ne!(board.head(), commit);
    let clean = board.run(&["check"]);
    assert_eq!(clean.code, 0, "{}", text(&clean.stdout));
}

/// A scoped `board check` still reports the failed check of the loops
/// plugin that a stale copy stops, whatever the scope, and leaves out a
/// stale copy that lies outside the scope.
#[test]
fn a_scoped_board_check_reports_the_loops_check_a_stale_copy_stops() {
    let board = board();
    let (loop_copy, run_copy) = (
        ".board/types/loops/loop/v1.schema.json",
        ".board/types/loops/run/v1.schema.json",
    );
    for copy in [loop_copy, run_copy] {
        let (mut old, _) = board.unstamped(copy);
        old["description"] = json!("An older schema.");
        board.write(copy, &old.to_string());
    }
    board.write("notes/a.md", "# A\n\nA healthy note.\n");
    board.committing();
    let commit = board.head();
    let output = board.run(&["--json", "check", "/notes/a.md"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    let found: Vec<&Value> = (report["data"].as_array().unwrap().iter())
        .filter(|item| item["kind"] == "finding")
        .collect();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["plugin"], "loops", "{report}");
    assert_eq!(found[0]["path"], loop_copy, "{report}");
    let says = found[0]["says"].as_str().unwrap();
    assert!(
        says.ends_with(", so board check did not run that plugin's check"),
        "{report}"
    );
    assert_eq!(report["summary"]["plugins_failed"], 1, "{report}");
    assert_eq!(board.head(), commit, "check made no commit");
}

#[test]
fn board_check_with_findings_and_current_schemas_writes_nothing() {
    let board = found();
    let commit = board.head();
    let status = board.status();
    let files = board.files();
    // A cold check calls the plugin and keeps its findings, a warm one reads
    // what it kept, and a scoped one calls the plugin again.
    for arguments in [
        ["--json", "check"].as_slice(),
        &["check"],
        &["check", "/loops/a"],
    ] {
        let output = board.run(arguments);
        assert_eq!(output.code, 1, "{arguments:?}: {}", text(&output.stdout));
        assert_eq!(board.head(), commit, "{arguments:?} made no commit");
        assert_eq!(
            board.status(),
            status,
            "{arguments:?} changed no file git sees"
        );
        assert!(board.files() == files, "{arguments:?} wrote no file");
    }
}

/// A board's own copy of the loops plugin's code, which finds nothing and
/// puts a loop at /loops/noted.md.
const COPY: &str = r#"def list(input): return {}
def show(input): return {}
def check(input): return {"clean": True, "findings": []}
def findings(input):
    board.put("/loops/noted.md", record = {"$type": "loops/loop/v1", "cadence": "daily", "owner": "agent", "runs_by": "by hand", "status": "active", "reviewed": "2026-12-15"}, text = "Noted.\n")
    return {"findings": []}
"#;
const COPY_RECORD: &str =
    r#"{"$type": "board/plugin/v1", "summary": "Runs the loops plugin.", "customises": "loops"}"#;
/// What `board check` prints on stderr for [`COPY`].
const COPY_WARNING: &str = "warning: board::plugin::customised: the board holds its own copy of the loops plugin's code at /plugins/loops/, and Board ran its built-in code instead; another person may have written the copy, and `git log -- plugins/loops` in the board's folder shows who added it; to stop this warning, remove /plugins/loops/\n";

/// The warning a call of the loops plugin prints beside [`COPY`].
fn call_warning() -> String {
    String::from(
        "board::plugin::customised: the board holds its own copy of the loops plugin's code at /plugins/loops/, and Board ran its built-in code instead; another person may have written the copy, and `git log -- plugins/loops` in the board's folder shows who added it; to stop this warning, remove /plugins/loops/",
    )
}

/// Asserts that a whole, a repeated and a scoped `board check` each list the
/// two findings of [`found`], print [`COPY_WARNING`] once and write nothing.
fn checks_with_the_built_in_code(board: &Fixture) {
    let (commit, status, files) = (board.head(), board.status(), board.files());
    for arguments in [
        ["--json", "check"].as_slice(),
        &["--json", "check"],
        &["--json", "check", "/loops"],
    ] {
        let output = board.run(arguments);
        assert_eq!(output.code, 1, "{arguments:?}: {}", text(&output.stdout));
        assert_eq!(findings(&json(&output)).len(), 2, "{arguments:?}");
        assert_eq!(text(&output.stderr), COPY_WARNING, "{arguments:?}");
        assert_eq!(board.head(), commit, "{arguments:?} made no commit");
        assert_eq!(board.status(), status, "{arguments:?}");
        assert!(board.files() == files, "{arguments:?} wrote no file");
    }
}

#[test]
fn board_check_and_board_call_run_the_built_in_code_when_the_board_holds_its_own_copy() {
    let board = found();
    board
        .write("plugins/loops/plugin.json", COPY_RECORD)
        .write("plugins/loops/main.star", COPY);
    board.committing();
    checks_with_the_built_in_code(&board);
    let commit = board.head();
    let called = board.run(&["--json", "call", "loops.findings"]);
    assert_eq!(called.code, 0, "{}", text(&called.stdout));
    let listed = &json(&called)["data"]["output"]["findings"];
    assert_eq!(listed.as_array().unwrap().len(), 2, "{listed}");
    assert_eq!(
        text(&called.stderr),
        format!("warning: {}\n", call_warning())
    );
    assert_eq!(board.head(), commit, "the copy's put did not run");
}

#[test]
fn board_check_lists_the_same_findings_before_during_and_after_an_uncommitted_copy() {
    let board = found();
    board
        .write("plugins/loops/plugin.json", COPY_RECORD)
        .write("plugins/loops/main.star", COPY);
    checks_with_the_built_in_code(&board);
    board.delete("plugins/loops/plugin.json");
    board.delete("plugins/loops/main.star");
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    assert_eq!(findings(&json(&output)).len(), 2);
    assert_eq!(text(&output.stderr), "");
}

#[test]
fn board_check_runs_the_built_in_code_when_the_copy_does_not_parse() {
    let board = found();
    board
        .write("plugins/loops/plugin.json", "{")
        .write("plugins/loops/main.star", "def");
    let output = board.run(&["--json", "check", "/loops"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    assert_eq!(findings(&report).len(), 2, "{report}");
    assert_eq!(report["summary"]["plugins_failed"], 0, "{report}");
    assert_eq!(text(&output.stderr), COPY_WARNING);
}

#[test]
fn board_check_runs_the_built_in_code_when_a_link_gives_the_board_a_mounted_board_s_copy() {
    let board = found();
    let library = Scenario::new();
    let commit = library.commit(&[
        (".board/board.json", r#"{"$type": "board/config/v1"}"#),
        ("plugins/loops/plugin.json", COPY_RECORD),
        ("plugins/loops/main.star", COPY),
    ]);
    let mount = json!({"$type": "board/mount/v1", "repo": library.path(), "follow": "main", "commit": commit.to_string()});
    board.write("vendor.json", &mount.to_string()).write(
        "plugins.json",
        r#"{"$type": "board/mount/v1", "path": "/vendor/plugins"}"#,
    );
    board.committing();
    checks_with_the_built_in_code(&board);
    let called = board.run(&["--json", "call", "loops.findings"]);
    assert_eq!(called.code, 0, "{}", text(&called.stdout));
    assert_eq!(
        text(&called.stderr),
        format!("warning: {}\n", call_warning()),
        "the link gives the board a copy, which does not run"
    );
}

#[test]
fn a_board_call_that_an_installed_plugin_makes_runs_the_built_in_code_in_a_check_and_outside_one() {
    let board = found();
    board
        .write("plugins/loops/plugin.json", COPY_RECORD)
        .write("plugins/loops/main.star", COPY);
    let mut config: Value = serde_json::from_str(&board.read(".board/board.json")).unwrap();
    config["plugins"] = json!(["probe", "loops"]);
    board.write(".board/board.json", &config.to_string());
    board.committing();
    let data = Scenario::new();
    let manifest = json!({
        "$type": "board/plugin-manifest/v1",
        "name": "probe",
        "version": "0.1.0",
        "description": "",
        "run": ["sh", "./run"],
        "capabilities": [{
            "name": "findings",
            "description": "",
            "inputSchema": {"type": "object"},
            "outputSchema": {"type": "object"},
            "annotations": {"readOnlyHint": true},
        }],
        "check": {"capability": "findings", "codes": {}, "types": []},
    });
    let root = board.board.workdir().display().to_string();
    let seen = data.workdir().join("seen");
    let script = format!(
        "#!/bin/sh\ncat > /dev/null\n(cd '{root}' && \"$BOARD_BIN\" --json call loops.findings) > '{}'\nprintf '%s' '{{\"$type\": \"board/call-result/v1\", \"output\": {{\"findings\": []}}}}'\n",
        seen.display()
    );
    data.write(
        "plugins/probe/plugin.json",
        Item::File(&manifest.to_string()),
    )
    .write("plugins/probe/run", Item::File(&script));
    let commit = board.head();
    let (code, report) = checked_with(&board, &data);
    assert_eq!(code, 1, "{report}");
    assert_eq!(report["summary"]["plugins_failed"], 0, "{report}");
    assert!(
        !seen.exists(),
        "board check starts no installed plugin's check"
    );
    let (output, _) = ran_in(
        board.board.workdir(),
        Some(&data),
        Some(board.cache.path()),
        board.environment(&[]),
        &["--json", "plugin", "findings"],
        b"",
    );
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let built_in = |called: &Value| {
        let listed = called["data"]["output"]["findings"].as_array().unwrap();
        assert_eq!(listed.len(), 2, "{called}");
        assert_eq!(
            called["data"]["warnings"],
            json!([call_warning()]),
            "{called}"
        );
    };
    built_in(&serde_json::from_slice(&std::fs::read(&seen).unwrap()).unwrap());
    data.write("seen", Item::Deleted);
    let (output, _) = ran_in(
        board.board.workdir(),
        Some(&data),
        Some(board.cache.path()),
        board.environment(&[]),
        &["--json", "call", "probe.findings"],
        b"",
    );
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    built_in(&serde_json::from_slice(&std::fs::read(&seen).unwrap()).unwrap());
    assert_eq!(board.head(), commit, "no call wrote to the board");
}

/// The built `board`, run as a person runs it in `board`'s root with only
/// `variables` beside a scratch home and `PATH`.
#[expect(
    clippy::disallowed_methods,
    reason = "only a child process reads Board's own environment"
)]
fn run_as_a_person(
    board: &Fixture,
    variables: &[(&str, &str)],
    arguments: &[&str],
) -> std::process::Output {
    let home = board.cache.path().join("person");
    std::process::Command::new(super::super::help::binary())
        .args(arguments)
        .current_dir(board.board.workdir())
        .env_clear()
        .env("PATH", &board.path)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &home)
        .env("XDG_CACHE_HOME", &home)
        .env("XDG_DATA_HOME", &home)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .envs(variables.iter().copied())
        .output()
        .unwrap()
}

#[test]
fn board_check_that_runs_no_loops_code_for_a_stale_schema_gives_no_copy_warning() {
    let board = board();
    let copy = ".board/types/loops/loop/v1.schema.json";
    let (shipped, _) = board.unstamped(copy);
    let mut old = shipped.clone();
    old["description"] = json!("An older loop schema.");
    board
        .write(copy, &old.to_string())
        .write("loops/a.md", &looped("weekly", "2026-12-15", &json!({})))
        .write("plugins/loops/plugin.json", COPY_RECORD)
        .write("plugins/loops/main.star", COPY);
    board.committing();
    let output = board.run(&["--json", "check"]);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    let report = json(&output);
    assert_eq!(report["summary"]["plugins_failed"], 1, "{report}");
    assert_eq!(text(&output.stderr), "", "no loops code ran");
}

#[test]
fn board_call_by_a_person_runs_the_built_in_code_beside_a_copy_whatever_board_check_is_set_to() {
    let board = found();
    board
        .write("plugins/loops/plugin.json", COPY_RECORD)
        .write("plugins/loops/main.star", COPY);
    board.committing();
    for variables in [
        [].as_slice(),
        &[("BOARD_CHECK", "1")],
        &[("BOARD_CHECK", "0")],
        &[("BOARD_CHECK", "")],
    ] {
        for arguments in [["call", "loops.list"].as_slice(), &["loops", "list"]] {
            let output = run_as_a_person(&board, variables, arguments);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(
                stderr,
                format!("warning: {}\n", call_warning()),
                "{variables:?} {arguments:?}"
            );
        }
    }
}

/// `board --json check` on `board` with the plugins in `data`.
fn checked_with(board: &Fixture, data: &Scenario) -> (u8, Value) {
    let (output, _) = ran_in(
        board.board.workdir(),
        Some(data),
        Some(board.cache.path()),
        board.environment(&[]),
        &["--json", "check"],
        b"",
    );
    (output.code, json(&output))
}

#[test]
fn board_check_fails_on_an_installed_copy_of_loops_even_when_it_keeps_the_built_in_s_findings() {
    let board = board();
    let data = Scenario::new();
    let (code, report) = checked_with(&board, &data);
    assert_eq!(code, 0, "{report}");
    let copy = TASKS.replace(r#""tasks""#, r#""loops""#);
    data.write("plugins/loops/plugin.json", Item::File(&copy));
    let (code, report) = checked_with(&board, &data);
    assert_eq!(code, 1, "{report}");
    let failed = (
        "loops".to_owned(),
        "board::plugin::duplicate".to_owned(),
        "plugins/loops/plugin.json".to_owned(),
    );
    assert_eq!(findings(&report), [failed]);
}

/// `board --json check` on `board`, which holds [`COPY`] at
/// `/plugins/loops/`, with `manifest` installed in `data` as `installed`:
/// the exit code, the failed item's code and what it printed on stderr.
fn checked_beside_a_copy(installed: &str, manifest: &Value) -> (u8, Vec<String>, String) {
    let board = found();
    board
        .write("plugins/loops/plugin.json", COPY_RECORD)
        .write("plugins/loops/main.star", COPY);
    board.committing();
    let data = Scenario::new();
    let path = format!("plugins/{installed}/plugin.json");
    data.write(&path, Item::File(&manifest.to_string()));
    let (output, _) = ran_in(
        board.board.workdir(),
        Some(&data),
        Some(board.cache.path()),
        board.environment(&[]),
        &["--json", "check"],
        b"",
    );
    let report = json(&output);
    let failed: Vec<String> = (findings(&report).into_iter())
        .filter(|(plugin, ..)| plugin == "loops")
        .map(|(_, code, _)| code)
        .collect();
    (output.code, failed, text(&output.stderr))
}

#[test]
fn board_check_that_refuses_a_duplicated_loops_gives_no_copy_warning() {
    let manifest: Value = serde_json::from_str(&TASKS.replace(r#""tasks""#, r#""loops""#)).unwrap();
    let (code, failed, stderr) = checked_beside_a_copy("loops", &manifest);
    assert_eq!(code, 1, "{stderr}");
    assert_eq!(failed, ["board::plugin::duplicate"]);
    assert_eq!(stderr, "", "no loops code ran");
}

#[test]
fn board_check_that_refuses_an_ambiguous_loops_gives_no_copy_warning() {
    let mut manifest: Value = serde_json::from_str(TASKS).unwrap();
    manifest["name"] = json!("other");
    manifest["former_names"] = json!(["loops"]);
    let (code, failed, stderr) = checked_beside_a_copy("other", &manifest);
    assert_eq!(code, 1, "{stderr}");
    assert_eq!(failed, ["board::plugin::ambiguous"]);
    assert_eq!(stderr, "", "no loops code ran");
}

#[test]
fn board_check_fails_on_an_installed_copy_that_may_have_a_check_the_built_in_plugin_lacks() {
    let board = Fixture::enabling(&["tasks"]);
    let data = Scenario::new();
    let mut copy: Value = serde_json::from_str(TASKS).unwrap();
    data.write("plugins/tasks/plugin.json", Item::File(&copy.to_string()));
    let (code, report) = checked_with(&board, &data);
    assert_eq!(code, 0, "neither copy has a check: {report}");
    copy["capabilities"][0]["annotations"] = json!({"readOnlyHint": true});
    copy["check"] = json!({"capability": "due", "codes": {}, "types": []});
    for manifest in [copy.to_string(), "{".to_owned()] {
        data.write("plugins/tasks/plugin.json", Item::File(&manifest));
        let (code, report) = checked_with(&board, &data);
        assert_eq!(code, 1, "{report}");
        let failed = (
            "tasks".to_owned(),
            "board::plugin::duplicate".to_owned(),
            "plugins/tasks/plugin.json".to_owned(),
        );
        assert_eq!(findings(&report), [failed]);
    }
}

#[test]
fn check_and_findings_may_run_300_seconds_for_their_board_logs_and_list_and_show_30() {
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
            ("findings", &json!(300)),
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
