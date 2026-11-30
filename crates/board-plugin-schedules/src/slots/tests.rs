use board_model::moment;

use super::*;

/// The Unix second of an RFC 3339 `text`.
fn at(text: &str) -> i64 {
    second(moment(text).unwrap())
}

fn cron(expression: &str, zone: &str) -> Slots {
    let cadence = Cadence {
        cron: Some(expression.to_owned()),
        tz: Some(zone.to_owned()),
        ..Cadence::default()
    };
    Slots::of(&cadence).unwrap()
}

fn every(interval: &str, from: &str) -> Slots {
    let cadence = Cadence {
        every: Some(interval.to_owned()),
        from: Some(from.to_owned()),
        ..Cadence::default()
    };
    Slots::of(&cadence).unwrap()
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
}

#[test]
fn an_interval_slot_counts_whole_intervals_from_its_start_and_none_before_it() {
    let hourly = every("1h", "2026-11-30T00:00:00Z");
    assert_eq!(
        hourly.latest(at("2026-11-30T02:30:00Z")),
        Some(at("2026-11-30T02:00:00Z"))
    );
    assert_eq!(
        hourly.latest(at("2026-11-30T00:00:00Z")),
        Some(at("2026-11-30T00:00:00Z"))
    );
    assert_eq!(hourly.latest(at("2026-11-29T23:59:59Z")), None);
}

#[test]
fn a_one_shot_slot_is_its_moment_once_reached_and_none_before() {
    let cadence = Cadence {
        at: Some("2026-12-01T09:00:00Z".to_owned()),
        ..Cadence::default()
    };
    let once = Slots::of(&cadence).unwrap();
    assert!(once.one_shot());
    assert!(!cron("0 9 * * *", "UTC").one_shot());
    assert_eq!(once.latest(at("2026-12-01T08:59:59Z")), None);
    assert_eq!(
        once.latest(at("2027-01-01T00:00:00Z")),
        Some(at("2026-12-01T09:00:00Z"))
    );
}

#[test]
fn a_cron_slot_falls_on_a_months_last_day_by_its_number_or_by_l() {
    let thirty_first = cron("0 9 31 * *", "UTC");
    assert_eq!(
        thirty_first.latest(at("2026-12-15T00:00:00Z")),
        Some(at("2026-10-31T09:00:00Z"))
    );
    let last = cron("0 9 L * *", "UTC");
    assert_eq!(
        last.latest(at("2026-12-15T00:00:00Z")),
        Some(at("2026-11-30T09:00:00Z"))
    );
    assert_eq!(
        last.latest(at("2026-03-15T00:00:00Z")),
        Some(at("2026-02-28T09:00:00Z"))
    );
    assert_eq!(
        last.latest(at("2024-03-15T00:00:00Z")),
        Some(at("2024-02-29T09:00:00Z"))
    );
}

#[test]
fn a_leap_day_cron_slot_is_the_last_leap_day() {
    let leap = cron("0 9 29 2 *", "UTC");
    assert_eq!(
        leap.latest(at("2027-03-01T00:00:00Z")),
        Some(at("2024-02-29T09:00:00Z"))
    );
    assert_eq!(
        leap.latest(at("2028-02-29T09:00:00Z")),
        Some(at("2028-02-29T09:00:00Z"))
    );
}

#[test]
fn a_cron_slot_in_new_yorks_spring_gap_falls_at_the_jump() {
    let nightly = cron("30 2 * * *", "America/New_York");
    assert_eq!(
        nightly.latest(at("2026-03-08T12:00:00Z")),
        Some(at("2026-03-08T07:00:00Z"))
    );
    assert_eq!(
        nightly.latest(at("2026-03-09T12:00:00Z")),
        Some(at("2026-03-09T06:30:00Z"))
    );
}

#[test]
fn a_bad_cron_zone_interval_or_moment_is_refused_naming_its_field_and_its_twin_is_read() {
    let refused = |cadence: Cadence| Slots::of(&cadence).err().map(|bad| (bad.code, bad.field));
    let invalid = "schedules::cadence::invalid";
    let utc = |cron: &str| Cadence {
        cron: Some(cron.to_owned()),
        tz: Some("UTC".to_owned()),
        ..Cadence::default()
    };
    let cases = [
        (
            utc("61 9 * * *"),
            utc("59 9 * * *"),
            (invalid, "cadence.cron"),
        ),
        (
            Cadence {
                cron: Some("0 9 * * *".to_owned()),
                ..Cadence::default()
            },
            utc("0 9 * * *"),
            (invalid, "cadence.tz"),
        ),
        (
            utc("0 9 31 2 *"),
            utc("0 9 29 2 *"),
            ("schedules::cron::never_matches", "cadence.cron"),
        ),
        (
            Cadence {
                cron: Some("0 9 * * *".to_owned()),
                tz: Some("Europe/Nowhere".to_owned()),
                ..Cadence::default()
            },
            Cadence {
                cron: Some("0 9 * * *".to_owned()),
                tz: Some("Europe/Paris".to_owned()),
                ..Cadence::default()
            },
            (invalid, "cadence.tz"),
        ),
        (
            Cadence {
                every: Some("0m".to_owned()),
                from: Some("2026-11-30T00:00:00Z".to_owned()),
                ..Cadence::default()
            },
            Cadence {
                every: Some("10m".to_owned()),
                from: Some("2026-11-30T00:00:00Z".to_owned()),
                ..Cadence::default()
            },
            (invalid, "cadence.every"),
        ),
        (
            Cadence {
                at: Some("tomorrow".to_owned()),
                ..Cadence::default()
            },
            Cadence {
                at: Some("2026-12-01T09:00:00Z".to_owned()),
                ..Cadence::default()
            },
            (invalid, "cadence.at"),
        ),
        (
            Cadence::default(),
            Cadence {
                at: Some("2026-12-01T09:00:00Z".to_owned()),
                ..Cadence::default()
            },
            (invalid, "cadence"),
        ),
    ];
    for (bad, good, refusal) in cases {
        assert_eq!(refused(bad), Some(refusal));
        assert_eq!(refused(good), None, "{refusal:?}");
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
