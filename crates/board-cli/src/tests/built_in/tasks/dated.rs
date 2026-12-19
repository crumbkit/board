//! What `dated` lists for today: the tasks whose defer ended since a date,
//! and the tasks due today or before.
//!
//! What the tests prove: a defer that ends after `--since` and on or
//! before today is listed in `came_back`, whether it is a date, a horizon
//! counted from `reviewed` or a moment read on the person's local date;
//! `--since` defaults to yesterday; a task due today is in `due_today` and
//! one due before in `overdue`, also while its defer hides it; a task with
//! both dates is listed once; done, dropped and undated tasks are listed
//! nowhere; a task whose date the plugin cannot read is in `unreadable` and
//! no other list; today is the person's local date, at whatever hour the
//! test runs; and a `--since` after today or that is no real date is
//! refused.
//!
//! What the tests do not prove: that a run near midnight in UTC is stable,
//! since `day` reads the real clock, and that a caller passes the right
//! `--since`.

use super::*;

/// The titles of every section of `dated`'s output.
fn dated(output: &Value) -> [Vec<String>; 3] {
    ["came_back", "due_today", "overdue"].map(|section| titles(output, section))
}

/// Writes an open task named `title` with `fields`.
fn dated_task(tasks: &Tasks, title: &str, fields: Value) {
    let path = format!("tasks/{}.md", title.replace(' ', "-"));
    tasks.write(&path, &open(title, fields));
}

#[test]
fn a_defer_comes_back_when_it_ends_after_since_and_on_or_before_today() {
    let tasks = Tasks::new();
    for (title, fields) in [
        ("date yesterday", json!({"defer": day(-1)})),
        ("date today", json!({"defer": day(0)})),
        ("date on since", json!({"defer": day(-2)})),
        ("date tomorrow", json!({"defer": day(1)})),
        (
            "horizon today",
            json!({"defer": "not-today", "reviewed": day(-1)}),
        ),
        (
            "horizon yesterday",
            json!({"defer": "soon", "reviewed": day(-21)}),
        ),
        (
            "horizon later",
            json!({"defer": "soon", "reviewed": day(-5)}),
        ),
        ("horizon unreviewed", json!({"defer": "someday"})),
        (
            "moment today",
            json!({"defer": format!("{}T23:00:00+02:00", day(0))}),
        ),
        (
            "moment on since",
            json!({"defer": format!("{}T09:00:00Z", day(-2))}),
        ),
    ] {
        dated_task(&tasks, title, fields);
    }
    let since = day(-2);
    let output = tasks.call("dated", &["--since", &since]).unwrap();
    assert_eq!(
        titles(&output, "came_back"),
        [
            "date today",
            "date yesterday",
            "horizon today",
            "horizon yesterday",
            "moment today"
        ]
    );
    let output = tasks.call("dated", &[]).unwrap();
    assert_eq!(
        titles(&output, "came_back"),
        ["date today", "horizon today", "moment today"]
    );
    assert_eq!(output["came_back"]["total"], 3);
    let first = &output["came_back"]["tasks"][0];
    assert_eq!(
        (
            &first["repo"],
            &first["path"],
            &first["defer"],
            &first["due"]
        ),
        (
            &json!("/"),
            &json!("/tasks/date-today.md"),
            &json!(day(0)),
            &Value::Null
        )
    );
}

#[test]
fn a_task_due_today_or_before_is_listed_once_even_while_its_defer_hides_it() {
    let tasks = Tasks::new();
    for (title, fields) in [
        ("due today", json!({"due": day(0)})),
        ("due yesterday", json!({"due": day(-1)})),
        ("due tomorrow", json!({"due": day(1)})),
        (
            "due and back today",
            json!({"due": day(0), "defer": day(0)}),
        ),
        (
            "overdue and back today",
            json!({"due": day(-3), "defer": day(0)}),
        ),
        (
            "overdue and hidden",
            json!({"due": day(-3), "defer": day(5)}),
        ),
        (
            "back and due later",
            json!({"due": day(4), "defer": day(0)}),
        ),
    ] {
        dated_task(&tasks, title, fields);
    }
    let output = tasks.call("dated", &[]).unwrap();
    assert_eq!(
        dated(&output),
        [
            vec!["back and due later".to_owned()],
            vec!["due and back today".to_owned(), "due today".to_owned()],
            vec![
                "due yesterday".to_owned(),
                "overdue and back today".to_owned(),
                "overdue and hidden".to_owned()
            ],
        ]
    );
}

#[test]
fn done_dropped_and_undated_tasks_are_listed_nowhere() {
    let tasks = Tasks::new();
    let fields = json!({"due": day(0), "defer": day(0)});
    tasks.write("tasks/done.md", &task("Done", "done", &fields, ""));
    tasks.write("tasks/dropped.md", &task("Dropped", "dropped", &fields, ""));
    dated_task(&tasks, "undated", json!({"reviewed": day(0)}));
    let output = tasks.call("dated", &[]).unwrap();
    assert_eq!(dated(&output), [vec![], vec![], Vec::<String>::new()]);
    assert_eq!(output["unreadable_repos"], json!([]));
}

/// The seconds east of UTC of a zone whose local date now differs from
/// the date in UTC, and that local date: 01:00 tomorrow from 11:00 UTC on,
/// and 23:00 yesterday before.
fn another_date() -> (i32, String) {
    let now = jiff::Timestamp::now();
    let hour = i32::from(now.to_zoned(jiff::tz::TimeZone::UTC).hour());
    let offset = if hour >= 11 { 25 - hour } else { -(hour + 1) };
    let zone = jiff::tz::Offset::from_seconds(offset * 3600).unwrap();
    let local = now.to_zoned(zone.to_time_zone()).date().to_string();
    assert_ne!(local, day(0), "offset {offset} at {hour}:00 UTC");
    (offset * 3600, local)
}

/// Today is the local date, which the zone makes differ from the date in
/// UTC at every hour the test runs.
#[test]
fn today_is_the_persons_local_date() {
    let tasks = Tasks::new();
    let (offset, local) = another_date();
    dated_task(&tasks, "due", json!({"due": local}));
    dated_task(&tasks, "back", json!({"defer": local}));
    dated_task(&tasks, "utc due", json!({"due": day(0)}));
    let outside = tasks.outside.path();
    let output = tasks.call_with("dated", &[], offset, outside, "").unwrap();
    // The UTC date is yesterday or tomorrow there, so a task due on it is
    // overdue or in no list.
    let overdue = if local > day(0) {
        vec!["utc due".to_owned()]
    } else {
        vec![]
    };
    assert_eq!(
        dated(&output),
        [vec!["back".to_owned()], vec!["due".to_owned()], overdue]
    );
}

/// A moment ends on the person's local date of it: 2026-07-01T23:30:00Z
/// is 00:30 on 2 July at +01:00, and 22:30 on 30 June at -01:00.
#[test]
fn a_moment_defer_ends_on_the_persons_local_date() {
    let tasks = Tasks::new();
    dated_task(&tasks, "moment", json!({"defer": "2026-07-01T23:30:00Z"}));
    dated_task(
        &tasks,
        "early",
        json!({"defer": "2026-07-01T00:30:00+01:00"}),
    );
    let outside = tasks.outside.path();
    let listed = |offset: i32, since: &str| {
        let output = (tasks.call_with("dated", &["--since", since], offset, outside, "")).unwrap();
        titles(&output, "came_back")
    };
    assert_eq!(listed(3600, "2026-07-01"), ["moment"]);
    assert_eq!(listed(3600, "2026-07-02"), Vec::<String>::new());
    assert_eq!(listed(-3600, "2026-06-29"), ["early", "moment"]);
    assert_eq!(listed(-3600, "2026-06-30"), ["moment"]);
    assert_eq!(listed(0, "2026-06-30"), ["moment"]);
}

/// A task whose due the plugin cannot read as a date is named under
/// `unreadable`, and is in no other list.
#[test]
fn a_task_whose_date_cannot_be_read_is_unreadable_and_listed_nowhere_else() {
    let tasks = Tasks::new();
    dated_task(&tasks, "mistyped", json!({"due": "19/12/2026"}));
    dated_task(&tasks, "due today", json!({"due": day(0)}));
    let output = tasks.call("dated", &[]).unwrap();
    assert_eq!(
        dated(&output),
        [vec![], vec!["due today".to_owned()], Vec::<String>::new()]
    );
    let unreadable = &output["unreadable"];
    assert_eq!(
        (&unreadable["total"], &unreadable["tasks"][0]["path"]),
        (&json!(1), &json!("/tasks/mistyped.md")),
        "{output}"
    );
    assert!(unreadable["tasks"][0]["code"].is_string(), "{output}");
}

#[test]
fn a_since_after_today_is_refused_and_today_is_admitted() {
    let tasks = Tasks::new();
    dated_task(&tasks, "back", json!({"defer": day(0)}));
    let tomorrow = day(1);
    let refused = tasks.refused("dated", &["--since", &tomorrow]);
    assert_eq!(
        (&refused["code"], &refused["fields"]["since"]),
        (&json!("tasks::dated::since_after_today"), &json!(tomorrow)),
        "{refused}"
    );
    let today = day(0);
    let output = tasks.call("dated", &["--since", &today]).unwrap();
    assert_eq!(output["came_back"]["total"], 0);
}

#[test]
fn a_since_that_is_no_real_date_is_refused() {
    let tasks = Tasks::new();
    for since in ["2026-13-45", "2026-02-30"] {
        let refused = tasks.refused("dated", &["--since", since]);
        assert_eq!(
            (&refused["code"], &refused["fields"]["since"]),
            (&json!("tasks::dated::since_not_a_date"), &json!(since)),
            "{refused}"
        );
    }
}
