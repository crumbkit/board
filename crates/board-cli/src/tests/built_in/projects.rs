//! The projects plugin through the binary, in a personal board that does
//! not commit and mounts a second board at /repos/notes, whose clone's
//! origin names its repository: `list` gives the projects of both boards
//! with each one's realm, `show` gives one project with everything that
//! belongs to it, a root task that stands for a far task reads that task
//! through its foreign reference with record ids off and on, and `board
//! check` holds a project's references to its own board.

use super::*;

/// The far task's stable id.
const ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
/// The far board's origin.
const ORIGIN: &str = "git@github.com:octo/notes.git";
/// The far task, as the personal board reads it through the mount.
const FAR: &str = "/repos/notes/tasks/release.md";

/// Runs git in `directory`, which must succeed.
#[expect(
    clippy::disallowed_methods,
    reason = "the far board's clone needs an origin remote, which only git sets"
)]
fn git(directory: &Path, arguments: &[&str]) {
    let ran = std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {arguments:?}: {ran:?}");
}

/// A Markdown record: `fields` as frontmatter, each value written as JSON,
/// which is YAML, then `body`.
#[expect(
    clippy::needless_pass_by_value,
    reason = "a caller builds the fields with json! in place"
)]
fn markdown(fields: Value, body: &str) -> String {
    let lines: Vec<String> = (fields.as_object().unwrap().iter())
        .map(|(key, value)| format!("{key}: {value}"))
        .collect();
    format!("---\n{}\n---\n{body}", lines.join("\n"))
}

/// A `projects/project/v1` record titled `title` with `fields` beside its
/// type, title and status.
fn project(title: &str, status: &str, fields: &Value) -> String {
    let mut record = json!({"$type": "projects/project/v1", "title": title, "status": status});
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    markdown(record, &format!("# {title}\n"))
}

/// A `tasks/task/v3` task titled `title` with `status` and `fields`.
fn task(title: &str, status: &str, fields: &Value) -> String {
    let mut record = json!({"$type": "tasks/task/v3", "title": title, "status": status});
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    markdown(record, "")
}

/// A record of the plans plugin, as its schema admits it.
fn question(asked: &str) -> String {
    json!({"$type": "plans/question/v1", "question": "Which way?",
        "by": {"session": "local_0a1b"}, "asked": asked, "status": "open"})
    .to_string()
}

/// The personal board, enabling `plugins`, and the far board it mounts at
/// /repos/notes, which holds a task with an id and a project of its own.
struct Boards {
    personal: Personal,
    /// The far board's repository, which the mount names.
    far: Scenario,
}

impl Boards {
    fn new() -> Self {
        Self::enabling(&["tasks", "foreign", "plans", "projects"])
    }

    fn enabling(plugins: &[&str]) -> Self {
        let personal = Personal::enabling(plugins);
        let far_task = format!(
            "---\n$id: \"{ID}\"\n$type: tasks/task/v3\ntitle: Release Board\nstatus: open\n---\n"
        );
        let (far, commit) = repository(
            &["tasks", "projects"],
            &[
                ("tasks/release.md", far_task),
                ("projects/team.md", project("Team", "active", &json!({}))),
            ],
        );
        git(far.workdir(), &["remote", "add", "origin", ORIGIN]);
        personal.write("repos/notes.json", &mount_of(&far.path(), commit));
        let boards = Self { personal, far };
        boards.seed();
        boards
    }

    /// Writes the personal board's projects, tasks and plans records: a
    /// three-level tree home > board > board-app, where board lists two
    /// root tasks, one of which stands for the far task.
    fn seed(&self) {
        let personal = &self.personal;
        personal
            .write("projects/home.md", &project("Home", "active", &json!({})))
            .write(
                "projects/board.md",
                &markdown(
                    json!({
                        "$type": "projects/project/v1",
                        "title": "Board",
                        "status": "active",
                        "parent": "/projects/home.md",
                        "repositories": ["/repositories/crumbkit/board"],
                        "tasks": ["/tasks/ship.md", "/tasks/track.md"],
                    }),
                    "# Board\n\nThe brief.\n",
                ),
            )
            .write(
                "projects/board-app.md",
                &project(
                    "Board app",
                    "paused",
                    &json!({"reason": "Waits on Board", "parent": "/projects/board.md"}),
                ),
            )
            .write(
                "repositories/crumbkit/board.json",
                &json!({"$type": "board/repo/v2", "remote": "crumbkit/board"}).to_string(),
            )
            .write(
                "repositories/octo/notes.json",
                &json!({"$type": "board/repo/v2", "remote": "octo/notes"}).to_string(),
            )
            .write(
                "foreign/release.json",
                &json!({"$type": "foreign/ref/v1", "title": "Release",
                    "board": "/repositories/octo/notes", "id": ID})
                .to_string(),
            )
            .write("tasks/ship.md", &task("Ship projects", "open", &json!({})))
            .write(
                "tasks/ship-list.md",
                &task("Ship list", "open", &json!({"parent": "/tasks/ship.md"})),
            )
            .write(
                "tasks/ship-show.md",
                &task("Ship show", "done", &json!({"parent": "/tasks/ship.md"})),
            )
            .write(
                "tasks/track.md",
                &task(
                    "Track the release",
                    "open",
                    &json!({"stands_for": "/foreign/release"}),
                ),
            )
            .write(
                "projects/board/questions/waiting.json",
                &question("2026-10-01T09:00:00Z"),
            )
            .write(
                "projects/board/questions/answered.json",
                &question("2026-10-02T09:00:00Z"),
            )
            .write(
                "projects/board/answers/answered.json",
                &json!({"$type": "plans/answer/v1",
                    "question": "/projects/board/questions/answered",
                    "words": "This way", "answered": "2026-10-03T09:00:00Z"})
                .to_string(),
            )
            .write(
                "projects/board/decisions/plugin.json",
                &json!({"$type": "plans/decision/v1", "decision": "Build a plugin",
                    "why": "One record", "by": {"session": "local_0a1b"},
                    "decided": "2026-10-04T09:00:00Z"})
                .to_string(),
            )
            .write("projects/board/research/notes.md", "# Notes\n");
    }

    /// Runs `board --json call projects.<capability>` with `input`.
    fn run(&self, capability: &str, input: &Value) -> (Output, Value) {
        let target = format!("projects.{capability}");
        let ran = self.personal.run_in(
            self.personal.board.workdir(),
            &["--json", "call", &target, "--stdin"],
            &input.to_string(),
        );
        let document = json(&ran);
        (ran, document)
    }

    /// The output of `projects.<capability>`, which must answer.
    fn call(&self, capability: &str, input: &Value) -> Value {
        let (ran, document) = self.run(capability, input);
        assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
        document["data"]["output"].clone()
    }

    /// The refusal of `projects.<capability>`, which must fail.
    fn refused(&self, capability: &str, input: &Value) -> Value {
        let (ran, document) = self.run(capability, input);
        assert_ne!(ran.code, 0, "{}", text(&ran.stdout));
        document
    }

    /// `projects.list`'s row for `path`.
    fn listed(&self, path: &str) -> Value {
        let output = self.call("list", &json!({}));
        (output["projects"].as_array().unwrap().iter())
            .find(|row| row["path"] == path)
            .cloned()
            .unwrap_or_else(|| panic!("{path} is not listed: {output}"))
    }

    /// `projects.show` of /projects/board.md.
    fn board(&self) -> Value {
        self.call("show", &json!({"path": "/projects/board.md"}))
    }

    /// The task rows `show` gives for /projects/board.md, each as its path,
    /// depth and status.
    fn tasks(&self) -> Vec<(String, u64, String)> {
        (self.board()["tasks"].as_array().unwrap().iter())
            .map(|row| {
                (
                    row["path"].as_str().unwrap().to_owned(),
                    row["depth"].as_u64().unwrap(),
                    row["status"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    /// The row `show` gives for the stand-in /tasks/track.md.
    fn track(&self) -> Value {
        (self.board()["tasks"].as_array().unwrap().iter())
            .find(|row| row["path"] == "/tasks/track.md")
            .cloned()
            .unwrap()
    }

    /// Each entry's code from `board check --healthy --all` whose path
    /// starts with `prefix`.
    fn checked(&self, prefix: &str) -> BTreeMap<String, Option<String>> {
        let ran = self
            .personal
            .run(&["--json", "check", "--healthy", "--all"]);
        let report = json(&ran);
        (report["data"].as_array().unwrap().iter())
            .filter_map(|entry| {
                let logical = entry["logical"].as_str()?;
                let code = entry["code"].as_str().map(str::to_owned);
                logical
                    .starts_with(prefix)
                    .then(|| (logical.to_owned(), code))
            })
            .collect()
    }

    /// Turns record ids on in the personal board, as `board id backfill
    /// --apply` does, and gives each record of `files` an id. This test's
    /// process runs as a Board built at `IDS_SINCE`, which such a board
    /// admits.
    fn ids_on(&self, files: &[&str]) {
        let since = board_ops::IDS_SINCE.parse::<jiff::Timestamp>().unwrap();
        board_ops::declare_build("0.1.9+ids", Some(since.as_second()));
        let root = self.personal.board.workdir();
        let path = root.join(".board/board.json");
        let mut config: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        config["min_board"] = json!({"built": board_ops::IDS_SINCE, "ids": true});
        self.personal
            .write(".board/board.json", &config.to_string());
        for (at, file) in files.iter().enumerate() {
            let id = format!("{:026}", at + 1);
            let text = std::fs::read_to_string(root.join(file)).unwrap();
            let held = if Path::new(file).extension() == Some("md".as_ref()) {
                text.replacen("---\n", &format!("---\n$id: \"{id}\"\n"), 1)
            } else {
                let mut record: Value = serde_json::from_str(&text).unwrap();
                record["$id"] = json!(id);
                record.to_string()
            };
            self.personal.write(file, &held);
        }
    }

    /// Commits `files` as the far board's whole tree, beside its config
    /// and the schemas of tasks and projects, and moves the mount to that
    /// commit.
    fn far_at(&self, files: &[(&str, String)]) {
        let config =
            json!({"$type": "board/config/v1", "plugins": ["tasks", "projects"]}).to_string();
        let mut tree: Vec<(&str, &str)> = vec![(".board/board.json", &config)];
        let schemas: Vec<(String, String)> = ["tasks", "projects"]
            .iter()
            .flat_map(|plugin| shipped(plugin))
            .collect();
        tree.extend(
            schemas
                .iter()
                .map(|(path, text)| (path.as_str(), text.as_str())),
        );
        tree.extend(files.iter().map(|(path, text)| (*path, text.as_str())));
        let commit = self.far.commit(&tree);
        self.personal
            .write("repos/notes.json", &mount_of(&self.far.path(), commit));
    }

    /// Removes the far board's mount.
    fn unmount(&self) {
        self.personal.board.write("repos/notes.json", Item::Deleted);
    }
}

/// What `through` holds for the far task, resolved with `title` and
/// `status`.
fn resolved(title: &str, status: &str) -> Value {
    json!({"state": "resolved", "read": FAR, "title": title, "status": status})
}

#[test]
fn list_gives_the_projects_of_this_board_and_of_a_mounted_board_each_with_its_board_and_realm() {
    let boards = Boards::new();
    let output = boards.call("list", &json!({}));
    let paths: Vec<&str> = (output["projects"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            "/projects/board-app.md",
            "/projects/board.md",
            "/projects/home.md",
            "/repos/notes/projects/team.md",
        ]
    );
    let team = boards.listed("/repos/notes/projects/team.md");
    assert_eq!(
        (
            &team["name"],
            &team["board"],
            &team["realm"],
            &team["parent"]
        ),
        (
            &json!("team"),
            &json!("/repos/notes"),
            &json!("/repos/notes/projects/team.md"),
            &Value::Null
        )
    );
    let app = boards.listed("/projects/board-app.md");
    assert_eq!(
        (
            &app["name"],
            &app["board"],
            &app["title"],
            &app["status"],
            &app["parent"],
            &app["realm"]
        ),
        (
            &json!("board-app"),
            &json!("/"),
            &json!("Board app"),
            &json!("paused"),
            &json!("/projects/board.md"),
            &json!("/projects/home.md")
        )
    );
    assert_eq!(output["unreadable"], json!([]));
}

#[test]
fn list_counts_each_projects_children_root_tasks_waiting_questions_decisions_and_records() {
    let boards = Boards::new();
    let board = boards.listed("/projects/board.md");
    assert_eq!(
        board["counts"],
        json!({"children": 1, "tasks": 2, "tasks_open": 3, "tasks_done": 1, "questions": 1,
            "decisions": 1, "answers": 1, "records": 2})
    );
    assert_eq!(board["last_activity"], "2026-10-04T09:00:00Z");
    let home = boards.listed("/projects/home.md");
    assert_eq!(
        home["counts"],
        json!({"children": 1, "tasks": 0, "tasks_open": 0, "tasks_done": 0, "questions": 0,
            "decisions": 0, "answers": 0, "records": 0})
    );
    assert_eq!(home["last_activity"], Value::Null);
}

#[test]
fn last_activity_compares_times_in_utc_whatever_offset_each_record_writes() {
    let boards = Boards::new();
    // 08:30 UTC, before the decision at 09:00 UTC, though its text sorts
    // after it.
    boards.personal.write(
        "projects/board/answers/answered.json",
        &json!({"$type": "plans/answer/v1",
            "question": "/projects/board/questions/answered",
            "words": "This way", "answered": "2026-10-04T10:30:00+02:00"})
        .to_string(),
    );
    assert_eq!(
        boards.listed("/projects/board.md")["last_activity"],
        "2026-10-04T09:00:00Z"
    );
    boards.personal.write(
        "projects/board/answers/answered.json",
        &json!({"$type": "plans/answer/v1",
            "question": "/projects/board/questions/answered",
            "words": "This way", "answered": "2026-10-04T11:30:00+02:00"})
        .to_string(),
    );
    assert_eq!(boards.board()["last_activity"], "2026-10-04T09:30:00Z");
}

#[test]
fn show_of_a_mounted_boards_project_reads_its_tasks_and_repositories_in_that_board_and_a_local_project_reads_this_ones()
 {
    let boards = Boards::new();
    boards.far_at(&[
        ("daily/.gitkeep", String::new()),
        (
            "projects/team.md",
            project(
                "Team",
                "active",
                &json!({"tasks": ["/tasks/ship.md"],
                    "repositories": ["/repositories/octo/notes"]}),
            ),
        ),
        (
            "tasks/ship.md",
            task("Ship the far release", "open", &json!({})),
        ),
        (
            "repositories/octo/notes.json",
            json!({"$type": "board/repo/v2", "remote": "octo/notes"}).to_string(),
        ),
    ]);
    let team = boards.call("show", &json!({"path": "/repos/notes/projects/team.md"}));
    assert_eq!(
        (&team["project"]["tasks"], &team["project"]["repositories"]),
        (
            &json!(["/repos/notes/tasks/ship.md"]),
            &json!(["/repos/notes/repositories/octo/notes"])
        ),
        "{team}"
    );
    assert_eq!(
        team["repositories"],
        json!([{"path": "/repos/notes/repositories/octo/notes", "remote": "octo/notes",
            "code": null, "mounts": [{"path": "/repos/notes",
                "checkout": std::fs::canonicalize(boards.far.workdir()).unwrap(),
                "follow": "main"}]}])
    );
    let row = &team["tasks"][0];
    assert_eq!(
        (&row["path"], &row["title"]),
        (
            &json!("/repos/notes/tasks/ship.md"),
            &json!("Ship the far release")
        ),
        "{team}"
    );
    let local = boards.board();
    assert_eq!(local["tasks"][0]["path"], "/tasks/ship.md");
    assert_eq!(local["tasks"][0]["title"], "Ship projects");
}

#[test]
fn list_and_show_both_count_a_waiting_question_in_a_nested_questions_folder() {
    let boards = Boards::new();
    boards.personal.write(
        "projects/board/sub/questions/nested.json",
        &question("2026-10-01T10:00:00Z"),
    );
    let listed = boards.listed("/projects/board.md");
    let shown = boards.board();
    assert_eq!(
        (&listed["counts"]["questions"], &listed["counts"]["records"]),
        (&json!(2), &json!(2)),
        "{listed}"
    );
    assert_eq!(
        (&shown["counts"]["questions"], &shown["counts"]["records"]),
        (&json!(2), &json!(2))
    );
    let home = boards.listed("/projects/home.md");
    assert_eq!(home["counts"]["questions"], 0);
}

#[test]
fn a_project_record_outside_the_top_of_projects_is_listed_as_misplaced_and_refused_by_show_and_at_the_top_it_is_admitted()
 {
    let boards = Boards::new();
    let record = project("Old", "active", &json!({}));
    boards.personal.write("projects/board/old.md", &record);
    let output = boards.call("list", &json!({}));
    assert_eq!(
        output["unreadable"],
        json!([{"path": "/projects/board/old.md", "code": "projects::project::misplaced"}])
    );
    let refused = boards.refused("show", &json!({"path": "/projects/board/old.md"}));
    assert_eq!(
        (&refused["code"], &refused["fields"]["code"]),
        (
            &json!("projects::project::invalid"),
            &json!("projects::project::misplaced")
        ),
        "{refused}"
    );
    boards
        .personal
        .board
        .write("projects/board/old.md", Item::Deleted);
    boards.personal.write("projects/old.md", &record);
    assert_eq!(boards.listed("/projects/old.md")["name"], "old");
    assert_eq!(boards.call("list", &json!({}))["unreadable"], json!([]));
}

#[test]
fn a_project_that_its_own_boards_schema_admits_but_the_plugin_cannot_read_is_unreadable_and_its_plain_twin_is_listed()
 {
    let boards = Boards::new();
    let (_, mut schema) = shipped("projects").remove(0);
    let mut open: Value = serde_json::from_str(&schema).unwrap();
    open["additionalProperties"] = json!(true);
    schema = open.to_string();
    let extra = project("Team", "active", &json!({"owner": "ana"}));
    boards.far_at(&[
        (
            ".board/types/projects/project/v1.schema.json",
            schema.clone(),
        ),
        ("projects/team.md", extra),
    ]);
    let output = boards.call("list", &json!({}));
    assert_eq!(
        output["unreadable"],
        json!([{"path": "/repos/notes/projects/team.md",
            "code": "projects::project::unreadable"}]),
        "{output}"
    );
    boards.far_at(&[
        (".board/types/projects/project/v1.schema.json", schema),
        ("projects/team.md", project("Team", "active", &json!({}))),
    ]);
    assert_eq!(
        boards.listed("/repos/notes/projects/team.md")["title"],
        "Team"
    );
}

#[test]
fn decisions_are_listed_newest_first_by_their_time_in_utc_whatever_offset_each_writes() {
    let boards = Boards::new();
    // 08:30 UTC, before the decision at 09:00 UTC, though its text sorts
    // after it.
    boards.personal.write(
        "projects/board/decisions/offset.json",
        &json!({"$type": "plans/decision/v1", "decision": "Read through tasks.tree",
            "why": "One reader", "by": {"session": "local_0a1b"},
            "decided": "2026-10-04T10:30:00+02:00"})
        .to_string(),
    );
    let paths: Vec<String> = (boards.board()["decisions"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        paths,
        [
            "/projects/board/decisions/plugin",
            "/projects/board/decisions/offset"
        ]
    );
}

#[test]
fn a_task_under_two_listed_roots_is_shown_and_counted_once() {
    let boards = Boards::new();
    boards.personal.write(
        "projects/twice.md",
        &project(
            "Twice",
            "active",
            &json!({"tasks": ["/tasks/ship.md", "/tasks/ship-list.md"]}),
        ),
    );
    let shown = boards.call("show", &json!({"path": "/projects/twice.md"}));
    let paths: Vec<&str> = (shown["tasks"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            "/tasks/ship.md",
            "/tasks/ship-list.md",
            "/tasks/ship-show.md"
        ]
    );
    assert_eq!(
        (
            &shown["counts"]["tasks_open"],
            &shown["counts"]["tasks_done"]
        ),
        (&json!(2), &json!(1))
    );
}

#[test]
fn show_gives_the_project_with_its_ancestors_brief_children_and_repositories() {
    let boards = Boards::new();
    let output = boards.board();
    let shown = &output["project"];
    assert_eq!(
        (
            &shown["path"],
            &shown["name"],
            &shown["board"],
            &shown["realm"],
            &shown["title"],
            &shown["status"],
            &shown["reason"],
            &shown["parent"],
        ),
        (
            &json!("/projects/board.md"),
            &json!("board"),
            &json!("/"),
            &json!("/projects/home.md"),
            &json!("Board"),
            &json!("active"),
            &Value::Null,
            &json!("/projects/home.md"),
        )
    );
    assert_eq!(
        shown["ancestors"],
        json!([{"path": "/projects/home.md", "name": "home", "title": "Home"}])
    );
    assert_eq!(shown["body"], "# Board\n\nThe brief.\n");
    assert_eq!(
        output["children"],
        json!([{"path": "/projects/board-app.md", "name": "board-app", "title": "Board app",
            "status": "paused", "tasks_open": 0, "questions": 0}])
    );
    assert_eq!(
        output["repositories"],
        json!([{"path": "/repositories/crumbkit/board", "remote": "crumbkit/board",
            "code": null, "mounts": []}])
    );
    let app = boards.call("show", &json!({"path": "/projects/board-app.md"}));
    let ancestors: Vec<&str> = (app["project"]["ancestors"].as_array().unwrap().iter())
        .map(|each| each["path"].as_str().unwrap())
        .collect();
    assert_eq!(ancestors, ["/projects/home.md", "/projects/board.md"]);
    assert_eq!(app["project"]["reason"], "Waits on Board");
}

#[test]
fn show_gives_each_root_tasks_tree_in_order_with_its_depth() {
    let boards = Boards::new();
    assert_eq!(
        boards.tasks(),
        [
            ("/tasks/ship.md".to_owned(), 0, "open".to_owned()),
            ("/tasks/ship-list.md".to_owned(), 1, "open".to_owned()),
            ("/tasks/ship-show.md".to_owned(), 1, "done".to_owned()),
            ("/tasks/track.md".to_owned(), 0, "open".to_owned()),
        ]
    );
    let rows = boards.board()["tasks"].clone();
    assert_eq!(rows[1]["parent"], "/tasks/ship.md");
    assert_eq!(rows[0]["parent"], Value::Null);
    let counts = &boards.board()["counts"];
    assert_eq!(
        (
            &counts["tasks"],
            &counts["tasks_open"],
            &counts["tasks_done"]
        ),
        (&json!(2), &json!(3), &json!(1))
    );
}

#[test]
fn show_gives_waiting_questions_without_answered_ones_decisions_other_records_and_unavailable_changes_and_evals()
 {
    let boards = Boards::new();
    let output = boards.board();
    let waiting: Vec<&str> = (output["questions"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(waiting, ["/projects/board/questions/waiting"]);
    assert_eq!(
        output["decisions"],
        json!([{"path": "/projects/board/decisions/plugin", "decision": "Build a plugin",
            "decided": "2026-10-04T09:00:00Z", "by": {"session": "local_0a1b"}}])
    );
    assert_eq!(
        output["records"],
        json!([
            {"path": "/projects/board/questions/answered", "type": "plans/question/v1"},
            {"path": "/projects/board/research/notes.md", "type": null},
        ])
    );
    assert_eq!(
        (&output["changes"], &output["evals"]),
        (
            &json!({"unavailable": "projects::changes::unlinked"}),
            &json!({"unavailable": "projects::evals::unlinked"})
        )
    );
    assert_eq!(output["last_activity"], "2026-10-04T09:00:00Z");
}

#[test]
fn show_of_a_path_that_holds_no_project_refuses_with_not_found_and_a_projects_path_is_admitted() {
    let boards = Boards::new();
    for path in ["/projects/gone.md", "/tasks/ship.md"] {
        let refused = boards.refused("show", &json!({"path": path}));
        assert_eq!(refused["code"], "projects::project::not_found", "{refused}");
        assert_eq!(refused["fields"]["path"], path);
    }
    let shown = boards.call("show", &json!({"path": "/projects/home.md"}));
    assert_eq!(shown["project"]["name"], "home");
    let bare = boards.call("show", &json!({"path": "/projects/home"}));
    assert_eq!(bare["project"]["path"], "/projects/home.md");
}

#[test]
fn a_project_that_fails_its_schema_is_named_by_list_and_refused_by_show_and_its_valid_twin_is_admitted()
 {
    let boards = Boards::new();
    boards.personal.write(
        "projects/broken.md",
        &project("Broken", "active", &json!({"reason": "Not paused"})),
    );
    let output = boards.call("list", &json!({}));
    let unreadable = &output["unreadable"];
    assert_eq!(unreadable[0]["path"], "/projects/broken.md", "{output}");
    assert!(
        unreadable[0]["code"]
            .as_str()
            .unwrap()
            .starts_with("board::")
    );
    let refused = boards.refused("show", &json!({"path": "/projects/broken.md"}));
    assert_eq!(refused["code"], "projects::project::invalid", "{refused}");
    assert_eq!(refused["fields"]["code"], unreadable[0]["code"]);
    boards.personal.write(
        "projects/broken.md",
        &project("Broken", "paused", &json!({"reason": "Waits"})),
    );
    assert_eq!(boards.listed("/projects/broken.md")["status"], "paused");
    let shown = boards.call("show", &json!({"path": "/projects/broken.md"}));
    assert_eq!(shown["project"]["reason"], "Waits");
}

#[test]
fn show_reads_a_stand_in_root_task_through_its_far_task_and_the_local_values_once_unmounted() {
    let boards = Boards::new();
    let track = boards.track();
    assert_eq!(
        (&track["title"], &track["status"], &track["through"]),
        (
            &json!("Track the release"),
            &json!("open"),
            &resolved("Release Board", "open")
        )
    );
    boards.unmount();
    let track = boards.track();
    assert_eq!(
        (
            &track["title"],
            &track["status"],
            &track["through"]["state"]
        ),
        (
            &json!("Track the release"),
            &json!("open"),
            &json!("unmounted")
        )
    );
}

#[test]
fn with_record_ids_on_show_still_reads_a_stand_in_through_its_far_task_and_the_local_values_once_unmounted()
 {
    let boards = Boards::new();
    boards.ids_on(&[
        "projects/home.md",
        "projects/board.md",
        "projects/board-app.md",
        "tasks/ship.md",
        "tasks/ship-list.md",
        "tasks/ship-show.md",
        "tasks/track.md",
        "foreign/release.json",
        "repositories/octo/notes.json",
        "repositories/crumbkit/board.json",
    ]);
    assert_eq!(
        boards.checked("/projects/board.md"),
        codes(&[("/projects/board.md", None)])
    );
    let track = boards.track();
    assert_eq!(track["through"], resolved("Release Board", "open"));
    assert_eq!(boards.tasks().len(), 4);
    assert_eq!(boards.board()["project"]["title"], "Board");
    boards.unmount();
    let track = boards.track();
    assert_eq!(
        (&track["status"], &track["through"]["state"]),
        (&json!("open"), &json!("unmounted"))
    );
}

#[test]
fn list_and_show_answer_alike_once_every_record_they_read_holds_an_id() {
    let boards = Boards::new();
    let root = boards.personal.board.workdir().to_path_buf();
    let answer = || (boards.call("list", &json!({})), boards.board());
    alike_with_ids(
        &[
            "projects/home.md",
            "projects/board.md",
            "projects/board-app.md",
            "tasks/ship.md",
            "projects/board/decisions/plugin.json",
            "projects/board/questions/waiting.json",
        ],
        |file| std::fs::read_to_string(root.join(file)).unwrap(),
        |file, text| {
            boards.personal.write(file, text);
        },
        || json!(answer()),
    );
}

#[test]
fn check_reports_a_tasks_ref_through_a_mount_or_to_a_v2_task_and_admits_a_local_v3_one() {
    let boards = Boards::new();
    boards
        .personal
        .write(
            "tasks/old.md",
            "---\n$type: tasks/task/v2\ntitle: Old\nstatus: open\n---\n",
        )
        .write(
            "projects/through.md",
            &project("Through", "active", &json!({"tasks": [FAR]})),
        )
        .write(
            "projects/old.md",
            &project("Old", "active", &json!({"tasks": ["/tasks/old.md"]})),
        )
        .write(
            "projects/local.md",
            &project("Local", "active", &json!({"tasks": ["/tasks/ship.md"]})),
        );
    let checked = boards.checked("/projects/");
    assert_eq!(
        (
            &checked["/projects/through.md"],
            &checked["/projects/old.md"],
            &checked["/projects/local.md"],
            &checked["/projects/board.md"],
        ),
        (
            &Some("board::ref::through_mount".to_owned()),
            &Some("board::ref::wrong_type".to_owned()),
            &None,
            &None,
        )
    );
    let through = boards.call("show", &json!({"path": "/projects/through.md"}));
    assert_eq!(through["tasks"][0]["code"], "board::ref::through_mount");
    assert_eq!(through["tasks"][0]["path"], FAR);
}

#[test]
fn show_marks_the_tasks_section_unavailable_when_tasks_is_not_enabled_and_fills_it_when_it_is() {
    let boards = Boards::enabling(&["foreign", "plans", "projects"]);
    let output = boards.board();
    assert_eq!(
        output["tasks"],
        json!({"unavailable": "board::plugin::not_enabled"})
    );
    assert_eq!(output["counts"]["tasks_open"], Value::Null);
    assert_eq!(output["decisions"].as_array().unwrap().len(), 1);
    assert_eq!(output["questions"].as_array().unwrap().len(), 1);
    let enabled = Boards::new();
    assert_eq!(enabled.tasks().len(), 4);
}

#[test]
fn show_marks_the_questions_section_unavailable_when_plans_is_not_enabled_and_fills_it_when_it_is()
{
    let boards = Boards::enabling(&["tasks", "foreign", "projects"]);
    let output = boards.board();
    assert_eq!(
        output["questions"],
        json!({"unavailable": "board::plugin::not_enabled"})
    );
    assert_eq!(output["counts"]["questions"], Value::Null);
    let listed = boards.listed("/projects/board.md");
    assert_eq!(listed["counts"]["questions"], Value::Null);
    let enabled = Boards::new();
    assert_eq!(enabled.board()["counts"]["questions"], 1);
}

#[test]
fn both_calls_answer_the_same_from_a_warm_index_as_from_a_cold_one_and_one_built_in_memory() {
    let boards = Boards::new();
    let cache = tempfile::tempdir().unwrap();
    let answer = |cache: Option<&Path>| {
        let run = |arguments: &[&str]| {
            let (ran, _) = cached(boards.personal.board.workdir(), None, cache, arguments);
            assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
            json(&ran)["data"]["output"].clone()
        };
        (
            run(&["--json", "call", "projects.list"]),
            run(&[
                "--json",
                "call",
                "projects.show",
                "--path",
                "/projects/board.md",
            ]),
        )
    };
    let cold = answer(Some(cache.path()));
    let warm = answer(Some(cache.path()));
    assert_eq!(cold, warm);
    assert_eq!(answer(None), cold);
    assert_eq!(cold.1["tasks"].as_array().unwrap().len(), 4, "{}", cold.1);
}
mod fields;
mod migrate;
mod write;
