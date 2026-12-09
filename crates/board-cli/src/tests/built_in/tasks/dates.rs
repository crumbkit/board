//! When a task is hidden and when a repeating one comes back, through
//! `available` and `done`.

use super::*;

/// The `defer` that `done` writes to a task with `fields`.
fn comes_back(tasks: &Tasks, fields: &Value) -> Value {
    tasks.write("tasks/t.md", &task("T", "open", fields, ""));
    let output = tasks.call("done", &["--path", "/tasks/t.md"]).unwrap();
    assert_eq!(output["status"], "open", "{fields}");
    output["defer"].clone()
}

#[test]
fn the_next_occurrence_is_the_first_after_the_date_with_a_month_day_clamped_to_its_last() {
    let tasks = Tasks::new();
    for (rule, after, then) in [
        ("daily", "2026-12-31", "2027-01-01"),
        ("weekdays", "2026-10-23", "2026-10-26"),
        ("weekdays", "2026-10-24", "2026-10-26"),
        ("weekdays", "2026-10-25", "2026-10-26"),
        ("weekdays", "2026-10-26", "2026-10-27"),
        ("weekly-mon", "2026-10-26", "2026-11-02"),
        ("weekly-sun", "2026-10-26", "2026-11-01"),
        ("monthly-15", "2026-10-14", "2026-10-15"),
        ("monthly-15", "2026-10-15", "2026-11-15"),
        ("monthly-31", "2027-01-31", "2027-02-28"),
        ("monthly-31", "2027-02-28", "2027-03-31"),
        ("monthly-31", "2026-12-31", "2027-01-31"),
        ("annually-02-29", "2027-01-01", "2027-02-28"),
        ("annually-02-29", "2027-02-28", "2028-02-29"),
        ("annually-10-25", "2026-10-25", "2027-10-25"),
    ] {
        let fields = json!({"repeat": rule, "defer": after});
        assert_eq!(comes_back(&tasks, &fields), then, "{rule} after {after}");
    }
}

#[test]
fn a_repeating_task_counts_from_where_its_defer_ends_and_an_ephemeral_one_never_before_today() {
    let tasks = Tasks::new();
    for (fields, then) in [
        (json!({}), day(1)),
        (json!({"defer": "soon"}), day(1)),
        (json!({"defer": "soon", "reviewed": day(-1)}), day(20)),
        (json!({"defer": "soon", "reviewed": day(-60)}), day(-39)),
        (json!({"defer": day(8)}), day(9)),
        (json!({"defer": day(8), "ephemeral": true}), day(9)),
        (json!({"defer": day(-3)}), day(-2)),
        (
            json!({"defer": format!("{}T09:00:00+02:00", day(-3))}),
            day(-2),
        ),
        (json!({"defer": day(-3), "ephemeral": true}), day(1)),
    ] {
        let mut fields = fields;
        fields["repeat"] = json!("daily");
        assert_eq!(comes_back(&tasks, &fields), then, "{fields}");
    }
}

#[test]
fn a_defer_hides_a_task_until_its_moment_or_its_horizon_counted_from_reviewed() {
    let tasks = Tasks::new();
    let moment = |hours: i64| {
        let at = jiff::Timestamp::now() + jiff::SignedDuration::from_hours(hours);
        at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
    };
    for (title, defer, reviewed) in [
        ("moment later", moment(2), Some(0)),
        ("moment earlier", moment(-2), Some(0)),
        ("lowercase later", moment(2).to_lowercase(), Some(0)),
        ("lowercase earlier", moment(-2).to_lowercase(), Some(0)),
        ("soon from today", "soon".to_owned(), Some(0)),
        ("soon from long ago", "soon".to_owned(), Some(-30)),
        ("not today from before", "not-today".to_owned(), Some(-3)),
        ("someday unreviewed", "someday".to_owned(), None),
    ] {
        let mut fields = json!({"defer": defer});
        if let Some(days) = reviewed {
            fields["reviewed"] = json!(day(days));
        }
        let path = format!("tasks/{}.md", title.replace(' ', "-"));
        tasks.write(&path, &open(title, fields));
    }
    assert_eq!(
        shown(&tasks.call("available", &[]).unwrap()),
        [
            "lowercase earlier",
            "moment earlier",
            "not today from before",
            "someday unreviewed",
            "soon from long ago",
        ]
    );
}

/// At 01:00 with a day that starts at 07:00 it is still the day before, so
/// 17:00 has passed and 03:00, the night's, has not come. With a day that
/// starts at midnight neither has.
#[test]
fn an_hour_before_the_day_starts_belongs_to_the_day_before() {
    let tasks = Tasks::new();
    let (offset, _) = one_in_the_morning();
    for (title, hour) in [("evening", 17), ("night", 3)] {
        let fields = json!({"from_hour": hour});
        tasks.write(&format!("tasks/{title}.md"), &open(title, fields));
    }
    let listed = || {
        let outside = tasks.outside.path();
        shown(&(tasks.call_with("available", &[], offset, outside, "")).unwrap())
    };
    tasks.day_start(Some("07:00"));
    assert_eq!(listed(), ["evening"]);
    tasks.day_start(None);
    assert_eq!(listed(), Vec::<String>::new());
}

#[test]
fn a_task_is_due_soon_within_seven_days_and_stale_after_fourteen_without_a_review() {
    let tasks = Tasks::new();
    for (title, fields) in [
        ("overdue", json!({"due": day(-9), "reviewed": day(0)})),
        ("in six", json!({"due": day(6), "reviewed": day(0)})),
        ("in nine", json!({"due": day(9), "reviewed": day(0)})),
        ("blocked old", json!({"reviewed": day(-16)})),
        ("blocked recent", json!({"reviewed": day(-12)})),
    ] {
        let mut fields = fields;
        if title.starts_with("blocked") {
            fields["after"] = json!(["/tasks/in-nine.md"]);
        }
        let path = format!("tasks/{}.md", title.replace(' ', "-"));
        tasks.write(&path, &open(title, fields));
    }
    let output = tasks.call("available", &[]).unwrap();
    assert_eq!(titles(&output, "due_soon"), ["in six", "overdue"]);
    assert_eq!(titles(&output, "stale"), ["blocked old"]);
}

#[test]
fn a_section_lists_a_hundred_tasks_by_title_and_counts_them_all() {
    let tasks = Tasks::new();
    for number in 0..102 {
        let name = format!("t{number:03}");
        tasks.write(&format!("tasks/{name}.md"), &open(&name, json!({})));
    }
    let output = tasks.call("available", &[]).unwrap();
    let listed = shown(&output);
    assert_eq!(
        (listed.len(), &output["available"]["total"]),
        (100, &json!(102))
    );
    assert_eq!((listed[0].as_str(), listed[99].as_str()), ("t000", "t099"));
}
