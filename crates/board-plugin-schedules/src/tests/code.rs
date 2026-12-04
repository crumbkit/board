//! The shipped starlark code's own functions, run with a harness appended:
//! how a cadence is read, what a schedule's state is at a moment, and the
//! order rows are listed in. The tests through the binary, in `board-cli`,
//! cover the capabilities themselves.

use board_plugin_code::{HostState, Limits, Program, Runtime};
use serde_json::{Value, json};

/// Functions that call the shipped code's own with JSON input.
const HARNESS: &str = r#"

def check_slots(input):
    slots, bad = slots_of(input["cadence"])
    if bad != None:
        return {"code": bad["code"], "field": bad["field"]}
    return {"code": None, "field": None}

def check_judge(input):
    slots, _ = slots_of(input["cadence"])
    done = [read_run(run["path"], run) for run in input["runs"]]
    judged = judge({"slots": slots, "grace": 3600}, done, time.moment(input["now"]))
    last = judged["last"]
    return {
        "state": judged["state"],
        "slot": time.utc(judged["slot"]) if judged["slot"] != None else None,
        "last": [last["path"], last["outcome"], last["when"]] if last != None else None,
    }

def check_order(input):
    return {"names": [row["name"] for row in sorted(input["rows"], key = order)]}
"#;

fn returned(function: &str, input: &Value) -> Value {
    let limits = Limits::default();
    let source = format!("{}{HARNESS}", include_str!("../../main.star"));
    let program = Program::parse("main.star", &source, &limits).expect("main.star parses");
    let state = HostState(());
    (Runtime::board().run(&program, function, input, &state, &limits))
        .expect("runs")
        .output
}

const DAILY: &str = r#"{"cron": "0 9 * * *", "tz": "UTC"}"#;
const ONCE: &str = r#"{"at": "2026-11-30T09:00:00Z"}"#;

/// A run named `name` for the slot `due`, which started at `started` and
/// finished at `finished`, if it did.
fn run(name: &str, due: &str, started: &str, finished: Option<&str>, outcome: &str) -> Value {
    let mut run = json!({
        "path": format!("/schedules/s/runs/{name}"),
        "due": due,
        "started": started,
        "outcome": outcome,
    });
    if let Some(finished) = finished {
        run["finished"] = json!(finished);
    }
    run
}

/// The state, slot and last run of a schedule with `cadence` and an hour's
/// grace, with `runs`, at `now`.
fn judged(cadence: &str, runs: &[Value], now: &str) -> Value {
    let cadence: Value = serde_json::from_str(cadence).unwrap();
    returned(
        "check_judge",
        &json!({"cadence": cadence, "runs": runs, "now": now}),
    )
}

#[test]
fn a_bad_cron_zone_interval_or_moment_is_refused_naming_its_field_and_its_twin_is_read() {
    let invalid = "schedules::cadence::invalid";
    let cases = [
        (
            json!({"cron": "61 9 * * *", "tz": "UTC"}),
            json!({"cron": "59 9 * * *", "tz": "UTC"}),
            (invalid, "cadence.cron"),
        ),
        (
            json!({"cron": "0 9 * * *"}),
            json!({"cron": "0 9 * * *", "tz": "UTC"}),
            (invalid, "cadence.tz"),
        ),
        (
            json!({"cron": "0 9 31 2 *", "tz": "UTC"}),
            json!({"cron": "0 9 29 2 *", "tz": "UTC"}),
            ("schedules::cron::never_matches", "cadence.cron"),
        ),
        (
            json!({"cron": "0 9 * * *", "tz": "Europe/Nowhere"}),
            json!({"cron": "0 9 * * *", "tz": "Europe/Paris"}),
            (invalid, "cadence.tz"),
        ),
        (
            json!({"every": "0m", "from": "2026-11-30T00:00:00Z"}),
            json!({"every": "10m", "from": "2026-11-30T00:00:00Z"}),
            (invalid, "cadence.every"),
        ),
        (
            json!({"every": "10m", "from": "soon"}),
            json!({"every": "10m", "from": "2026-11-30T00:00:00Z"}),
            (invalid, "cadence.from"),
        ),
        (
            json!({"at": "tomorrow"}),
            json!({"at": "2026-12-01T09:00:00Z"}),
            (invalid, "cadence.at"),
        ),
        (
            json!({}),
            json!({"at": "2026-12-01T09:00:00Z"}),
            (invalid, "cadence"),
        ),
        (
            json!({"at": "2026-12-01T09:00:00Z", "every": "1h"}),
            json!({"at": "2026-12-01T09:00:00Z"}),
            (invalid, "cadence"),
        ),
    ];
    for (bad, good, (code, field)) in cases {
        let refused = returned("check_slots", &json!({"cadence": bad}));
        assert_eq!(refused, json!({"code": code, "field": field}), "{bad}");
        let read = returned("check_slots", &json!({"cadence": good}));
        assert_eq!(read, json!({"code": null, "field": null}), "{good}");
    }
}

#[test]
fn an_interval_slot_counts_whole_intervals_from_its_start_and_none_before_it() {
    let hourly = r#"{"every": "1h", "from": "2026-11-30T00:00:00Z"}"#;
    assert_eq!(
        judged(hourly, &[], "2026-11-30T02:30:00Z")["slot"],
        "2026-11-30T02:00:00Z"
    );
    assert_eq!(
        judged(hourly, &[], "2026-11-30T00:00:00Z")["slot"],
        "2026-11-30T00:00:00Z"
    );
    assert_eq!(
        judged(hourly, &[], "2026-11-29T23:59:59Z")["slot"],
        Value::Null
    );
}

#[test]
fn a_slot_with_no_run_is_due_within_its_grace_and_missed_after_it() {
    let state = |now| judged(DAILY, &[], now)["state"].clone();
    assert_eq!(state("2026-11-30T09:30:00Z"), "due");
    assert_eq!(state("2026-11-30T10:00:00Z"), "due");
    assert_eq!(state("2026-11-30T10:00:01Z"), "missed");
}

#[test]
fn a_slot_with_a_run_is_ok_and_a_one_shot_that_ran_is_done() {
    let ran = [run(
        "1",
        "2026-11-30T09:00:00Z",
        "2026-11-30T09:01:00Z",
        Some("2026-11-30T09:02:00Z"),
        "ok",
    )];
    let now = "2026-11-30T12:00:00Z";
    let daily = judged(DAILY, &ran, now);
    assert_eq!(
        (&daily["state"], &daily["slot"]),
        (&json!("ok"), &json!("2026-11-30T09:00:00Z"))
    );
    assert_eq!(judged(ONCE, &ran, now)["state"], "done");
    assert_eq!(judged(ONCE, &[], now)["state"], "missed");
}

#[test]
fn a_schedule_before_its_first_slot_is_ok_with_no_slot() {
    let before = judged(ONCE, &[], "2026-11-30T08:00:00Z");
    assert_eq!(
        (&before["state"], &before["slot"]),
        (&json!("ok"), &Value::Null)
    );
}

#[test]
fn a_failed_or_skipped_run_still_counts_as_run_and_shows_as_the_last_run() {
    let ran = [
        run(
            "1",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:00:10Z",
            Some("2026-11-30T09:01:00Z"),
            "ok",
        ),
        run(
            "2",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:01:30Z",
            Some("2026-11-30T09:02:00Z"),
            "failed",
        ),
    ];
    let failed = judged(DAILY, &ran, "2026-11-30T12:00:00Z");
    assert_eq!(failed["state"], "ok");
    assert_eq!(
        failed["last"],
        json!(["/schedules/s/runs/2", "failed", "2026-11-30T09:02:00Z"])
    );
    let skipped = [run(
        "3",
        "2026-11-30T09:00:00Z",
        "2026-11-30T09:05:00Z",
        None,
        "skipped",
    )];
    let skipped = judged(DAILY, &skipped, "2026-11-30T12:00:00Z");
    assert_eq!(skipped["state"], "ok");
    assert_eq!(
        skipped["last"],
        json!(["/schedules/s/runs/3", "skipped", "2026-11-30T09:05:00Z"])
    );
}

#[test]
fn a_run_after_the_moment_is_neither_counted_nor_shown_and_a_missed_schedule_shows_its_older_run() {
    let ran = [
        run(
            "1",
            "2026-11-29T09:00:00Z",
            "2026-11-29T09:01:00Z",
            None,
            "ok",
        ),
        run(
            "2",
            "2026-11-30T09:00:00Z",
            "2026-11-30T11:30:00Z",
            None,
            "ok",
        ),
    ];
    let before = judged(DAILY, &ran, "2026-11-30T11:00:00Z");
    assert_eq!(before["state"], "missed");
    assert_eq!(before["last"][0], "/schedules/s/runs/1");
    let after = judged(DAILY, &ran, "2026-11-30T12:00:00Z");
    assert_eq!(
        (&after["state"], &after["last"][0]),
        (&json!("ok"), &json!("/schedules/s/runs/2"))
    );
}

#[test]
fn two_runs_that_ended_at_once_are_told_apart_by_the_later_file_name() {
    let ran = [
        run(
            "b",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:01:00Z",
            None,
            "ok",
        ),
        run(
            "a",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:01:00Z",
            None,
            "failed",
        ),
    ];
    assert_eq!(
        judged(DAILY, &ran, "2026-11-30T12:00:00Z")["last"][0],
        "/schedules/s/runs/b"
    );
}

#[test]
fn rows_list_problems_then_warnings_then_the_rest_with_missed_before_due() {
    let row = |state: Value, degraded: bool, warned: bool, name: &str| {
        json!({
            "state": state,
            "code": if degraded { json!("board::record::invalid") } else { Value::Null },
            "warnings": if warned { json!([{"run": "r", "code": "c"}]) } else { json!([]) },
            "name": name,
        })
    };
    let rows = [
        row(json!("ok"), false, false, "a"),
        row(json!("done"), false, false, "b"),
        row(json!("due"), false, false, "c"),
        row(json!("missed"), false, false, "d"),
        row(Value::Null, true, false, "e"),
        row(json!("ok"), false, true, "f"),
        row(json!("missed"), false, true, "g"),
    ];
    let ordered = returned("check_order", &json!({"rows": rows}));
    assert_eq!(ordered["names"], json!(["e", "d", "g", "c", "f", "a", "b"]));
}
