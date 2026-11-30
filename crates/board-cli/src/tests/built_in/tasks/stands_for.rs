//! A task that stands for a task in another board, through the binary: a
//! personal board that does not commit and mounts a second board at
//! /repos/notes, whose clone's origin names its repository. `tasks add
//! --stands-for` writes the foreign reference and the task, readers show
//! the far task's title and status through it, a local done or dropped
//! status wins, and `board check` holds `stands_for` to a local foreign
//! reference.

use super::*;

/// The far task's stable id.
const ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
/// The far board's origin.
const ORIGIN: &str = "git@github.com:octo/notes.git";
/// The far task, as the personal board reads it through the mount.
const FAR: &str = "/repos/notes/tasks/release.md";

/// A `tasks/task/v3` task titled `title` with `status`, holding `id` when
/// given.
fn far_task(id: Option<&str>, title: &str, status: &str) -> String {
    let id = id.map_or_else(String::new, |id| format!("$id: \"{id}\"\n"));
    format!("---\n{id}$type: tasks/task/v3\ntitle: {title}\nstatus: {status}\n---\n# {title}\n")
}

/// A v3 task in the personal board that stands for `stands_for`.
fn standing(title: &str, stands_for: &str) -> String {
    format!(
        "---\n$type: tasks/task/v3\ntitle: {title}\nstatus: open\nstands_for: \"{stands_for}\"\n---\n"
    )
}

/// The personal board, which enables what `tasks add --stands-for` calls,
/// and the far board it mounts at /repos/notes.
struct Boards {
    personal: Personal,
    far: Scenario,
}

impl Boards {
    fn new() -> Self {
        Self::enabling(&["rules", "boundary", "tasks", "foreign"])
    }

    /// The boards, with the personal board enabling `plugins`.
    fn enabling(plugins: &[&str]) -> Self {
        let personal = Personal::enabling(plugins);
        let (far, commit) = repository(
            &["tasks", "foreign"],
            &[
                (
                    "tasks/release.md",
                    far_task(Some(ID), "Release Board", "open"),
                ),
                ("tasks/old.md", far_task(None, "Old task", "open")),
                (
                    "foreign/far.json",
                    json!({"$type": "foreign/ref/v1", "title": "Far"}).to_string(),
                ),
            ],
        );
        git(far.workdir(), &["remote", "add", "origin", ORIGIN]);
        personal.write("repos/notes.json", &mount_of(&far.path(), commit));
        Self { personal, far }
    }

    /// Commits `files` as the far board's whole tree and moves the mount
    /// to that commit.
    fn far_at(&self, files: &[(&str, String)]) {
        let config = json!({"$type": "board/config/v1", "plugins": ["tasks"]}).to_string();
        let mut tree: Vec<(&str, &str)> = vec![(".board/board.json", &config)];
        let schemas = shipped("tasks");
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

    /// Runs `board --json call tasks.<capability>` with `input` on stdin.
    fn run(&self, capability: &str, input: &Value) -> (Output, Value) {
        let target = format!("tasks.{capability}");
        let ran = self.personal.run_in(
            self.personal.board.workdir(),
            &["--json", "call", &target, "--stdin"],
            &input.to_string(),
        );
        let document = json(&ran);
        (ran, document)
    }

    /// The output of `tasks.<capability>`, which must answer.
    fn call(&self, capability: &str, input: &Value) -> Value {
        let (ran, document) = self.run(capability, input);
        assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
        document["data"]["output"].clone()
    }

    /// The refusal of `tasks.<capability>`, which must fail.
    fn refused(&self, capability: &str, input: &Value) -> Value {
        let (ran, document) = self.run(capability, input);
        assert_ne!(ran.code, 0, "{}", text(&ran.stdout));
        document
    }

    /// The text of the file at `path` from the personal board's root, or
    /// none.
    fn file(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.personal.board.workdir().join(path)).ok()
    }

    /// The files under `folder` of the personal board, by name.
    fn files(&self, folder: &str) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.personal.board.workdir().join(folder)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = (entries.map(|entry| entry.unwrap().file_name()))
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Adds the task titled `title` that stands for `target`.
    fn stand_in(&self, title: &str, target: &str) -> Value {
        self.call("add", &json!({"title": title, "stands_for": target}))
    }

    /// The row `tasks.available --repo /` gives for `path` in `section`,
    /// or none.
    fn swept(&self, section: &str, path: &str) -> Option<Value> {
        let output = self.call("available", &json!({"repo": "/"}));
        (output[section]["tasks"].as_array().unwrap().iter())
            .find(|row| row["path"] == path)
            .cloned()
    }

    /// The node `tasks.tree` gives for the task at `path`.
    fn node(&self, path: &str) -> Value {
        self.call("tree", &json!({"path": path}))["tree"].clone()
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
}

/// What `through` holds for the far task, resolved with `title` and
/// `status`.
fn resolved(title: &str, status: &str) -> Value {
    json!({"state": "resolved", "read": FAR, "title": title, "status": status})
}

#[test]
fn add_with_stands_for_writes_a_foreign_reference_and_a_task_in_the_boards_own_tree_naming_it() {
    let boards = Boards::new();
    let added = boards.stand_in("Track the release", FAR);
    assert_eq!(
        (&added["repo"], &added["path"]),
        (&json!("/"), &json!("/tasks/track-the-release.md"))
    );
    let reference: Value =
        serde_json::from_str(&boards.file("foreign/track-the-release.json").unwrap()).unwrap();
    assert_eq!(
        reference,
        json!({
            "$type": "foreign/ref/v1",
            "title": "Track the release",
            "board": "/repositories/octo/notes",
            "id": ID,
        })
    );
    let task = boards.file("tasks/track-the-release.md").unwrap();
    assert!(
        task.starts_with("---\n$type: \"tasks/task/v3\"\n")
            && task.contains("stands_for: \"/foreign/track-the-release\"\n"),
        "{task}"
    );
    assert_eq!(
        boards.checked("/tasks"),
        codes(&[("/tasks/track-the-release.md", None)])
    );
}

#[test]
fn a_second_stand_in_for_the_same_far_task_reuses_its_foreign_reference() {
    let boards = Boards::new();
    boards.stand_in("Track the release", FAR);
    boards.stand_in("Ship it", FAR);
    assert_eq!(boards.files("foreign"), ["track-the-release.json"]);
    let task = boards.file("tasks/ship-it.md").unwrap();
    assert!(
        task.contains("stands_for: \"/foreign/track-the-release\"\n"),
        "{task}"
    );
}

#[test]
fn add_with_stands_for_refuses_a_notes_repo_and_writes_nothing_and_the_boards_own_tree_is_admitted()
{
    let boards = Boards::new();
    let refused = boards.refused(
        "add",
        &json!({"title": "Track", "stands_for": FAR, "repo": "/repos/notes"}),
    );
    assert_eq!(refused["code"], "tasks::stands_for::not_local", "{refused}");
    assert_eq!(refused["fields"]["repo"], "/repos/notes");
    assert_eq!(
        (boards.files("foreign"), boards.files("tasks")),
        (vec![], vec![])
    );
    let added = boards.call(
        "add",
        &json!({"title": "Track", "stands_for": FAR, "repo": "/"}),
    );
    assert_eq!(added["path"], "/tasks/track.md");
}

#[test]
fn add_passes_on_the_code_of_a_refusal_of_foreign_add_and_writes_no_task() {
    let boards = Boards::new();
    let refused = boards.refused(
        "add",
        &json!({"title": "Old", "stands_for": "/repos/notes/tasks/old.md"}),
    );
    assert_eq!(
        (&refused["code"], &refused["fields"]["code"]),
        (
            &json!("tasks::stands_for::refused"),
            &json!("foreign::add::no_id")
        ),
        "{refused}"
    );
    assert_eq!(
        (boards.files("foreign"), boards.files("tasks")),
        (vec![], vec![])
    );
    boards.stand_in("New", FAR);
    assert_eq!(boards.files("tasks"), ["new.md"]);
}

#[test]
fn add_with_stands_for_is_refused_by_board_when_the_foreign_plugin_is_not_enabled_and_writes_nothing()
 {
    let boards = Boards::enabling(&["rules", "boundary", "tasks"]);
    let refused = boards.refused("add", &json!({"title": "Track", "stands_for": FAR}));
    assert_eq!(refused["code"], "tasks::board::refused", "{refused}");
    assert_eq!(
        refused["fields"]["code"], "board::plugin::not_enabled",
        "{refused}"
    );
    assert_eq!(
        (boards.files("foreign"), boards.files("tasks")),
        (vec![], vec![])
    );
    let boards = Boards::new();
    boards.stand_in("Track", FAR);
    assert_eq!(boards.files("tasks"), ["track.md"]);
}

#[test]
fn add_with_stands_for_refuses_a_project_task_as_not_v3_and_admits_a_plain_one() {
    let boards = Boards::new();
    let refused = boards.refused(
        "add",
        &json!({"title": "Track", "stands_for": FAR, "kind": "project"}),
    );
    assert_eq!(refused["code"], "tasks::ref::not_v3", "{refused}");
    assert_eq!(
        (boards.files("foreign"), boards.files("tasks")),
        (vec![], vec![])
    );
    boards.stand_in("Track", FAR);
    assert_eq!(boards.files("tasks"), ["track.md"]);
}

#[test]
fn a_dangling_stand_in_is_unavailable_alone_and_a_healthy_one_beside_it_still_resolves() {
    let boards = Boards::new();
    boards.stand_in("Track the release", FAR);
    boards
        .personal
        .write("tasks/gone.md", &standing("Gone", "/foreign/gone"));
    let healthy = boards.node("/tasks/track-the-release.md");
    assert_eq!(healthy["through"], resolved("Release Board", "open"));
    let gone = boards.swept("available", "/tasks/gone.md").unwrap();
    assert_eq!(
        gone["through"],
        json!({"unavailable": "foreign::ref::not_found"})
    );
    let swept = boards
        .swept("available", "/tasks/track-the-release.md")
        .unwrap();
    assert_eq!(swept["through"], resolved("Release Board", "open"));
}

#[test]
fn a_far_record_with_another_status_leaves_the_local_status_and_through_marks_it_ignored() {
    let boards = Boards::new();
    boards.stand_in("Track the release", FAR);
    let schema = json!({"type": "object", "properties": {"$type": {"const": "demo/thing/v1"}}});
    let thing = json!({"$id": ID, "$type": "demo/thing/v1", "title": "Release Board",
        "status": "blocked"});
    boards.far_at(&[
        (".board/types/demo/thing/v1.schema.json", schema.to_string()),
        ("things/release.json", thing.to_string()),
    ]);
    let node = boards.node("/tasks/track-the-release.md");
    let mut ignored = resolved("Release Board", "blocked");
    ignored["read"] = json!("/repos/notes/things/release");
    ignored["status_ignored"] = json!(true);
    assert_eq!(
        (&node["status"], &node["through"]),
        (&json!("open"), &ignored)
    );
}

#[test]
fn both_readers_show_the_far_task_through_a_stand_in_and_its_status_follows_it_to_done() {
    let boards = Boards::new();
    boards.stand_in("Track the release", FAR);
    boards
        .personal
        .write("tasks/plain.md", &far_task(None, "Plain", "open"));
    let path = "/tasks/track-the-release.md";
    let swept = boards.swept("available", path).unwrap();
    assert_eq!(
        (&swept["title"], &swept["through"]),
        (
            &json!("Track the release"),
            &resolved("Release Board", "open")
        )
    );
    let plain = boards.swept("available", "/tasks/plain.md").unwrap();
    assert_eq!(plain["through"], Value::Null);
    let node = boards.node(path);
    assert_eq!(
        (&node["status"], &node["through"]),
        (&json!("open"), &resolved("Release Board", "open"))
    );
    boards.far_at(&[(
        "tasks/release.md",
        far_task(Some(ID), "Release Board", "done"),
    )]);
    let node = boards.node(path);
    assert_eq!(
        (&node["status"], &node["through"]),
        (&json!("done"), &resolved("Release Board", "done"))
    );
    assert_eq!(boards.swept("available", path), None);
    assert_eq!(boards.swept("stale", path), None);
}

#[test]
fn a_local_dropped_status_wins_while_through_still_shows_the_far_tasks_open_status() {
    let boards = Boards::new();
    boards.stand_in("Track the release", FAR);
    let path = "/tasks/track-the-release.md";
    boards.call("drop", &json!({"path": path}));
    let node = boards.node(path);
    assert_eq!(
        (&node["status"], &node["through"]),
        (&json!("dropped"), &resolved("Release Board", "open"))
    );
    assert_eq!(boards.swept("available", path), None);
}

#[test]
fn an_unmounted_far_board_gives_unmounted_and_the_local_title_and_status() {
    let boards = Boards::new();
    boards.stand_in("Track the release", FAR);
    boards
        .personal
        .board
        .write("repos/notes.json", Item::Deleted);
    let path = "/tasks/track-the-release.md";
    let unmounted = json!({"state": "unmounted", "read": null, "title": null, "status": null});
    let swept = boards.swept("available", path).unwrap();
    assert_eq!(
        (&swept["title"], &swept["through"]),
        (&json!("Track the release"), &unmounted)
    );
    let node = boards.node(path);
    assert_eq!(
        (&node["title"], &node["status"], &node["through"]),
        (&json!("Track the release"), &json!("open"), &unmounted)
    );
}

#[test]
fn a_reader_shows_unavailable_and_the_local_values_when_foreign_resolve_refuses() {
    let boards = Boards::new();
    boards
        .personal
        .write("tasks/gone.md", &standing("Gone", "/foreign/gone"));
    let swept = boards.swept("available", "/tasks/gone.md").unwrap();
    assert_eq!(
        swept["through"],
        json!({"unavailable": "foreign::ref::not_found"})
    );
    let node = boards.node("/tasks/gone.md");
    assert_eq!(
        (&node["status"], &node["through"]["unavailable"]),
        (&json!("open"), &json!("foreign::ref::not_found"))
    );
}

#[test]
fn check_admits_stands_for_naming_a_local_foreign_reference_and_degrades_a_mount_or_another_type() {
    let boards = Boards::new();
    boards.stand_in("Track the release", FAR);
    boards
        .personal
        .write("tasks/plain.md", &far_task(None, "Plain", "open"))
        .write(
            "tasks/local.md",
            &standing("Local", "/foreign/track-the-release"),
        )
        .write(
            "tasks/through.md",
            &standing("Through", "/repos/notes/foreign/far"),
        )
        .write("tasks/wrong.md", &standing("Wrong", "/tasks/plain.md"));
    let checked = boards.checked("/tasks");
    assert_eq!(
        (
            &checked["/tasks/local.md"],
            &checked["/tasks/through.md"],
            &checked["/tasks/wrong.md"]
        ),
        (
            &None,
            &Some("board::ref::through_mount".to_owned()),
            &Some("board::ref::wrong_type".to_owned())
        )
    );
}
