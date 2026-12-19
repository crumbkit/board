//! What `dated` lists for today: the tasks whose defer ended since a date,
//! and the tasks due today or before.
//!
//! What the tests prove: a defer that ends after `--since` and on or
//! before today is listed in `came_back`, whether it is a date, a horizon
//! counted from `reviewed` or a moment read by its date; `--since` defaults
//! to yesterday; a task due today is in `due_today` and one due before in
//! `overdue`, also while its defer hides it; a task with both dates is
//! listed once; done, dropped and undated tasks are listed nowhere; today
//! is the person's local date; and a `--since` after today is refused.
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

/// At 01:00 local time today is the local date, which may not be the
/// date in UTC.
#[test]
fn today_is_the_persons_local_date() {
    let tasks = Tasks::new();
    let (offset, local) = one_in_the_morning();
    dated_task(&tasks, "due", json!({"due": local}));
    dated_task(&tasks, "back", json!({"defer": local}));
    let outside = tasks.outside.path();
    let output = tasks.call_with("dated", &[], offset, outside, "").unwrap();
    assert_eq!(
        dated(&output),
        [vec!["back".to_owned()], vec!["due".to_owned()], vec![]]
    );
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
