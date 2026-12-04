//! The `time` builtins: moments, durations, dates and the slots of a cron
//! read in a zone. Each refused text beside the text that is read.

use serde_json::{Value, json};

use super::*;
use crate::run::Runtime;
use crate::{HostState, Limits, Program};

/// The Unix second of an RFC 3339 `text`.
fn at(text: &str) -> i64 {
    instant(text).expect("a time")
}

fn cron(expression: &str, zone: &str) -> Slots {
    Slots::cron(expression, zone).expect("a cron that matches")
}

/// What `f(input)` returns when the code holds only `time` builtins.
fn returned(source: &str) -> Value {
    let limits = Limits::default();
    let program = Program::parse("time.star", source, &limits).expect("parses");
    let runtime = Runtime::with(builtins);
    let state = HostState(());
    (runtime.run(&program, "f", &json!({}), &state, &limits))
        .expect("runs")
        .output
}

#[test]
fn a_cron_slot_is_the_latest_match_at_or_before_the_moment_in_its_zone() {
    let daily = cron("0 9 * * *", "Europe/London");
    let latest = |text| daily.latest(at(text));
    assert_eq!(
        latest("2026-06-01T08:30:00Z"),
        Some(at("2026-06-01T08:00:00Z"))
    );
    assert_eq!(
        latest("2026-06-01T08:00:00Z"),
        Some(at("2026-06-01T08:00:00Z"))
    );
    assert_eq!(
        latest("2026-06-01T07:59:59Z"),
        Some(at("2026-05-31T08:00:00Z"))
    );
}

#[test]
fn a_cron_slot_keeps_its_wall_time_across_a_change_of_daylight_saving() {
    let daily = cron("0 9 * * *", "Europe/London");
    let latest = |text| daily.latest(at(text));
    assert_eq!(
        latest("2026-03-28T12:00:00Z"),
        Some(at("2026-03-28T09:00:00Z"))
    );
    assert_eq!(
        latest("2026-03-30T12:00:00Z"),
        Some(at("2026-03-30T08:00:00Z"))
    );
    assert_eq!(
        latest("2026-10-26T12:00:00Z"),
        Some(at("2026-10-26T09:00:00Z"))
    );
}

#[test]
fn a_cron_slot_in_an_hour_the_clock_repeats_is_its_first_and_one_it_skips_is_after_the_jump() {
    let nightly = cron("30 1 * * *", "Europe/London");
    assert_eq!(
        nightly.latest(at("2026-10-25T05:00:00Z")),
        Some(at("2026-10-25T00:30:00Z"))
    );
    assert_eq!(
        nightly.latest(at("2026-03-29T05:00:00Z")),
        Some(at("2026-03-29T01:00:00Z"))
    );
    let new_york = cron("30 2 * * *", "America/New_York");
    assert_eq!(
        new_york.latest(at("2026-03-08T12:00:00Z")),
        Some(at("2026-03-08T07:00:00Z"))
    );
    assert_eq!(
        new_york.latest(at("2026-03-09T12:00:00Z")),
        Some(at("2026-03-09T06:30:00Z"))
    );
}

#[test]
fn a_cron_slot_falls_on_a_months_last_day_by_its_number_or_by_l_and_on_the_last_leap_day() {
    let thirty_first = cron("0 9 31 * *", "UTC");
    assert_eq!(
        thirty_first.latest(at("2026-12-15T00:00:00Z")),
        Some(at("2026-10-31T09:00:00Z"))
    );
    let last = cron("0 9 L * *", "UTC");
    assert_eq!(
        last.latest(at("2026-03-15T00:00:00Z")),
        Some(at("2026-02-28T09:00:00Z"))
    );
    assert_eq!(
        last.latest(at("2024-03-15T00:00:00Z")),
        Some(at("2024-02-29T09:00:00Z"))
    );
    let leap = cron("0 9 29 2 *", "UTC");
    assert_eq!(
        leap.latest(at("2027-03-01T00:00:00Z")),
        Some(at("2024-02-29T09:00:00Z"))
    );
}

#[test]
fn a_bad_cron_or_zone_is_refused_naming_its_field_and_its_twin_is_read() {
    let field = |expression: &str, zone: &str| {
        Slots::cron(expression, zone)
            .err()
            .map(|bad| (bad.field, bad.never))
    };
    let cases = [
        (
            ("61 9 * * *", "UTC"),
            ("59 9 * * *", "UTC"),
            ("cron", false),
        ),
        (
            ("0 9 * * *", "Europe/Nowhere"),
            ("0 9 * * *", "Europe/Paris"),
            ("tz", false),
        ),
        (("0 9 31 2 *", "UTC"), ("0 9 29 2 *", "UTC"), ("cron", true)),
    ];
    for ((bad, bad_zone), (good, good_zone), refusal) in cases {
        assert_eq!(field(bad, bad_zone), Some(refusal), "{bad} {bad_zone}");
        assert_eq!(field(good, good_zone), None, "{good} {good_zone}");
    }
}

#[test]
fn a_duration_is_the_sum_of_its_units_and_one_out_of_its_grammar_is_none() {
    assert_eq!(seconds("30m"), Some(1_800));
    assert_eq!(seconds("1h30m"), Some(5_400));
    assert_eq!(seconds("2w"), Some(1_209_600));
    assert_eq!(seconds("1d1s"), Some(86_401));
    for bad in ["", "0m", "90", "1.5h", "m", "1h 30m", "01h"] {
        assert_eq!(seconds(bad), None, "{bad:?}");
    }
}

#[test]
fn the_time_builtins_read_moments_durations_and_dates_and_give_none_for_other_text() {
    let source = "\
def f(input):
    return {
        'moment': time.moment('2026-12-01T10:00:00+01:00'),
        'not_moment': time.moment('tomorrow'),
        'utc': time.utc(1764583200),
        'duration': time.duration('1h30m'),
        'not_duration': time.duration('01h'),
        'date': time.date(1764583200),
        'local_date': time.date(1764583200, utc_offset = -39600),
    }
";
    assert_eq!(
        returned(source),
        json!({
            "moment": 1_796_115_600,
            "not_moment": null,
            "utc": "2025-12-01T10:00:00Z",
            "duration": 5_400,
            "not_duration": null,
            "date": "2025-12-01",
            "local_date": "2025-11-30",
        })
    );
}

#[test]
fn time_cron_gives_a_cron_whose_latest_slot_time_latest_finds_or_its_error_naming_the_field() {
    let source = "\
def f(input):
    daily, err = time.cron('0 9 * * *', 'Europe/London')
    never, never_err = time.cron('0 9 31 2 *', 'UTC')
    bad, bad_err = time.cron('0 9 * * *', 'Europe/Nowhere')
    return {
        'err': err,
        'latest': time.latest(daily, time.moment('2026-06-01T08:30:00Z')),
        'not_cron': [time.cron('61 9 * * *', 'UTC')[1]['field']],
        'never': [never, never_err['field'], never_err['never']],
        'bad': [bad, bad_err['field'], bad_err['never']],
        'type': daily,
    }
";
    let output = returned(source);
    assert_eq!(output["err"], Value::Null, "{output}");
    assert_eq!(output["latest"], json!(at("2026-06-01T08:00:00Z")));
    assert_eq!(output["not_cron"], json!(["cron"]));
    assert_eq!(output["never"], json!([null, "cron", true]));
    assert_eq!(output["bad"], json!([null, "tz", false]));
    assert_eq!(
        output["type"],
        json!({"cron": "0 9 * * *", "tz": "Europe/London"})
    );
}
