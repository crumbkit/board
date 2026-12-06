//! The fields Flightdeck's project pages show: each list row's reason,
//! repositories and task and answer counts, and `show`'s answers, child
//! counts, decision authors, task holders and due days.

use super::*;

impl Boards {
    /// The row `show` gives for the task at `path` in /projects/board.md.
    fn task_row(&self, path: &str) -> Value {
        (self.board()["tasks"].as_array().unwrap().iter())
            .find(|row| row["path"] == path)
            .cloned()
            .unwrap_or_else(|| panic!("{path} is not shown"))
    }
}

#[test]
fn list_gives_a_paused_projects_reason_and_null_for_an_active_one_and_each_projects_repositories() {
    let boards = Boards::new();
    let app = boards.listed("/projects/board-app.md");
    assert_eq!(
        (&app["reason"], &app["repositories"]),
        (&json!("Waits on Board"), &json!([]))
    );
    let board = boards.listed("/projects/board.md");
    assert_eq!(
        (&board["reason"], &board["repositories"]),
        (&Value::Null, &json!(["/repositories/crumbkit/board"]))
    );
    boards.far_at(&[(
        "projects/team.md",
        project(
            "Team",
            "active",
            &json!({"repositories": ["/repositories/octo/notes"]}),
        ),
    )]);
    let team = boards.listed("/repos/notes/projects/team.md");
    assert_eq!(
        team["repositories"],
        json!(["/repos/notes/repositories/octo/notes"])
    );
}

#[test]
fn list_and_show_count_a_projects_open_and_done_tasks_alike_and_a_project_without_tasks_counts_none()
 {
    let boards = Boards::new();
    let listed = boards.listed("/projects/board.md")["counts"].clone();
    let shown = boards.board()["counts"].clone();
    assert_eq!(
        (&listed["tasks_open"], &listed["tasks_done"]),
        (&json!(3), &json!(1)),
        "{listed}"
    );
    assert_eq!(
        (&listed["tasks_open"], &listed["tasks_done"]),
        (&shown["tasks_open"], &shown["tasks_done"])
    );
    assert_eq!(
        boards.listed("/projects/home.md")["counts"]["tasks_open"],
        0
    );
}

#[test]
fn show_lists_answers_newest_first_with_their_questions_text_outside_records_and_a_missing_question_reads_null()
 {
    let boards = Boards::new();
    boards.personal.write(
        "projects/board/answers/later.json",
        &json!({"$type": "plans/answer/v1",
            "question": "/projects/board/questions/gone",
            "words": "The later way", "choice": "b",
            "answered": "2026-10-05T11:00:00+02:00"})
        .to_string(),
    );
    let output = boards.board();
    assert_eq!(
        output["answers"],
        json!([
            {"path": "/projects/board/answers/later", "question": null, "option": "b",
                "text": "The later way", "answered": "2026-10-05T09:00:00Z"},
            {"path": "/projects/board/answers/answered", "question": "Which way?",
                "option": null, "text": "This way", "answered": "2026-10-03T09:00:00Z"},
        ]),
        "{output}"
    );
    let kinds: Vec<&Value> = (output["records"].as_array().unwrap().iter())
        .map(|row| &row["type"])
        .collect();
    assert!(!kinds.contains(&&json!("plans/answer/v1")), "{output}");
    assert_eq!(
        (&output["counts"]["answers"], &output["counts"]["records"]),
        (&json!(2), &json!(1))
    );
    let listed = boards.listed("/projects/board.md")["counts"].clone();
    assert_eq!(
        (&listed["answers"], &listed["records"]),
        (&json!(2), &json!(1))
    );
}

#[test]
fn show_gives_each_child_its_open_tasks_and_waiting_questions() {
    let boards = Boards::new();
    let child = {
        boards
            .personal
            .write(
                "projects/board-app.md",
                &project(
                    "Board app",
                    "paused",
                    &json!({"reason": "Waits on Board", "parent": "/projects/board.md",
                        "tasks": ["/tasks/ship.md"]}),
                ),
            )
            .write(
                "projects/board-app/questions/which.json",
                &question("2026-10-06T09:00:00Z"),
            );
        boards.board()["children"][0].clone()
    };
    assert_eq!(
        (&child["path"], &child["tasks_open"], &child["questions"]),
        (&json!("/projects/board-app.md"), &json!(2), &json!(1)),
        "{child}"
    );
}

#[test]
fn a_decision_gives_who_decided_and_one_that_names_nobody_gives_null() {
    let boards = Boards::new();
    boards.personal.write(
        "projects/board/decisions/unsigned.json",
        &json!({"$type": "plans/decision/v1", "decision": "Keep one name",
            "why": "One field", "decided": "2026-10-03T09:00:00Z"})
        .to_string(),
    );
    let decisions = boards.board()["decisions"].clone();
    assert_eq!(
        decisions,
        json!([
            {"path": "/projects/board/decisions/plugin", "decision": "Build a plugin",
                "decided": "2026-10-04T09:00:00Z", "by": {"session": "local_0a1b"}},
            {"path": "/projects/board/decisions/unsigned", "decision": "Keep one name",
                "decided": "2026-10-03T09:00:00Z", "by": null},
        ])
    );
}

#[test]
fn a_claimed_task_with_a_due_day_gives_both_and_a_bare_task_gives_nulls() {
    let boards = Boards::new();
    boards.personal.write(
        "tasks/ship-list.md",
        &markdown(
            json!({"$type": "tasks/task/v3", "title": "Ship list", "status": "open",
                    "parent": "/tasks/ship.md", "owner": {"session": "local_0a1b"},
                    "due": "2026-12-10"}),
            "The list prints each project.\n",
        ),
    );
    let claimed = boards.task_row("/tasks/ship-list.md");
    assert_eq!(
        (&claimed["claimed_by"], &claimed["due"]),
        (&json!({"session": "local_0a1b"}), &json!("2026-12-10")),
        "{claimed}"
    );
    let bare = boards.task_row("/tasks/ship-show.md");
    assert_eq!(
        (&bare["claimed_by"], &bare["due"]),
        (&Value::Null, &Value::Null),
        "{bare}"
    );
}

#[test]
fn show_gives_the_project_its_sub_projects_tasks_and_the_other_sections_and_no_others() {
    let output = Boards::new().board();
    let mut sections: Vec<&str> = output
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    sections.sort_unstable();
    assert_eq!(
        sections,
        [
            "answers",
            "children",
            "counts",
            "decisions",
            "last_activity",
            "project",
            "questions",
            "records",
            "repositories",
            "tasks"
        ],
        "{output}"
    );
}
