use std::time::{Duration, UNIX_EPOCH};

use super::*;

#[test]
fn a_utc_time_is_rfc_3339_to_the_microsecond_with_a_fixed_width_of_27() {
    let at = |micros| utc(UNIX_EPOCH + Duration::from_micros(micros));
    assert_eq!(at(0), "1970-01-01T00:00:00.000000Z");
    let leap = at(1_709_251_199_000_000);
    assert_eq!(leap, "2024-02-29T23:59:59.000000Z");
    let now = at(1_793_400_294_102_864);
    assert_eq!(now, "2026-10-30T22:44:54.102864Z");
    assert_eq!((leap.len(), now.len()), (27, 27));
    assert!(leap < now);
}

#[test]
fn a_utc_seconds_time_is_rfc_3339_to_the_second() {
    let at = |seconds| utc_seconds(UNIX_EPOCH + Duration::from_secs(seconds));
    assert_eq!(at(0), "1970-01-01T00:00:00Z");
    assert_eq!(at(1_709_251_199), "2024-02-29T23:59:59Z");
    assert_eq!(at(1_793_400_294), "2026-10-30T22:44:54Z");
    assert_eq!(
        utc_seconds(UNIX_EPOCH + Duration::from_micros(1_793_400_294_999_999)),
        "2026-10-30T22:44:54Z"
    );
}

#[test]
fn a_time_before_1970_or_after_the_last_timestamp_is_clamped() {
    let before = UNIX_EPOCH - Duration::from_secs(1);
    assert_eq!(utc(before), "1970-01-01T00:00:00.000000Z");
    assert_eq!(utc_seconds(before), "1970-01-01T00:00:00Z");
    let after = UNIX_EPOCH + Duration::from_mins(5_000_000_000);
    assert_eq!(utc(after), "9999-12-30T22:00:00.999999Z");
    assert_eq!(utc_seconds(after), "9999-12-30T22:00:00Z");
}

#[test]
fn a_moment_reads_z_and_any_offset_as_the_same_instant() {
    let utc = moment("2026-11-08T09:00:00Z").unwrap();
    assert_eq!(moment("2026-11-08T10:00:00+01:00"), Some(utc));
    assert_eq!(moment("2026-11-08T03:30:00-05:30"), Some(utc));
    assert_eq!(moment("2026-11-08T09:00:00+00:00"), Some(utc));
    assert_eq!(moment("2026-11-08t09:00:00z"), Some(utc));
    assert_eq!(
        moment("2026-11-08T09:00:00.500Z"),
        Some(utc + Duration::from_millis(500))
    );
}

#[test]
fn a_moment_reads_a_time_before_1970() {
    assert_eq!(
        moment("1969-12-31T23:59:59Z"),
        Some(UNIX_EPOCH - Duration::from_secs(1))
    );
}

#[test]
fn a_moment_refuses_what_is_no_time_and_a_fraction_of_ten_digits() {
    assert_eq!(moment("not a time"), None);
    assert_eq!(moment("2026-11-08T09:00:00+xx:00"), None);
    assert_eq!(moment("2026-11-08T09:00:00.1234567890Z"), None);
}

/// The Unix second of an RFC 3339 `text`.
fn second(text: &str) -> i64 {
    let at = moment(text).unwrap();
    i64::try_from(at.duration_since(UNIX_EPOCH).unwrap().as_secs()).unwrap()
}

fn wall(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> Wall {
    Wall {
        year,
        month,
        day,
        hour,
        minute,
        second: 0,
    }
}

#[test]
fn a_zone_is_found_by_its_iana_name_and_an_unknown_name_finds_none() {
    assert!(Zone::named("Europe/London").is_some());
    assert!(Zone::named("UTC").is_some());
    assert!(Zone::named("Europe/Nowhere").is_none());
    assert!(Zone::named("").is_none());
}

#[test]
fn the_system_zone_is_named_by_a_name_a_zone_is_found_by_or_by_none() {
    if let Some(name) = Zone::system_name() {
        assert!(Zone::named(&name).is_some(), "{name}");
    }
}

#[test]
fn a_moment_reads_as_the_zones_wall_time_and_weekday_from_sunday() {
    let london = Zone::named("Europe/London").unwrap();
    let summer = london.wall(second("2026-06-01T08:00:00Z")).unwrap();
    assert_eq!(summer, (wall(2026, 6, 1, 9, 0), 1));
    let winter = london.wall(second("2026-12-06T08:00:00Z")).unwrap();
    assert_eq!(winter, (wall(2026, 12, 6, 8, 0), 0));
}

#[test]
fn a_wall_time_is_placed_once_twice_where_the_clock_goes_back_or_skipped_where_it_jumps() {
    let london = Zone::named("Europe/London").unwrap();
    assert_eq!(
        london.place(wall(2026, 6, 1, 9, 0)),
        Some(Placed::Once(second("2026-06-01T08:00:00Z")))
    );
    assert_eq!(
        london.place(wall(2026, 10, 25, 1, 30)),
        Some(Placed::Twice(
            second("2026-10-25T00:30:00Z"),
            second("2026-10-25T01:30:00Z")
        ))
    );
    assert_eq!(
        london.place(wall(2026, 3, 29, 1, 30)),
        Some(Placed::Skipped)
    );
    assert_eq!(london.place(wall(2026, 2, 30, 9, 0)), None);
}
