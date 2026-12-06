//! Which runs `runs.latest` and `runs.trend` count, in what order, and how
//! they print a run's times. A run this Board's shipped schema refuses is
//! tested through a mounted board whose own schema admits it.

use super::*;

/// The shipped run schema with every property, of a run and of a result,
/// admitting any value and none required, as a mounted board's own schema
/// may.
fn loose_schema(shipped: &str) -> String {
    let mut schema: Value = serde_json::from_str(shipped).unwrap();
    for pointer in ["", "/$defs/Result"] {
        let object = (schema.pointer_mut(pointer).unwrap())
            .as_object_mut()
            .unwrap();
        for key in ["required", "additionalProperties", "anyOf", "if", "then"] {
            object.remove(key);
        }
        for property in object["properties"].as_object_mut().unwrap().values_mut() {
            *property = json!({});
        }
    }
    board_model::canonical_json(&schema).as_str().to_owned()
}

/// A board mounting at `/repos/loose` a repository whose run schema admits
/// anything, holding a suite at `/suites/a` and `runs` of it by name, and
/// the repository, which must outlive the board's calls.
fn loosely_mounted(runs: &[(String, String)]) -> (Fixture, Scenario) {
    let board = board();
    let config = json!({"$type": "board/config/v1", "plugins": ["runs"]}).to_string();
    let mut files = vec![
        (".board/board.json".to_owned(), config),
        ("suites/a.json".to_owned(), suite(&json!({}))),
    ];
    files.extend(shipped("runs").into_iter().map(|(path, text)| {
        let text = if path.contains("/runs/run/") {
            loose_schema(&text)
        } else {
            text
        };
        (path, text)
    }));
    files.extend(
        (runs.iter()).map(|(name, text)| (format!("suites/a/runs/{name}.json"), text.clone())),
    );
    let tree: Vec<(&str, &str)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let repository = Scenario::new();
    let commit = repository.commit(&tree);
    mount(&board, "repos/loose.json", &repository, commit);
    (board, repository)
}

const LOOSE: &str = "/repos/loose/suites/a";

/// The paths of the runs `runs.trend` counts for the measure `n`, which
/// each run of a test gives, newest first, without the runs' folder.
fn counted(board: &Fixture, suite: &str) -> Vec<String> {
    let (_, output) = trend(board, suite, &["--measure", "n"]);
    (output["points"].as_array().unwrap().iter())
        .map(|point| {
            let path = point["path"].as_str().unwrap();
            let name = path.strip_prefix(&format!("{suite}/runs/"));
            name.unwrap_or_else(|| panic!("{path}")).to_owned()
        })
        .collect()
}

/// A run of `/suites/a` that started at `started` and measured `n`, with
/// `fields`.
fn measured(started: &str, fields: &Value) -> String {
    let run = run("/suites/a", started, fields);
    let mut run: Value = serde_json::from_str(&run).unwrap();
    run["measures"]["n"] = json!(1);
    run.to_string()
}

#[test]
fn a_run_the_plugin_cannot_read_is_unreadable_and_its_twin_counts() {
    let result = |fields: Value| json!({"results": [fields]});
    for (unreadable, twin) in [
        (
            json!({"started": "soon"}),
            json!({"started": "2026-10-01T09:00:00Z"}),
        ),
        (
            json!({"started": 5}),
            json!({"started": "2026-10-01T09:00:00+02:00"}),
        ),
        (
            json!({"started": "2026-10-01T09:00:00"}),
            json!({"started": "2026-10-01T09:00Z"}),
        ),
        (
            json!({"started": "2026-10-01T09:00:60Z"}),
            json!({"started": "2026-10-01T09:00:59Z"}),
        ),
        (
            json!({"finished": "2026-10-01"}),
            json!({"finished": "2026-10-01T09:05:00Z"}),
        ),
        (json!({"finished": 5}), json!({"finished": null})),
        (json!({"results": null}), json!({"results": []})),
        (
            json!({"results": ["a"]}),
            result(json!({"case": "a", "outcome": "pass"})),
        ),
        (
            result(json!({"outcome": "pass"})),
            result(json!({"case": "a", "outcome": "pass", "measures": null})),
        ),
        (
            result(json!({"case": "a", "measures": [1]})),
            result(json!({"case": "a", "measures": {"ms": 1}})),
        ),
        (
            result(json!({"case": "a", "outcome": "pass", "trial": "first"})),
            result(json!({"case": "a", "outcome": "pass", "trial": 1})),
        ),
        (
            json!({"measures": {"s": [1]}}),
            json!({"measures": {"s": "fast"}}),
        ),
        (
            json!({"measures": {"s": null}}),
            json!({"measures": {"s": true}}),
        ),
    ] {
        let runs = [("unreadable", &unreadable), ("twin", &twin)]
            .map(|(name, fields)| (name.to_owned(), day(1, fields)));
        let (board, _repository) = loosely_mounted(&runs);
        let output = latest(&board, LOOSE);
        assert_eq!(
            (
                &output["run"]["path"],
                &output["unreadable"],
                &output["not_counted"]
            ),
            (&json!(format!("{LOOSE}/runs/twin")), &json!(1), &json!(0)),
            "{unreadable} {twin}: {output}"
        );
        for case in [&[][..], &["--case", "a"]] {
            let flags: Vec<&str> = ["--measure", "ms"].iter().chain(case).copied().collect();
            assert_eq!(
                trend(&board, LOOSE, &flags).1["unreadable"],
                1,
                "{unreadable}"
            );
        }
    }
}

/// A case whose outcome this Board does not know did not pass, so it is
/// listed as failed like one that failed, and unlike one that was skipped.
#[test]
fn an_outcome_this_board_does_not_know_is_failed_like_a_fail_and_a_skipped_case_passes() {
    for (outcome, verdict, failed) in [
        ("flaky", "fail", json!(["cold"])),
        ("fail", "fail", json!(["cold"])),
        ("skipped", "pass", json!([])),
    ] {
        let results = json!([
            {"case": "warm", "outcome": "pass"},
            {"case": "cold", "outcome": outcome, "note": "n"},
            {"case": "timed", "measures": {"ms": 4}},
        ]);
        let run = day(1, &json!({"results": results}));
        let (board, _repository) = loosely_mounted(&[("1".to_owned(), run)]);
        let output = latest(&board, LOOSE);
        assert_eq!(output["unreadable"], 0, "{outcome}: {output}");
        assert_eq!(output["run"]["outcome"], verdict, "{outcome}");
        assert_eq!(output["run"]["failed"], failed, "{outcome}");
    }
}

#[test]
fn a_scope_this_board_does_not_know_is_not_full_like_a_targeted_one() {
    for (scope, not_counted) in [("partial", 1), ("targeted", 1), ("full", 0)] {
        let run = day(1, &json!({"scope": scope}));
        let (board, _repository) = loosely_mounted(&[("1".to_owned(), run)]);
        let output = latest(&board, LOOSE);
        assert_eq!(output["not_counted"], not_counted, "{scope}: {output}");
        assert_eq!(output["run"].is_null(), not_counted == 1, "{scope}");
    }
}

#[test]
fn a_run_whose_reference_is_broken_counts_and_one_its_schema_refuses_does_not() {
    let board = board();
    let lost = json!({"results": [
        {"case": "a", "outcome": "pass", "evidence": ["/suites/a/gone.txt"]},
    ]});
    let refused = json!({"results": [{"case": "a", "outcome": "pass", "trial": 0}]});
    board
        .write("suites/a.json", &suite(&json!({})))
        .write(
            "suites/a/runs/lost.json",
            &measured("2026-10-01T09:00:00Z", &lost),
        )
        .write(
            "suites/a/runs/refused.json",
            &measured("2026-10-02T09:00:00Z", &refused),
        );
    assert_eq!(
        board.checked("/suites/a/runs/"),
        codes(&[
            ("/suites/a/runs/lost", Some("board::ref::dangling")),
            ("/suites/a/runs/refused", INVALID),
        ])
    );
    assert_eq!(counted(&board, "/suites/a"), ["lost"]);
    assert_eq!(latest(&board, "/suites/a")["unreadable"], 1);
}

/// A suite its own schema refuses still names its runs.
#[test]
fn a_degraded_suite_is_answered_and_a_record_of_another_type_is_no_suite() {
    let board = board();
    board
        .write("suites/a.json", &suite(&json!({"kind": "audit"})))
        .write("suites/a/runs/1.json", &day(1, &json!({})));
    assert_eq!(board.checked("/suites/a")["/suites/a"].as_deref(), INVALID);
    assert_eq!(
        latest(&board, "/suites/a")["run"]["path"],
        "/suites/a/runs/1"
    );
    for path in ["/suites/a/runs/1", "/suites/a.json", "/suites"] {
        let refused = board.refusal("runs.latest", &["--suite", path]);
        assert_eq!(
            refused["code"], "runs::suite::not_found",
            "{path}: {refused}"
        );
        assert_eq!(refused["fields"]["suite"], path);
        assert!(
            (refused["message"].as_str().unwrap()).starts_with(&format!(
                "no runs/suite/v1 record is at {path}; name a suite by"
            )),
            "{refused}"
        );
    }
}

#[test]
fn runs_are_newest_first_by_instant_then_fraction_then_path_whatever_their_offset() {
    let board = board();
    board.write("suites/a.json", &suite(&json!({})));
    for (name, started) in [
        ("offset-early", "2026-10-02T10:00:00+02:00"),
        ("tenth", "2026-10-02T09:00:00.1Z"),
        ("half", "2026-10-02T09:00:00.50Z"),
        ("half-twin", "2026-10-02T11:00:00.5+02:00"),
        ("milli", "2026-10-02T09:00:00.123Z"),
        ("whole", "2026-10-02T09:00:00Z"),
        ("same-a", "2026-10-01T09:00:00Z"),
        ("same-b", "2026-10-01T11:00:00+02:00"),
    ] {
        let file = format!("suites/a/runs/{name}.json");
        board.write(&file, &measured(started, &json!({})));
    }
    assert_eq!(
        counted(&board, "/suites/a"),
        [
            "half-twin",
            "half",
            "milli",
            "tenth",
            "whole",
            "offset-early",
            "same-b",
            "same-a"
        ]
    );
}

#[test]
fn a_time_prints_with_a_t_six_digits_of_a_fraction_that_is_not_zero_and_z_for_utc() {
    for (given, printed) in [
        ("2026-10-02T09:00:00Z", "2026-10-02T09:00:00Z"),
        ("2026-10-02T09:00:00+00:00", "2026-10-02T09:00:00Z"),
        ("2026-10-02T09:00:00-00:00", "2026-10-02T09:00:00Z"),
        (
            "2026-10-02T09:00:00.5+02:00",
            "2026-10-02T09:00:00.500000+02:00",
        ),
        ("2026-10-02T09:00:00.000Z", "2026-10-02T09:00:00Z"),
        (
            "2026-10-02T09:00:00.123456789Z",
            "2026-10-02T09:00:00.123456Z",
        ),
        ("2026-10-02t09:00:00z", "2026-10-02T09:00:00Z"),
        ("2026-10-02 09:00:00Z", "2026-10-02T09:00:00Z"),
        ("2026-10-02T09:00Z", "2026-10-02T09:00:00Z"),
        ("2026-10-02T09:00:00-05:30", "2026-10-02T09:00:00-05:30"),
    ] {
        let run = run("/suites/a", given, &json!({"finished": given}));
        let (board, _repository) = loosely_mounted(&[("1".to_owned(), run)]);
        let output = latest(&board, LOOSE);
        assert_eq!(
            (&output["run"]["started"], &output["run"]["finished"]),
            (&json!(printed), &json!(printed)),
            "{given}"
        );
    }
}

#[test]
fn an_age_runs_from_the_start_without_a_finish_and_is_zero_for_a_run_to_come() {
    let board = board();
    let now = jiff::Timestamp::now();
    let at = |seconds: i64| {
        let at = now.checked_add(jiff::SignedDuration::from_secs(seconds));
        at.unwrap().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
    };
    board.write("suites/a.json", &suite(&json!({})));
    for (started, finished, age) in [
        (-9_000, None, 9_000),
        (-9_000, Some(-5_000), 5_000),
        (9_000, None, 0),
    ] {
        let mut fields = json!({});
        if let Some(finished) = finished {
            fields["finished"] = json!(at(finished));
        }
        board.write(
            "suites/a/runs/1.json",
            &run("/suites/a", &at(started), &fields),
        );
        let output = latest(&board, "/suites/a");
        let given = output["run"]["age_s"].as_i64().unwrap();
        assert!(
            (age..age + 1_000).contains(&given) && (age > 0 || given == 0),
            "{output}"
        );
        assert_eq!(output["run"]["finished"].is_null(), finished.is_none());
        assert_eq!(output["run"]["measures"], json!({}));
    }
}

#[test]
fn a_suites_runs_leave_out_another_record_type_and_paths_beside_its_runs_folder() {
    let board = board();
    let later = measured("2026-10-02T09:00:00Z", &json!({}));
    board
        .write("suites/a.json", &suite(&json!({})))
        .write(
            "suites/a/runs/1.json",
            &measured("2026-10-01T09:00:00Z", &json!({})),
        )
        .write("suites/a/runs/nested.json", &suite(&json!({})))
        .write("suites/a/runs/notes.md", "# Notes\n");
    for beside in ["runs-old", "runs0", "runsx"] {
        board.write(&format!("suites/a/{beside}/1.json"), &later);
    }
    let (_, output) = trend(&board, "/suites/a", &["--measure", "n"]);
    assert_eq!(counted(&board, "/suites/a"), ["1"]);
    assert_eq!(
        (&output["not_counted"], &output["unreadable"]),
        (&json!(0), &json!(0))
    );
}

/// `board.records` takes a GLOB, so each character GLOB gives a meaning is
/// escaped.
#[test]
fn a_suite_whose_name_holds_glob_characters_reads_its_own_runs_alone() {
    let board = board();
    for name in ["a[b]", "a*", "a?", "ab"] {
        board
            .write(&format!("suites/{name}.json"), &suite(&json!({})))
            .write(
                &format!("suites/{name}/runs/{name}.json"),
                &measured("2026-10-01T09:00:00Z", &json!({})),
            );
    }
    for name in ["a[b]", "a*", "a?", "ab"] {
        assert_eq!(counted(&board, &format!("/suites/{name}")), [name]);
    }
    let absent = board.refusal("runs.latest", &["--suite", "/suites/*"]);
    assert_eq!(absent["code"], "runs::suite::not_found");
}

#[test]
fn trend_takes_a_whole_limit_written_as_a_decimal_and_the_first_of_the_lowest_trials() {
    let board = board();
    let results = json!([
        {"case": "cold", "trial": 2, "measures": {"ms": 50}},
        {"case": "cold", "trial": 1, "measures": {"ms": 40}},
        {"case": "cold", "trial": 1, "measures": {"ms": 45}},
    ]);
    board.write("suites/a.json", &suite(&json!({})));
    for n in 1..=3 {
        let fields = json!({"results": results});
        board.write(&format!("suites/a/runs/{n}.json"), &day(n, &fields));
    }
    let input = r#"{"suite": "/suites/a", "measure": "ms", "case": "cold", "limit": 2.0}"#;
    let output = board.run_with(&["--json", "call", "runs.trend", "--stdin"], input);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let answered = &json(&output)["data"]["output"];
    let values: Vec<&Value> = (answered["points"].as_array().unwrap().iter())
        .map(|point| &point["value"])
        .collect();
    assert_eq!(values, [&json!(40.0), &json!(40.0)]);
    assert_eq!(
        (&answered["total"], &answered["truncated"]),
        (&json!(3), &json!(true))
    );
}

/// The board-runs mod writes a run for each subagent, so one suite can hold
/// thousands; none says whether it was dirty.
#[test]
fn ten_thousand_runs_of_the_mods_shape_are_answered_within_the_limits_of_a_call() {
    let summary =
        "The port reads each run, counts the ones that qualify and reports what it found. ";
    let runs: Vec<(String, String)> = (0..10_000)
        .map(|n| {
            let started = format!(
                "2026-10-01T{:02}:{:02}:{:02}Z",
                n / 3_600,
                n / 60 % 60,
                n % 60
            );
            let mut run = json!({
                "$type": "runs/run/v1",
                "suite": "/suites/a",
                "by": {
                    "agent": "general-purpose",
                    "program": "claude-code",
                    "session": "local_0b5c1e2a-3f4d-4e6a-9b7c-1d2e3f4a5b6c",
                },
                "started": started,
                "finished": started,
                "scope": "full",
                "results": [],
                "measures": {"duration_s": n},
                "summary": summary.repeat(3),
                "written_by": "runs/subagent-stop",
            });
            if n == 5_000 {
                run["dirty"] = json!(false);
            }
            (format!("{n:05}-a3a0db3aec6773821"), run.to_string())
        })
        .collect();
    let (board, _repository) = loosely_mounted(&runs);
    let output = latest(&board, LOOSE);
    assert_eq!(output["run"]["measures"], json!({"duration_s": 5_000}));
    assert_eq!(
        (&output["not_counted"], &output["unreadable"]),
        (&json!(9_999), &json!(0))
    );
}
