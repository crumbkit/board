//! The pure rules of the WIP limit: the active window, the stored form of
//! an origin, the day of a time, and the limit a settings record sets. The
//! limit itself runs through the binary in board-cli's changes tests.

use std::time::Instant;

use board_repos::Date;
use serde_json::{Value, json};

use super::{GIT_READ, Held, Reads, day_of, limit_in, split, stored};

fn day(text: &str) -> Date {
    Date::parse(text).unwrap()
}

#[test]
fn split_counts_a_change_active_on_any_of_the_last_n_days_today_included_and_none_without_a_day() {
    let newest = vec![
        ("/a".to_owned(), Some(day("2026-11-02"))),
        ("/b".to_owned(), Some(day("2026-11-01"))),
        ("/c".to_owned(), None),
        ("/d".to_owned(), Some(day("2026-11-04"))),
    ];
    assert_eq!(
        split(&newest, day("2026-11-04"), 3),
        (
            vec!["/a".to_owned(), "/d".to_owned()],
            vec!["/b".to_owned(), "/c".to_owned()]
        )
    );
}

#[test]
fn each_way_of_writing_a_github_origin_has_one_stored_form() {
    for origin in [
        "https://github.com/o/r.git",
        "git@github.com:o/r.git",
        "git@GitHub.com:o/r.git",
        "git@www.github.com:o/r",
        "HTTPS://github.com/o/r",
        "https://www.github.com/O/R",
        "ssh://git@github.com:22/o/r.git",
        "git+ssh://git@github.com/o/r",
        "SSH://git@GITHUB.COM/o/r.git",
    ] {
        assert_eq!(stored(origin), "o/r", "{origin}");
    }
}

#[test]
fn an_origin_off_github_keeps_its_written_form() {
    assert_eq!(
        stored("https://gitlab.com/o/r.git"),
        "https://gitlab.com/o/r.git"
    );
}

#[test]
fn a_time_is_read_as_its_utc_day_and_text_that_is_no_time_has_none() {
    let of = |text: &str| day_of(Some(&Value::from(text)));
    assert_eq!(of("2026-11-04"), Some(day("2026-11-04")));
    assert_eq!(of("2026-11-04T23:30:00Z"), Some(day("2026-11-04")));
    assert_eq!(
        of("2026-11-04T23:30:00.123456-02:00"),
        Some(day("2026-11-05"))
    );
    assert_eq!(of("2026-11-04T00:30:00+01:00"), Some(day("2026-11-03")));
    assert_eq!(of("2026-11-04 10:00"), Some(day("2026-11-04")));
    for wrong in [
        "",
        "yesterday",
        "2026-13-01",
        "2026-11-04T25:00:00Z",
        "2026-11-04T10",
    ] {
        assert_eq!(of(wrong), None, "{wrong}");
    }
    assert_eq!(day_of(Some(&Value::from(3))), None);
    assert_eq!(day_of(None), None);
}

#[test]
fn the_git_reads_refuse_with_timeout_once_their_deadline_passed_and_admit_a_read_before_it() {
    let passed = Reads {
        until: Instant::now(),
    };
    let refused = passed.left("/changes/a").unwrap_err();
    assert_eq!(
        (refused.code.as_str(), &refused.fields["path"]),
        ("changes::wip::timeout", &json!("/changes/a"))
    );
    let left = Reads::start().left("/changes/a").unwrap();
    assert!(!left.is_zero() && left <= GIT_READ, "{left:?}");
}

/// A `changes/settings/v1` body holding `fields`.
fn settings(fields: &Value) -> serde_json::Map<String, Value> {
    let mut body = json!({"$type": "changes/settings/v1"});
    for (key, value) in fields.as_object().unwrap() {
        body[key] = value.clone();
    }
    body.as_object().unwrap().clone()
}

const SETTINGS: Option<&str> = Some("changes/settings/v1");

/// The limit a record of `record_type` with `code` and `body` sets.
fn limit(
    record_type: Option<&str>,
    code: Option<&Value>,
    body: &serde_json::Map<String, Value>,
) -> Result<usize, board_ops::PluginError> {
    limit_in(&Held {
        kind: Some("record"),
        record_type,
        code,
        body,
    })
}

#[test]
fn a_settings_record_sets_the_limit_to_its_wip_limit() {
    for (given, read) in [
        (json!(5), 5),
        (json!(1), 1),
        (json!(5.0), 5),
        (json!(4_294_967_295_u64), 4_294_967_295),
    ] {
        let found = limit(SETTINGS, None, &settings(&json!({"wip_limit": given})));
        assert_eq!(found.unwrap(), read, "{given}");
    }
}

#[test]
fn a_degraded_settings_record_refuses_with_bad_limit_naming_the_path_and_the_value() {
    let invalid = Some(json!("record::invalid"));
    for (fields, value) in [
        (json!({"wip_limit": "five"}), json!("five")),
        (json!({"wip_limit": 0}), json!(0)),
        (json!({"wip_limit": -2}), json!(-2)),
        (json!({}), Value::Null),
        (json!({"wip_limit": 5.5}), json!(5.5)),
        (
            json!({"wip_limit": 4_294_967_296_u64}),
            json!(4_294_967_296_u64),
        ),
    ] {
        let refused = limit(SETTINGS, invalid.as_ref(), &settings(&fields)).unwrap_err();
        assert_eq!(
            (
                refused.code.as_str(),
                &refused.fields["path"],
                &refused.fields["value"],
                &refused.fields["code"]
            ),
            (
                "changes::wip::bad_limit",
                &json!("/settings/changes"),
                &value,
                &json!("record::invalid")
            ),
            "{fields}"
        );
        assert!(
            refused
                .message
                .starts_with("/settings/changes is degraded with record::invalid"),
            "{}",
            refused.message
        );
        let unchecked = limit(SETTINGS, None, &settings(&fields)).unwrap_err();
        assert_eq!(unchecked.code, "changes::wip::bad_limit", "{fields}");
    }
}

#[test]
fn a_record_of_another_type_at_the_settings_path_refuses_naming_the_type_found() {
    let body = settings(&json!({"wip_limit": 5}));
    let refused = limit(Some("tasks/task/v3"), None, &body).unwrap_err();
    assert_eq!(
        (refused.code.as_str(), &refused.fields["type"]),
        ("changes::wip::bad_limit", &json!("tasks/task/v3"))
    );
    assert!(
        refused.message.contains("holds a tasks/task/v3 record"),
        "{}",
        refused.message
    );
}
