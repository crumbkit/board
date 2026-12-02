//! What a reader reads of the far task through each stand-in, on a real
//! board whose `foreign.resolve` is scripted as the foreign plugin answers
//! it: a refusal of a whole call for one path that is no foreign
//! reference, and a row for each reference otherwise.

use board_model::{PluginCode, Refusal};
use serde_json::{Map, Value, json};

use super::*;
use crate::listing::{listing, read_standing};
use crate::task::Reached;
use crate::tests::real::{Race, Real};

const V3: &str = include_str!("../../types/tasks/task/v3.schema.json");
const FOREIGN: &str =
    include_str!("../../../board-plugin-foreign/types/foreign/ref/v1.schema.json");

/// A v3 task in the board's own tree that stands for `reference`.
fn stand_in(title: &str, reference: &str) -> String {
    format!(
        "---\n$type: tasks/task/v3\ntitle: {title}\nstatus: open\nstands_for: \"{reference}\"\n---\n"
    )
}

/// The board, holding the v3 and foreign schemas, the foreign references
/// `references` under /foreign/, and `tasks` under /tasks/, each by name.
fn board(references: &[&str], tasks: &[(String, String)]) -> Real {
    let reference = json!({"$type": "foreign/ref/v1", "title": "Far"}).to_string();
    let mut own: Vec<(String, String)> = vec![
        (
            ".board/types/tasks/task/v3.schema.json".to_owned(),
            V3.to_owned(),
        ),
        (
            ".board/types/foreign/ref/v1.schema.json".to_owned(),
            FOREIGN.to_owned(),
        ),
    ];
    own.extend((references.iter()).map(|name| (format!("foreign/{name}.json"), reference.clone())));
    own.extend((tasks.iter()).map(|(name, text)| (format!("tasks/{name}.md"), text.clone())));
    let pairs: Vec<(&str, &str)> = (own.iter())
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    Real::new(Race::Alone, &pairs, &[])
}

/// The foreign plugin's refusal with `code`, naming `path` when given.
fn foreign_refusal(code: &str, path: Option<&str>) -> Refusal {
    let plugin = "foreign".parse().unwrap();
    let mut fields = Map::new();
    if let Some(path) = path {
        fields.insert("path".to_owned(), json!(path));
    }
    Refusal::plugin(
        PluginCode::parse(&plugin, code.to_owned()).unwrap(),
        format!("{code} for the test"),
        fields,
    )
}

/// `foreign.resolve` as the foreign plugin answers it: refused for the
/// whole call when a path is in `refused`, else a resolved row with
/// `status` for each path.
fn resolving(
    status: &'static str,
    refused: &'static [(&'static str, &'static str)],
) -> impl Fn(&str, &Value) -> Result<Value, Box<Refusal>> {
    move |target, input| {
        assert_eq!(target, "foreign.resolve");
        let paths: Vec<&str> = (input["paths"].as_array().unwrap().iter())
            .map(|path| path.as_str().unwrap())
            .collect();
        if let Some((path, code)) = (refused.iter()).find(|(path, _)| paths.contains(path)) {
            return Err(Box::new(foreign_refusal(code, Some(path))));
        }
        let rows: Vec<Value> = (paths.iter())
            .map(|path| {
                json!({"path": path, "state": "resolved", "read": "/repos/far/tasks/release.md",
                    "title": "Release Board", "status": status})
            })
            .collect();
        Ok(json!({"rows": rows}))
    }
}

/// What `followed` reads for each task of `host`'s own tree, with the
/// tasks it changed.
fn read(host: &Real) -> (Vec<Task>, Throughs) {
    let (_, rows) = listing(host).unwrap();
    let (mut tasks, _, standing) = read_standing(&rows, &["/".to_owned()], 0);
    let throughs = followed(host, &mut tasks, &standing);
    (tasks, throughs)
}

/// The paths each `foreign.resolve` call asked for.
fn asked(host: &Real) -> Vec<Vec<String>> {
    (host.calls.borrow().iter())
        .map(|(_, input)| serde_json::from_value(input["paths"].clone()).unwrap())
        .collect()
}

fn resolved(status: &str) -> Through {
    Through::Read(Reached {
        state: "resolved".to_owned(),
        read: Some("/repos/far/tasks/release.md".to_owned()),
        title: Some("Release Board".to_owned()),
        status: Some(status.to_owned()),
        status_ignored: false,
    })
}

fn unavailable(code: &str) -> Through {
    Through::Unavailable(Unavailable {
        unavailable: code.to_owned(),
    })
}

fn named(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    (pairs.iter())
        .map(|(name, reference)| ((*name).to_owned(), stand_in(name, reference)))
        .collect()
}

#[test]
fn a_dangling_stand_in_is_unavailable_alone_and_a_healthy_one_beside_it_still_resolves() {
    let host = board(
        &["far"],
        &named(&[("healthy", "/foreign/far"), ("gone", "/foreign/gone")]),
    )
    .answering(resolving(
        "done",
        &[("/foreign/gone", "foreign::ref::not_found")],
    ));
    let (tasks, throughs) = read(&host);
    assert_eq!(throughs["/tasks/healthy.md"], resolved("done"));
    assert_eq!(
        throughs["/tasks/gone.md"],
        unavailable("foreign::ref::not_found")
    );
    let statuses: Vec<(&str, &str)> = (tasks.iter())
        .map(|task| (task.path.as_str(), task.status.as_str()))
        .collect();
    assert_eq!(
        statuses,
        [("/tasks/gone.md", "open"), ("/tasks/healthy.md", "done")]
    );
    assert_eq!(asked(&host), [["/foreign/far"]]);
}

#[test]
fn healthy_stand_ins_all_resolve_in_one_call() {
    let host = board(
        &["far", "near"],
        &named(&[("one", "/foreign/far"), ("two", "/foreign/near")]),
    )
    .answering(resolving("open", &[]));
    let (_, throughs) = read(&host);
    assert_eq!(
        throughs.values().collect::<Vec<_>>(),
        [&resolved("open"), &resolved("open")]
    );
    assert_eq!(asked(&host), [["/foreign/far", "/foreign/near"]]);
}

#[test]
fn a_reference_resolve_refuses_by_its_path_is_unavailable_alone_and_the_rest_resolve_again() {
    let host = board(
        &["far", "odd"],
        &named(&[("healthy", "/foreign/far"), ("odd", "/foreign/odd")]),
    )
    .answering(resolving(
        "open",
        &[("/foreign/odd", "foreign::ref::wrong_type")],
    ));
    let (_, throughs) = read(&host);
    assert_eq!(throughs["/tasks/healthy.md"], resolved("open"));
    assert_eq!(
        throughs["/tasks/odd.md"],
        unavailable("foreign::ref::wrong_type")
    );
    assert_eq!(
        asked(&host),
        [vec!["/foreign/far", "/foreign/odd"], vec!["/foreign/far"]]
    );
}

#[test]
fn a_refusal_that_names_no_path_leaves_every_stand_in_of_its_call_unavailable() {
    let host = board(
        &["far", "near"],
        &named(&[("one", "/foreign/far"), ("two", "/foreign/near")]),
    )
    .answering(|_, _| Err(Box::new(foreign_refusal("foreign::board::refused", None))));
    let (tasks, throughs) = read(&host);
    assert_eq!(
        throughs.values().collect::<Vec<_>>(),
        [
            &unavailable("foreign::board::refused"),
            &unavailable("foreign::board::refused")
        ]
    );
    assert!(tasks.iter().all(|task| task.status == "open"));
    assert_eq!(asked(&host).len(), 1);
}

#[test]
fn an_answer_with_another_count_of_rows_is_bad_output_for_each_stand_in_of_the_call() {
    let host = board(
        &["far", "near"],
        &named(&[("one", "/foreign/far"), ("two", "/foreign/near")]),
    )
    .answering(|_, input| {
        let path = &input["paths"][0];
        Ok(
            json!({"rows": [{"path": path, "state": "resolved", "read": null,
            "title": null, "status": null}]}),
        )
    });
    let (_, throughs) = read(&host);
    assert_eq!(
        throughs.values().collect::<Vec<_>>(),
        [
            &unavailable("tasks::foreign::bad_output"),
            &unavailable("tasks::foreign::bad_output")
        ]
    );
}

#[test]
fn a_far_status_outside_open_done_and_dropped_leaves_the_local_status_and_through_says_so() {
    let host = board(&["far"], &named(&[("blocked", "/foreign/far")]))
        .answering(resolving("blocked", &[]));
    let (tasks, throughs) = read(&host);
    assert_eq!(tasks[0].status, "open");
    let through = serde_json::to_value(&throughs["/tasks/blocked.md"]).unwrap();
    assert_eq!(
        (&through["status"], &through["status_ignored"]),
        (&json!("blocked"), &json!(true))
    );
    let host =
        board(&["far"], &named(&[("done", "/foreign/far")])).answering(resolving("done", &[]));
    let (tasks, throughs) = read(&host);
    assert_eq!(tasks[0].status, "done");
    let through = serde_json::to_value(&throughs["/tasks/done.md"]).unwrap();
    assert_eq!(through.get("status_ignored"), None);
}

/// The foreign plugin's source of `foreign.resolve`, which declares its
/// `MOST_PATHS`. This crate does not depend on the foreign plugin's, so the
/// test reads the constant from its source.
const RESOLVE_SOURCE: &str = include_str!("../../../board-plugin-foreign/src/resolve.rs");

/// The value of `pub const MOST_PATHS: usize = <n>;` in [`RESOLVE_SOURCE`].
fn foreign_most_paths() -> usize {
    let line = (RESOLVE_SOURCE.lines())
        .find_map(|line| line.strip_prefix("pub const MOST_PATHS: usize = "))
        .expect("resolve.rs declares MOST_PATHS");
    line.trim_end_matches(';').parse().unwrap()
}

#[test]
fn resolved_at_once_is_the_foreign_plugins_most_paths() {
    assert_eq!(RESOLVED_AT_ONCE, foreign_most_paths());
}

#[test]
fn stand_ins_past_resolves_limit_resolve_in_a_second_call_and_up_to_it_in_one() {
    let most = foreign_most_paths();
    for (count, calls) in [(most, vec![most]), (most + 1, vec![most, 1])] {
        let tasks: Vec<(String, String)> = (0..count)
            .map(|at| (format!("t{at:03}"), stand_in("Far", "/foreign/far")))
            .collect();
        let host = board(&["far"], &tasks).answering(move |target, input| {
            let paths = input["paths"].as_array().unwrap();
            assert!(paths.len() <= most, "foreign::resolve::too_many");
            resolving("open", &[])(target, input)
        });
        let (_, throughs) = read(&host);
        assert_eq!(throughs.len(), count);
        assert!(
            throughs
                .values()
                .all(|through| *through == resolved("open"))
        );
        let sizes: Vec<usize> = asked(&host).iter().map(Vec::len).collect();
        assert_eq!(sizes, calls, "{count} stand-ins");
    }
}
