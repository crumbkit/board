//! What belongs to a project beyond the root tasks it lists: a record under
//! its folder, and a record anywhere whose references name it. `show` puts
//! such a task in `tasks` with its subtree, and any other such record in
//! `records` with the pointers that name the project.

use super::*;

/// The paths of the task rows `show` gives for /projects/board.md, each with
/// its depth.
fn task_rows(boards: &Boards) -> Vec<(String, u64)> {
    (boards.board()["tasks"].as_array().unwrap().iter())
        .map(|row| {
            (
                row["path"].as_str().unwrap().to_owned(),
                row["depth"].as_u64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn a_task_that_names_the_project_in_any_reference_is_shown_with_its_subtree_and_one_naming_another_is_not()
 {
    let boards = Boards::new();
    boards
        .personal
        .write(
            "tasks/web.md",
            &task("Web", "open", &json!({"refs": ["/projects/board.md"]})),
        )
        .write(
            "tasks/web-child.md",
            &task("Web child", "done", &json!({"parent": "/tasks/web.md"})),
        )
        .write(
            "tasks/brief.md",
            &task("Brief", "open", &json!({"brief": "/projects/board.md"})),
        )
        .write(
            "tasks/other.md",
            &task("Other", "open", &json!({"refs": ["/projects/home.md"]})),
        );
    assert_eq!(
        task_rows(&boards),
        [
            ("/tasks/ship.md".to_owned(), 0),
            ("/tasks/ship-list.md".to_owned(), 1),
            ("/tasks/ship-show.md".to_owned(), 1),
            ("/tasks/track.md".to_owned(), 0),
            ("/tasks/brief.md".to_owned(), 0),
            ("/tasks/web.md".to_owned(), 0),
            ("/tasks/web-child.md".to_owned(), 1),
        ]
    );
    let counts = boards.listed("/projects/board.md")["counts"].clone();
    assert_eq!(
        (&counts["tasks_open"], &counts["tasks_done"]),
        (&json!(5), &json!(2)),
        "{counts}"
    );
    let home = boards.call("show", &json!({"path": "/projects/home.md"}));
    let paths: Vec<&str> = (home["tasks"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["/tasks/other.md"], "{home}");
}

#[test]
fn a_task_under_the_projects_folder_is_shown_with_its_tasks_and_not_among_its_records() {
    let boards = Boards::new();
    boards.personal.write(
        "projects/board/tasks/inside.md",
        &task("Inside", "open", &json!({})),
    );
    let output = boards.board();
    let rows: Vec<&Value> = (output["tasks"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    assert!(
        rows.contains(&&json!("/projects/board/tasks/inside.md")),
        "{output}"
    );
    let records: Vec<&Value> = (output["records"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    assert!(
        !records.contains(&&json!("/projects/board/tasks/inside.md")),
        "{output}"
    );
}

#[test]
fn a_decision_outside_the_folder_that_names_the_project_is_among_its_records_with_its_pointer_and_one_naming_another_is_not()
 {
    let boards = Boards::new();
    let decision = |refs: &str| {
        json!({"$type": "plans/decision/v1", "decision": "Share the plugin",
            "why": "Two projects", "by": {"session": "local_0a1b"},
            "decided": "2026-10-05T09:00:00Z", "refs": [refs]})
        .to_string()
    };
    boards
        .personal
        .write(
            "projects/home/decisions/shared.json",
            &decision("/projects/board.md"),
        )
        .write(
            "projects/home/decisions/own.json",
            &decision("/projects/home.md"),
        );
    let output = boards.board();
    assert_eq!(
        output["records"],
        json!([
            {"path": "/projects/board/questions/answered", "type": "plans/question/v1",
                "pointers": [], "code": null},
            {"path": "/projects/home/decisions/shared", "type": "plans/decision/v1",
                "pointers": ["/refs/0"], "code": null},
        ]),
        "{output}"
    );
    let decisions: Vec<&Value> = (output["decisions"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    assert_eq!(decisions, [&json!("/projects/board/decisions/plugin")]);
    assert_eq!(output["counts"]["records"], 2);
}

#[test]
fn a_root_task_whose_reference_is_broken_is_one_row_with_the_references_code_and_a_sound_one_has_none()
 {
    let boards = Boards::new();
    boards.personal.write(
        "projects/gone.md",
        &project(
            "Gone",
            "active",
            &json!({"tasks": ["/tasks/gone.md", "/tasks/track.md"]}),
        ),
    );
    let output = boards.call("show", &json!({"path": "/projects/gone.md"}));
    let rows: Vec<(&Value, &Value)> = (output["tasks"].as_array().unwrap().iter())
        .map(|row| (&row["path"], &row["code"]))
        .collect();
    assert_eq!(
        rows,
        [
            (&json!("/tasks/gone.md"), &json!("board::ref::dangling")),
            (&json!("/tasks/track.md"), &Value::Null),
        ],
        "{output}"
    );
}

#[test]
fn a_record_under_the_folder_that_board_cannot_read_carries_its_code_a_sound_one_has_none_and_an_unread_referrer_is_not_found()
 {
    let boards = Boards::new();
    let decision = |refs: &str, sound: bool| {
        let decided = if sound {
            json!("2026-10-05T09:00:00Z")
        } else {
            json!(5)
        };
        json!({"$type": "plans/decision/v1", "decision": "Share the plugin",
            "why": "Two projects", "by": {"session": "local_0a1b"}, "decided": decided,
            "refs": [refs]})
        .to_string()
    };
    boards
        .personal
        .write(
            "projects/board/broken.md",
            &project("Broken", "active", &json!({"reason": "Not paused"})),
        )
        .write(
            "projects/home/decisions/broken.json",
            &decision("/projects/board.md", false),
        )
        .write(
            "projects/home/decisions/sound.json",
            &decision("/projects/board.md", true),
        );
    let output = boards.board();
    let rows: Vec<(&str, bool)> = (output["records"].as_array().unwrap().iter())
        .map(|row| {
            let code = &row["code"];
            assert!(code.is_null() || code.is_string(), "{row}");
            (row["path"].as_str().unwrap(), code.is_string())
        })
        .collect();
    assert!(
        rows.contains(&("/projects/board/broken.md", true)),
        "{output}"
    );
    // Board indexes the references of a record that passes its schema
    // only, so `board.refs` cannot name a referrer it cannot read.
    assert!(
        !rows
            .iter()
            .any(|(path, _)| *path == "/projects/home/decisions/broken"),
        "{output}"
    );
    assert!(
        rows.contains(&("/projects/home/decisions/sound", false)),
        "{output}"
    );
}
