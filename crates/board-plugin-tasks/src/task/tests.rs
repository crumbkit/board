//! The model reads what Python's pydantic model read, and counts what it
//! refuses.

use serde_json::json;

use super::*;

fn task(extra: Value) -> Value {
    let mut record = json!({"$type": "tasks/task/v2", "title": "T", "status": "open"});
    let Value::Object(extra) = extra else {
        panic!("{extra} is an object")
    };
    record.as_object_mut().unwrap().extend(extra);
    record
}

#[test]
fn a_task_with_fields_another_tool_writes_is_read_and_one_lacking_its_own_is_refused_counting_each()
{
    let read = model(
        &task(json!({"id": "0f3c9a", "pinned": true, "contexts": ["home"]})),
        0,
    )
    .unwrap();
    assert_eq!(
        (read.title.as_str(), read.contexts),
        ("T", vec!["home".to_owned()])
    );
    assert_eq!(model(&json!({"id": "x"}), 0), Err(3));
    assert_eq!(model(&json!("text"), 0), Err(1));
    let wrong =
        task(json!({"status": "waiting", "due": "2026-13-01", "contexts": ["ok", "Not A Tag"]}));
    assert_eq!(model(&wrong, 0), Err(3));
}

#[test]
fn each_field_the_model_refuses_has_a_twin_it_reads() {
    let pairs = [
        (
            json!({"defer": "2026-06-30T23:59:60Z"}),
            json!({"defer": "2026-06-30T23:59:59Z"}),
        ),
        (json!({"defer": "tomorrow"}), json!({"defer": "soon"})),
        (
            json!({"repeat": "fortnightly"}),
            json!({"repeat": "weekly-mon"}),
        ),
        (json!({"from_hour": 24}), json!({"from_hour": 23})),
        (
            json!({"owner": "lead"}),
            json!({"owner": {"person": "lead"}}),
        ),
        (
            json!({"owner": {}}),
            json!({"owner": {"session": "local_0a1b"}}),
        ),
        (json!({"kind": "epic"}), json!({"kind": "project"})),
        (
            json!({"parent": ["/tasks/a.md"]}),
            json!({"parent": "/tasks/a.md"}),
        ),
        (
            json!({"after": "/tasks/a.md"}),
            json!({"after": ["/tasks/a.md"]}),
        ),
        (json!({"reviewed": "2026-02-30"}), json!({"reviewed": null})),
    ];
    for (refused, admitted) in pairs {
        assert_eq!(model(&task(refused.clone()), 0), Err(1), "{refused}");
        assert!(model(&task(admitted.clone()), 0).is_ok(), "{admitted}");
    }
}

#[test]
fn repeat_is_one_of_the_five_rule_forms() {
    for rule in [
        "daily",
        "weekdays",
        "weekly-mon",
        "monthly-31",
        "monthly-1",
        "annually-02-29",
    ] {
        assert!(repeats(rule), "{rule}");
    }
    for rule in [
        "weekly-monday",
        "monthly-32",
        "monthly-01",
        "annually-13-01",
        "annually-2-29",
        "hourly",
        "daily-1",
    ] {
        assert!(!repeats(rule), "{rule}");
    }
}

#[test]
fn a_v3_task_reads_its_refs_and_refuses_a_kind_and_a_v2_task_refuses_refs() {
    let v3 = |extra: Value| {
        let mut record = task(extra);
        record["$type"] = json!("tasks/task/v3");
        record
    };
    let read = model(&v3(json!({"refs": ["/exchange/sent/a.md"]})), 0).unwrap();
    assert_eq!(read.refs, ["/exchange/sent/a.md"]);
    assert_eq!(read.kind, None);
    assert_eq!(model(&v3(json!({"kind": "task"})), 0), Err(1));
    assert_eq!(model(&task(json!({"refs": ["/a.md"]})), 0), Err(1));
    let most: Vec<String> = (0..=MOST_REFS).map(|at| format!("/r/{at}.md")).collect();
    assert_eq!(
        model(&v3(json!({"refs": most[1..]})), 0).map(|read| read.refs.len()),
        Ok(100)
    );
    assert_eq!(model(&v3(json!({"refs": most})), 0), Err(1));
    assert_eq!(model(&v3(json!({"refs": [5]})), 0), Err(1));
}

#[test]
fn a_v3_task_reads_what_it_stands_for_and_a_v2_task_or_a_value_that_is_no_path_is_refused() {
    let v3 = |extra: Value| {
        let mut record = task(extra);
        record["$type"] = json!("tasks/task/v3");
        record
    };
    let read = model(&v3(json!({"stands_for": "/foreign/release"})), 0).unwrap();
    assert_eq!(read.stands_for.as_deref(), Some("/foreign/release"));
    assert_eq!(model(&v3(json!({})), 0).unwrap().stands_for, None);
    assert_eq!(model(&v3(json!({"stands_for": ["/foreign/a"]})), 0), Err(1));
    assert_eq!(
        model(&task(json!({"stands_for": "/foreign/release"})), 0),
        Err(1)
    );
}

fn through(state: &str, status: Option<&str>) -> Through {
    Through::Read(Reached {
        state: state.to_owned(),
        read: Some("/repos/notes/tasks/release.md".to_owned()),
        title: Some("Release Board".to_owned()),
        status: status.map(str::to_owned),
        status_ignored: false,
    })
}

#[test]
fn a_local_done_or_dropped_status_wins_over_the_far_tasks() {
    for own in ["done", "dropped"] {
        assert_eq!(status_through(own, &through("resolved", Some("open"))), own);
    }
}

#[test]
fn an_open_task_takes_the_far_status_once_resolved_and_keeps_its_own_otherwise() {
    assert_eq!(
        status_through("open", &through("resolved", Some("done"))),
        "done"
    );
    assert_eq!(
        status_through("open", &through("resolved", Some("open"))),
        "open"
    );
    assert_eq!(status_through("open", &through("resolved", None)), "open");
    for state in ["unmounted", "missing", "ambiguous", "unreadable"] {
        assert_eq!(
            status_through("open", &through(state, Some("done"))),
            "open",
            "{state}"
        );
    }
    let unavailable = Through::Unavailable(Unavailable {
        unavailable: "foreign::ref::not_found".to_owned(),
    });
    assert_eq!(status_through("open", &unavailable), "open");
}

#[test]
fn an_open_task_keeps_its_own_status_when_the_far_status_is_none_of_open_done_and_dropped() {
    for far in ["blocked", "closed", ""] {
        assert_eq!(
            status_through("open", &through("resolved", Some(far))),
            "open",
            "{far}"
        );
    }
    assert_eq!(
        status_through("open", &through("resolved", Some("dropped"))),
        "dropped"
    );
}
