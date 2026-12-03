//! The fields Flightdeck's project pages show: each list row's reason,
//! repositories and task and answer counts, and `show`'s answers, child
//! counts, decision authors, task holders, due days and summaries,
//! repository mounts and workspaces.

use super::*;

/// The project whose repositories are mounted: octo/notes, whose clone
/// /repos/notes reads, and crumbkit/board, which no mount reads.
const MOUNTED: &str = "/projects/mounted.md";

impl Boards {
    /// Runs `board --json call projects.<capability>` with `input` on the
    /// machine quokka, as places names it, and returns its output, which
    /// must answer.
    fn on_quokka(&self, capability: &str, input: &Value) -> Value {
        let target = format!("projects.{capability}");
        let (ran, _) = cached_with(
            self.personal.board.workdir(),
            None,
            Some(self.personal.cache.path()),
            PATH,
            &[("BOARD_MACHINE", "quokka")],
            &["--json", "call", &target, "--stdin"],
            input.to_string().as_bytes(),
        );
        assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
        json(&ran)["data"]["output"].clone()
    }

    /// The row `show` gives for the task at `path` in /projects/board.md.
    fn task_row(&self, path: &str) -> Value {
        (self.board()["tasks"].as_array().unwrap().iter())
            .find(|row| row["path"] == path)
            .cloned()
            .unwrap_or_else(|| panic!("{path} is not shown"))
    }
}

/// `count` words, `w1 w2 …`.
fn words(count: usize) -> String {
    let words: Vec<String> = (1..=count).map(|at| format!("w{at}")).collect();
    words.join(" ")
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
fn list_and_show_count_a_projects_open_and_done_tasks_alike_and_both_are_null_without_tasks() {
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
    let without = Boards::enabling(&["foreign", "plans", "projects"]);
    let listed = without.listed("/projects/board.md")["counts"].clone();
    assert_eq!(
        (&listed["tasks_open"], &listed["tasks_done"]),
        (&Value::Null, &Value::Null),
        "{listed}"
    );
    assert_eq!(without.board()["counts"]["tasks_open"], Value::Null);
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
        (&json!(2), &json!(2))
    );
    let listed = boards.listed("/projects/board.md")["counts"].clone();
    assert_eq!(
        (&listed["answers"], &listed["records"]),
        (&json!(2), &json!(2))
    );
}

#[test]
fn show_gives_each_child_its_open_tasks_and_waiting_questions_and_null_counts_when_their_calls_are_refused()
 {
    let child_of = |boards: &Boards| {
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
    let child = child_of(&Boards::new());
    assert_eq!(
        (&child["path"], &child["tasks_open"], &child["questions"]),
        (&json!("/projects/board-app.md"), &json!(2), &json!(1)),
        "{child}"
    );
    let child = child_of(&Boards::enabling(&["foreign", "projects"]));
    assert_eq!(
        (&child["tasks_open"], &child["questions"]),
        (&Value::Null, &Value::Null),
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
fn a_claimed_task_with_a_due_day_and_a_body_gives_all_three_and_a_bare_task_gives_nulls() {
    let boards = Boards::new();
    boards
        .personal
        .write(
            "tasks/ship-list.md",
            &markdown(
                json!({"$type": "tasks/task/v3", "title": "Ship list", "status": "open",
                    "parent": "/tasks/ship.md", "owner": {"session": "local_0a1b"},
                    "due": "2026-12-10"}),
                "\n\n  The list prints   each project.  \nA second line.\n",
            ),
        )
        .write(
            "tasks/track.md",
            &markdown(
                json!({"$type": "tasks/task/v3", "title": "Track the release",
                    "status": "open", "stands_for": "/foreign/release", "due": "2026-12-11"}),
                &format!("{}\n", words(40)),
            ),
        );
    let claimed = boards.task_row("/tasks/ship-list.md");
    assert_eq!(
        (&claimed["claimed_by"], &claimed["due"], &claimed["summary"]),
        (
            &json!({"session": "local_0a1b"}),
            &json!("2026-12-10"),
            &json!("The list prints each project.")
        ),
        "{claimed}"
    );
    let bare = boards.task_row("/tasks/ship-show.md");
    assert_eq!(
        (&bare["claimed_by"], &bare["due"], &bare["summary"]),
        (&Value::Null, &Value::Null, &Value::Null),
        "{bare}"
    );
    let stand_in = boards.task_row("/tasks/track.md");
    assert_eq!(
        (&stand_in["due"], &stand_in["summary"]),
        (&json!("2026-12-11"), &json!(format!("{}…", words(25)))),
        "{stand_in}"
    );
}

#[test]
fn a_repository_lists_this_boards_mounts_whose_clone_has_its_origin_and_one_no_mount_reads_lists_none()
 {
    let boards = Boards::new();
    boards.personal.write(
        "projects/mounted.md",
        &project(
            "Mounted",
            "active",
            &json!({"repositories": ["/repositories/octo/notes",
                "/repositories/crumbkit/board"]}),
        ),
    );
    let output = boards.call("show", &json!({"path": MOUNTED}));
    let checkout = std::fs::canonicalize(boards.far.workdir()).unwrap();
    assert_eq!(
        output["repositories"],
        json!([
            {"path": "/repositories/octo/notes", "remote": "octo/notes", "code": null,
                "mounts": [{"path": "/repos/notes", "checkout": checkout.display().to_string(),
                    "follow": "main"}]},
            {"path": "/repositories/crumbkit/board", "remote": "crumbkit/board",
                "code": null, "mounts": []},
        ]),
        "{output}"
    );
}

#[test]
fn workspaces_lists_a_project_join_with_places_enabled_and_is_unavailable_without_places_while_other_sections_return()
 {
    let boards = Boards::enabling(&["tasks", "foreign", "plans", "places", "projects"]);
    boards.personal.write(
        "places/wombat/fix-login/projects/board.json",
        &json!({"$type": "places/workspace-project/v1",
            "workspace": "/places/wombat/fix-login", "project": "/projects/board.md",
            "workspace_id": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "since": "2026-10-07T09:00:00Z"})
        .to_string(),
    );
    let output = boards.on_quokka("show", &json!({"path": "/projects/board.md"}));
    let workspaces = output["workspaces"].as_array().unwrap_or_else(|| {
        panic!("{output}");
    });
    assert_eq!(
        (
            workspaces.len(),
            &workspaces[0]["path"],
            &workspaces[0]["status"]
        ),
        (
            1,
            &json!("/places/wombat/fix-login/projects/board"),
            &json!("unknown")
        ),
        "{output}"
    );
    let without = Boards::new().board();
    assert_eq!(
        without["workspaces"],
        json!({"unavailable": "board::plugin::not_enabled"})
    );
    assert_eq!(without["tasks"].as_array().unwrap().len(), 4);
}
