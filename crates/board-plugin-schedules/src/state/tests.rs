use super::*;
use crate::records::{Cadence, Outcome};
use crate::slots::{Slots, instant};

fn at(text: &str) -> i64 {
    instant(text).unwrap()
}

/// A daily schedule at 09:00 UTC.
fn daily() -> Slots {
    let cadence = Cadence {
        cron: Some("0 9 * * *".to_owned()),
        tz: Some("UTC".to_owned()),
        ..Cadence::default()
    };
    Slots::of(&cadence, "UTC").unwrap()
}

fn once() -> Slots {
    let cadence = Cadence {
        at: Some("2026-11-30T09:00:00Z".to_owned()),
        ..Cadence::default()
    };
    Slots::of(&cadence, "UTC").unwrap()
}

/// A run named `name` for the slot `due`, which started at `started` and
/// finished at `finished`, if it did.
fn run(name: &str, due: &str, started: &str, finished: Option<&str>, outcome: Outcome) -> Run {
    let ended = finished.unwrap_or(started);
    Run {
        path: format!("/schedules/s/runs/{name}"),
        due: at(due),
        at: at(ended),
        when: ended.to_owned(),
        outcome,
    }
}

const GRACE: i64 = 3_600;

#[test]
fn a_slot_with_no_run_is_due_within_its_grace_and_missed_after_it() {
    let judge = |now| judge(&daily(), GRACE, &[], at(now)).state;
    assert_eq!(judge("2026-11-30T09:30:00Z"), State::Due);
    assert_eq!(judge("2026-11-30T10:00:00Z"), State::Due);
    assert_eq!(judge("2026-11-30T10:00:01Z"), State::Missed);
}

#[test]
fn a_slot_with_a_run_is_ok_and_a_one_shot_that_ran_is_done() {
    let ran = [run(
        "1",
        "2026-11-30T09:00:00Z",
        "2026-11-30T09:01:00Z",
        Some("2026-11-30T09:02:00Z"),
        Outcome::Ok,
    )];
    let now = at("2026-11-30T12:00:00Z");
    let daily = judge(&daily(), GRACE, &ran, now);
    assert_eq!(
        (daily.state, daily.slot),
        (State::Ok, Some(at("2026-11-30T09:00:00Z")))
    );
    assert_eq!(judge(&once(), GRACE, &ran, now).state, State::Done);
    assert_eq!(judge(&once(), GRACE, &[], now).state, State::Missed);
}

#[test]
fn a_schedule_before_its_first_slot_is_ok_with_no_slot() {
    let judged = judge(&once(), GRACE, &[], at("2026-11-30T08:00:00Z"));
    assert_eq!((judged.state, judged.slot), (State::Ok, None));
}

#[test]
fn a_failed_or_skipped_run_still_counts_as_run_and_shows_as_the_last_run() {
    let ran = [
        run(
            "1",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:00:10Z",
            Some("2026-11-30T09:01:00Z"),
            Outcome::Ok,
        ),
        run(
            "2",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:01:30Z",
            Some("2026-11-30T09:02:00Z"),
            Outcome::Failed,
        ),
    ];
    let judged = judge(&daily(), GRACE, &ran, at("2026-11-30T12:00:00Z"));
    assert_eq!(judged.state, State::Ok);
    let last = judged.last.unwrap();
    assert_eq!(
        (last.outcome, last.when.as_str()),
        (Outcome::Failed, "2026-11-30T09:02:00Z")
    );
    let skipped = [run(
        "3",
        "2026-11-30T09:00:00Z",
        "2026-11-30T09:05:00Z",
        None,
        Outcome::Skipped,
    )];
    let judged = judge(&daily(), GRACE, &skipped, at("2026-11-30T12:00:00Z"));
    let last = judged.last.unwrap();
    assert_eq!(
        (judged.state, last.outcome, last.when.as_str()),
        (State::Ok, Outcome::Skipped, "2026-11-30T09:05:00Z")
    );
}

#[test]
fn a_run_after_the_moment_is_neither_counted_nor_shown_and_the_one_latest_then_is() {
    let ran = [
        run(
            "1",
            "2026-11-29T09:00:00Z",
            "2026-11-29T09:01:00Z",
            None,
            Outcome::Ok,
        ),
        run(
            "2",
            "2026-11-30T09:00:00Z",
            "2026-11-30T11:30:00Z",
            None,
            Outcome::Ok,
        ),
    ];
    let judged = judge(&daily(), GRACE, &ran, at("2026-11-30T11:00:00Z"));
    assert_eq!(judged.state, State::Missed);
    assert_eq!(judged.last.unwrap().path, "/schedules/s/runs/1");
}

#[test]
fn a_missed_schedule_shows_its_older_ok_run() {
    let ran = [run(
        "1",
        "2026-11-29T09:00:00Z",
        "2026-11-29T09:01:00Z",
        None,
        Outcome::Ok,
    )];
    let judged = judge(&daily(), GRACE, &ran, at("2026-11-30T12:00:00Z"));
    assert_eq!(judged.state, State::Missed);
    let last = judged.last.unwrap();
    assert_eq!(
        (last.outcome, last.path.as_str()),
        (Outcome::Ok, "/schedules/s/runs/1")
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
            Outcome::Ok,
        ),
        run(
            "a",
            "2026-11-30T09:00:00Z",
            "2026-11-30T09:01:00Z",
            None,
            Outcome::Failed,
        ),
    ];
    let judged = judge(&daily(), GRACE, &ran, at("2026-11-30T12:00:00Z"));
    assert_eq!(judged.last.unwrap().path, "/schedules/s/runs/b");
}

#[test]
fn rows_list_problems_then_warnings_then_the_rest_with_missed_before_due() {
    let key = |state, degraded, warned, name: &str| Order {
        state,
        degraded,
        warned,
        name: name.to_owned(),
    };
    let mut keys = [
        key(Some(State::Ok), false, false, "a"),
        key(Some(State::Done), false, false, "b"),
        key(Some(State::Due), false, false, "c"),
        key(Some(State::Missed), false, false, "d"),
        key(None, true, false, "e"),
        key(Some(State::Ok), false, true, "f"),
        key(Some(State::Missed), false, true, "g"),
    ];
    keys.sort();
    let names: Vec<&str> = keys.iter().map(|key| key.name.as_str()).collect();
    assert_eq!(names, ["e", "d", "g", "c", "f", "a", "b"]);
}
