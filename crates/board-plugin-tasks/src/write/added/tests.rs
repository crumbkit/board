//! `stand_in`'s reading of `foreign.add`'s answer, on a real board whose
//! `foreign.add` is scripted: an answer with a path gives that path, and
//! one without it is `tasks::foreign::bad_output`.

use serde_json::json;

use super::*;
use crate::tests::real::{Race, Real};

const TARGET: &str = "/repos/work/tasks/release.md";

/// A board whose `foreign.add` answers `output`.
fn adding(output: Value) -> Real {
    Real::new(Race::Alone, &[], &[]).answering(move |target, _| {
        assert_eq!(target, "foreign.add");
        Ok(output.clone())
    })
}

#[test]
fn foreign_adds_answer_with_a_path_is_the_stand_ins_reference() {
    let host = adding(json!({"path": "/foreign/release", "created": true}));
    assert_eq!(
        stand_in(&host, "Release", TARGET).unwrap(),
        "/foreign/release"
    );
    let calls = host.calls.borrow();
    assert_eq!(calls[0].1, json!({"title": "Release", "target": TARGET}));
}

#[test]
fn foreign_adds_answer_without_a_path_is_bad_output_naming_the_target() {
    for output in [json!({}), json!({"path": 7})] {
        let refused = stand_in(&adding(output.clone()), "Release", TARGET).unwrap_err();
        assert_eq!(
            (refused.code.as_str(), &refused.fields["target"]),
            ("tasks::foreign::bad_output", &json!(TARGET)),
            "{output}"
        );
    }
}

const V3: &str = include_str!("../../../types/tasks/task/v3.schema.json");

/// A board whose own tree holds the v3 schema when `v3`, and whose
/// `foreign.add` answers with /foreign/release.
fn own_tree(v3: bool) -> Real {
    let own: &[(&str, &str)] = if v3 {
        &[(".board/types/tasks/task/v3.schema.json", V3)]
    } else {
        &[]
    };
    Real::new(Race::Alone, own, &[])
        .answering(|_, _| Ok(json!({"path": "/foreign/release", "created": true})))
}

/// `tasks add` of a task titled Track that stands for [`TARGET`], with
/// `extra`.
fn add_standing(host: &Real, extra: &Value) -> Result<Value, PluginError> {
    let mut input = json!({"title": "Track", "stands_for": TARGET});
    input
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    crate::write::add(host, &input)
}

#[test]
fn a_stand_in_is_written_as_v3_to_a_board_whose_own_tree_holds_the_v3_schema() {
    let host = own_tree(true);
    let added = add_standing(&host, &json!({})).unwrap();
    assert_eq!(added["path"], "/tasks/track.md");
    let text = host.own("tasks/track.md");
    assert!(
        text.contains("$type: \"tasks/task/v3\"")
            && text.contains("stands_for: \"/foreign/release\""),
        "{text}"
    );
    assert_eq!(host.calls.borrow().len(), 1);
}

#[test]
fn a_stand_in_is_refused_for_a_project_task_as_a_project_before_foreign_add_runs() {
    let host = own_tree(true);
    let refused = add_standing(&host, &json!({"kind": "project"})).unwrap_err();
    assert_eq!(refused.code, "tasks::add::project_kind");
    assert_eq!(host.calls.borrow().len(), 0);
    assert!(host.puts.borrow().is_empty());
}

#[test]
fn a_stand_in_is_refused_for_a_board_whose_own_tree_lacks_the_v3_schema_before_foreign_add_runs() {
    let host = own_tree(false);
    let refused = add_standing(&host, &json!({})).unwrap_err();
    assert_eq!(
        (refused.code.as_str(), &refused.fields["repo"]),
        ("tasks::add::no_v3_schema", &json!("/"))
    );
    assert_eq!(host.calls.borrow().len(), 0);
    assert!(host.puts.borrow().is_empty());
}
