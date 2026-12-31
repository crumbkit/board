//! The text a plugin call prints to a person at a terminal
//! (STANDARDS.md 26), from its output alone.

use super::*;
use board_cli::render::plugins::plain::plain;

#[test]
fn an_output_with_a_line_prints_only_that_line() {
    let output = json!({"line": "No questions are waiting for you.", "count": 0, "questions": []});
    assert_eq!(plain(&output), "No questions are waiting for you.");
}

#[test]
fn tasks_available_prints_each_group_with_a_line_per_task_and_its_total() {
    let task = |path: &str, title: &str| json!({"path": path, "title": title, "tags": ["a"], "owner": null, "repo": "notes"});
    let section = |tasks: Vec<Value>, total: usize| json!({"tasks": tasks, "total": total});
    let output = json!({
        "available": section(vec![task("/tasks/a.md", "Fix the door"), task("/tasks/b.md", "Paint")], 1327),
        "cross_repo": [],
        "due_soon": section(vec![], 0),
        "held": section(vec![task("/tasks/c.md", "Wait for parts")], 1),
        "repos": ["notes"],
        "stale": section(vec![], 0),
        "unreadable": {},
        "unreadable_repos": [],
        "without_context": section(vec![], 0),
    });
    let expected = "\
available:
  tasks (2):
    /tasks/a.md  Fix the door
    /tasks/b.md  Paint
  total: 1327
cross_repo: none
due_soon:
  tasks: none
  total: 0
held:
  tasks (1):
    /tasks/c.md  Wait for parts
  total: 1
repos (1):
  notes
stale:
  tasks: none
  total: 0
unreadable: none
unreadable_repos: none
without_context:
  tasks: none
  total: 0";
    assert_eq!(plain(&output), expected);
}

#[test]
fn projects_new_prints_each_field_and_leaves_out_a_null() {
    let output = json!({"path": "/projects/house.md", "parent": null, "created": true, "count": 2});
    let expected = "count: 2\ncreated: true\npath: /projects/house.md";
    assert_eq!(plain(&output), expected);
}

#[test]
fn a_list_item_names_its_path_and_the_first_of_title_question_name_or_line() {
    let output = json!({"items": [
        {"path": "/questions/q1", "question": "Which colour?", "name": "later"},
        {"path": "/projects/p.md", "name": "house"},
        {"path": "/runs/r1", "line": "Ran 3 cases."},
    ]});
    let expected = "items (3):\n  /questions/q1  Which colour?\n  /projects/p.md  house\n  /runs/r1  Ran 3 cases.";
    assert_eq!(plain(&output), expected);
}

#[test]
fn a_list_item_without_a_path_or_a_named_field_prints_its_json_on_one_line() {
    let output =
        json!({"rules": [{"rule": "/rules/a", "kind": "standing"}, {"path": "/a"}, [1, 2]]});
    let expected =
        "rules (3):\n  {\"kind\":\"standing\",\"rule\":\"/rules/a\"}\n  {\"path\":\"/a\"}\n  [1,2]";
    assert_eq!(plain(&output), expected);
}

#[test]
fn a_control_character_in_a_key_or_a_value_prints_escaped() {
    let output =
        json!({"ti\ntle": "one\u{1b}[2Jtwo", "items": [{"path": "/a\r", "title": "b\u{202e}c"}]});
    let text = plain(&output);
    assert_eq!(
        text,
        "items (1):\n  /a\\r  b\\u{202e}c\nti\\ntle: one\\u{1b}[2Jtwo"
    );
    assert!(!text.contains(['\u{1b}', '\r', '\u{202e}']), "{text:?}");
}

#[test]
fn an_output_with_no_field_to_show_prints_an_empty_object_as_a_pipe_does() {
    assert_eq!(plain(&json!({})), "{}");
    assert_eq!(plain(&json!({"parent": null, "owner": null})), "{}");
}
