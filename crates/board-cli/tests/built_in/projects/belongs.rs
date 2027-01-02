//! What belongs to a project beyond the root tasks it lists: a record under
//! its folder, and a record anywhere whose references name it. `show` puts
//! such a task in `tasks` with its subtree, and any other such record in
//! `records` with the pointers that name the project. The trees hold v2
//! tasks as well as v3 ones.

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

/// Writes a question, its answer and a decision that name `project` at the
/// board's own `/questions/`, `/answers/` and `/decisions/`, each named
/// `name`, the question and answer of type `version`, such as `v3`.
fn filed(board: &Personal, name: &str, project: &str, day: u8, version: &str) {
    let at = |hour: u8| format!("2026-10-{day:02}T{hour:02}:00:00Z");
    let by = json!({"person": "ana"});
    board
        .write(
            &format!("questions/{name}.json"),
            &json!({"$type": format!("plans/question/{version}"), "question": format!("Which way, {name}?"),
                "by": by, "asked": at(8), "status": "open", "refs": [project]})
            .to_string(),
        )
        .write(
            &format!("answers/{name}.json"),
            &json!({"$type": format!("plans/answer/{version}"), "question": format!("/questions/{name}"),
                "words": format!("This way, {name}"), "answered": at(9)})
            .to_string(),
        )
        .write(
            &format!("decisions/{name}.json"),
            &json!({"$type": "plans/decision/v1", "decision": format!("Build {name}"),
                "why": "It is needed", "by": by, "decided": at(10), "refs": [project]})
            .to_string(),
        );
}

/// The paths of the rows in `output`'s `section`.
fn paths<'a>(output: &'a Value, section: &str) -> Vec<&'a str> {
    (output[section].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap())
        .collect()
}

/// The plans plugin files a decision at `/decisions/` and an answer at
/// `/answers/`, where an earlier one lies under its project's folder. Both
/// are listed and counted, each once.
#[test]
fn a_decision_and_an_answer_filed_outside_the_folder_are_listed_and_counted_with_those_under_it() {
    let boards = Boards::new();
    filed(&boards.personal, "ours", "/projects/board.md", 6, "v3");
    filed(&boards.personal, "theirs", "/projects/home.md", 7, "v2");
    let output = boards.board();
    assert_eq!(
        paths(&output, "decisions"),
        ["/decisions/ours", "/projects/board/decisions/plugin"],
        "{output}"
    );
    assert_eq!(
        output["decisions"][0],
        json!({"path": "/decisions/ours", "decision": "Build ours",
            "decided": "2026-10-06T10:00:00Z", "by": {"person": "ana"}})
    );
    assert_eq!(
        paths(&output, "answers"),
        ["/answers/ours", "/projects/board/answers/answered"],
        "{output}"
    );
    assert_eq!(
        output["answers"][0],
        json!({"path": "/answers/ours", "question": "Which way, ours?", "option": null,
            "text": "This way, ours", "answered": "2026-10-06T09:00:00Z"})
    );
    assert_eq!(
        paths(&output, "records"),
        ["/projects/board/questions/answered", "/questions/ours"],
        "{output}"
    );
    assert_eq!(output["last_activity"], "2026-10-06T10:00:00Z");
    let row = boards.listed("/projects/board.md");
    assert_eq!(row["counts"], output["counts"]);
    let counted = ["questions", "decisions", "answers", "records"].map(|key| &row["counts"][key]);
    assert_eq!(counted, [1, 2, 2, 2].map(|count| json!(count)).each_ref());

    let home = boards.call("show", &json!({"path": "/projects/home.md"}));
    assert_eq!(paths(&home, "decisions"), ["/decisions/theirs"], "{home}");
    assert_eq!(paths(&home, "answers"), ["/answers/theirs"], "{home}");
}

/// A Markdown note that claims no type and links to the project is listed
/// among its records, and the plans plugin's folders are not asked about it.
#[test]
fn a_note_with_no_type_that_links_to_the_project_leaves_show_working() {
    let boards = Boards::new();
    filed(&boards.personal, "ours", "/projects/board.md", 6, "v3");
    (boards.personal).write("notes/plain.md", "See [the board](/projects/board.md).\n");
    let output = boards.board();
    assert!(
        paths(&output, "records").contains(&"/notes/plain.md"),
        "{output}"
    );
    assert_eq!(paths(&output, "answers")[0], "/answers/ours", "{output}");
}

/// A question at `/questions/` that still waits is listed by its refs, and
/// its answer moves it out.
#[test]
fn a_question_filed_outside_the_folder_waits_until_an_answer_names_it() {
    let boards = Boards::new();
    filed(&boards.personal, "ours", "/projects/board.md", 6, "v3");
    (boards.personal.board).write("answers/ours.json", board_scenario::Item::Deleted);
    let output = boards.board();
    assert_eq!(
        paths(&output, "questions"),
        ["/projects/board/questions/waiting", "/questions/ours"],
        "{output}"
    );
    assert_eq!(
        paths(&output, "answers"),
        ["/projects/board/answers/answered"]
    );
}

/// A `tasks/task/v2` task titled `title` with `status` and `fields`.
fn v2_task(title: &str, status: &str, fields: &Value) -> String {
    task(title, status, fields).replacen("tasks/task/v3", "tasks/task/v2", 1)
}

#[test]
fn v2_tasks_below_a_v3_root_are_shown_and_counted_by_their_status_whatever_their_kind() {
    let boards = Boards::new();
    let under = |parent: &str| json!({ "parent": parent });
    let ship = under("/tasks/ship.md");
    boards
        .personal
        .write("tasks/a.md", &v2_task("A open", "open", &ship))
        .write("tasks/b.md", &v2_task("B done", "done", &ship))
        .write("tasks/c.md", &v2_task("C dropped", "dropped", &ship))
        .write("tasks/c1.md", &task("New", "done", &under("/tasks/c.md")))
        .write(
            "tasks/d.md",
            &v2_task(
                "D project",
                "open",
                &json!({"parent": "/tasks/ship.md", "kind": "project", "due": "2026-10-09",
                    "owner": {"person": "ana"}}),
            ),
        )
        .write(
            "tasks/d1.md",
            &v2_task("Old", "open", &under("/tasks/d.md")),
        );
    let row = |path: &str, depth: u64, status: &str| (path.to_owned(), depth, status.to_owned());
    assert_eq!(
        boards.tasks(),
        [
            row("/tasks/ship.md", 0, "open"),
            row("/tasks/a.md", 1, "open"),
            row("/tasks/b.md", 1, "done"),
            row("/tasks/c.md", 1, "dropped"),
            row("/tasks/c1.md", 2, "done"),
            row("/tasks/d.md", 1, "open"),
            row("/tasks/d1.md", 2, "open"),
            row("/tasks/ship-list.md", 1, "open"),
            row("/tasks/ship-show.md", 1, "done"),
            row("/tasks/track.md", 0, "open"),
        ]
    );
    let shown = boards.board();
    // A v2 task's schema refuses a v3 parent, which leaves the task whole.
    assert_eq!(
        boards.checked("/tasks/d.md")["/tasks/d.md"].as_deref(),
        Some("board::ref::wrong_type")
    );
    assert_eq!(
        shown["tasks"][5],
        json!({"path": "/tasks/d.md", "title": "D project", "status": "open", "depth": 1,
            "parent": "/tasks/ship.md", "code": null, "claimed_by": {"person": "ana"},
            "due": "2026-10-09"})
    );
    let listed = boards.listed("/projects/board.md");
    for counts in [&shown["counts"], &listed["counts"]] {
        assert_eq!(
            (
                &counts["tasks"],
                &counts["tasks_open"],
                &counts["tasks_done"]
            ),
            (&json!(2), &json!(6), &json!(3)),
            "{counts}"
        );
    }
    let home = boards.call("show", &json!({"path": "/projects/home.md"}));
    assert_eq!(home["children"][0]["path"], "/projects/board.md");
    assert_eq!(home["children"][0]["tasks_open"], 6, "{home}");
}

#[test]
fn a_v2_task_that_fails_its_schema_or_is_a_json_record_is_left_out_and_its_sound_twin_is_counted() {
    let boards = Boards::new();
    let ship = json!({"parent": "/tasks/ship.md"});
    let json_task = json!({"$type": "tasks/task/v2", "title": "JSON", "status": "open",
        "parent": "/tasks/ship.md"});
    boards
        .personal
        .write(
            "tasks/broken.md",
            &v2_task(
                "Broken",
                "open",
                &json!({"parent": "/tasks/ship.md", "due": "soon"}),
            ),
        )
        .write("tasks/json.json", &json_task.to_string())
        .write("tasks/sound.md", &v2_task("Sound", "open", &ship));
    let paths: Vec<String> = task_rows(&boards).into_iter().map(|row| row.0).collect();
    assert_eq!(
        paths,
        [
            "/tasks/ship.md",
            "/tasks/ship-list.md",
            "/tasks/ship-show.md",
            "/tasks/sound.md",
            "/tasks/track.md",
        ]
    );
    assert_eq!(
        boards.listed("/projects/board.md")["counts"]["tasks_open"],
        4
    );
}

#[test]
fn a_v2_task_is_placed_below_a_parent_in_its_own_board_and_not_below_one_in_another() {
    let boards = Boards::new();
    boards.far_at(&[
        ("tasks/release.md", task("Release", "open", &json!({}))),
        (
            "tasks/near.md",
            v2_task("Near", "open", &json!({"parent": "/tasks/release.md"})),
        ),
        (
            "projects/team.md",
            project("Team", "active", &json!({"tasks": ["/tasks/release.md"]})),
        ),
    ]);
    boards.personal.write(
        "tasks/across.md",
        &v2_task("Across", "open", &json!({ "parent": FAR })),
    );
    let team = boards.call("show", &json!({"path": "/repos/notes/projects/team.md"}));
    let paths: Vec<&Value> = (team["tasks"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    assert_eq!(paths, [FAR, "/repos/notes/tasks/near.md"], "{team}");
}

#[test]
fn a_v2_task_that_names_the_project_stays_among_its_records_and_its_v3_twin_starts_a_tree() {
    let boards = Boards::new();
    let brief = json!({"brief": "/projects/board.md"});
    boards
        .personal
        .write("tasks/old.md", &v2_task("Old", "open", &brief))
        .write("tasks/new.md", &task("New", "open", &brief));
    let rows = task_rows(&boards);
    assert!(rows.contains(&("/tasks/new.md".to_owned(), 0)), "{rows:?}");
    assert!(!rows.iter().any(|row| row.0 == "/tasks/old.md"), "{rows:?}");
    let output = boards.board();
    let records: Vec<&Value> = (output["records"].as_array().unwrap().iter())
        .filter(|row| row["path"].as_str().unwrap().starts_with("/tasks/"))
        .collect();
    assert_eq!(
        records,
        [&json!({"path": "/tasks/old.md", "type": "tasks/task/v2",
            "pointers": ["/brief"], "code": null})],
        "{output}"
    );
}

#[test]
fn list_and_show_stay_within_the_host_data_limit_when_large_records_name_several_projects() {
    let boards = Boards::new();
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "required": ["$type", "payload"],
        "properties": {
            "$type": {"const": "acme/report/v1"},
            "payload": {"type": "string"},
            "refs": {
                "type": "array",
                "items": {"type": "string", "format": "board-ref"}
            }
        }
    });
    boards.personal.write(
        ".board/types/acme/report/v1.schema.json",
        &schema.to_string(),
    );
    let targets = [
        "/projects/alpha.md",
        "/projects/beta.md",
        "/projects/gamma.md",
        "/projects/delta.md",
        "/projects/epsilon.md",
    ];
    for (index, path) in targets.iter().enumerate() {
        let name = path.trim_start_matches('/');
        boards
            .personal
            .write(name, &project(&format!("P{index}"), "active", &json!({})));
    }
    // 32 reports of ~256 KiB each referencing all 5 projects (~8 MiB on disk;
    // reading full bodies per project would exceed the 32 MiB host-data cap).
    let payload = "x".repeat(256 * 1024);
    for i in 0..32 {
        let report = json!({
            "$type": "acme/report/v1",
            "payload": payload,
            "refs": targets,
        });
        let path = if i < 4 {
            format!("projects/alpha/reports/r{i}.json")
        } else {
            format!("reports/r{i}.json")
        };
        boards.personal.write(&path, &report.to_string());
    }
    let output = boards.call("list", &json!({}));
    let rows = output["projects"].as_array().unwrap();
    for path in targets {
        let row = rows.iter().find(|r| r["path"] == path).unwrap();
        assert_eq!(row["counts"]["records"], 32, "{path}: {row}");
    }
    let shown = boards.call("show", &json!({"path": "/projects/alpha.md"}));
    assert_eq!(shown["counts"]["records"], 32);
}
