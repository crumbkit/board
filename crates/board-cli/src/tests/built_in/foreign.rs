//! The foreign plugin through the binary, in a personal board that does
//! not commit and mounts a second board, whose clone's origin names its
//! repository: what `add` writes for each kind of target and each refusal
//! beside an admitted twin, what `resolve` and `list` read after the far
//! record is renamed, deleted or unmounted, and a priorities entry that
//! covers a foreign reference.

use super::*;

/// The far task's stable id.
const ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
/// The id of a second far task.
const OTHER_ID: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";
/// The far board's origin and the remote it names.
const ORIGIN: &str = "git@github.com:octo/notes.git";
const REMOTE: &str = "/repositories/octo/notes";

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

/// A `tasks/task/v2` task titled `title` with `status`, holding `id` when
/// given.
fn task(id: Option<&str>, title: &str, status: &str) -> String {
    let id = id.map_or_else(String::new, |id| format!("$id: \"{id}\"\n"));
    format!("---\n{id}$type: tasks/task/v2\ntitle: {title}\nstatus: {status}\n---\n# {title}\n")
}

/// The personal board, which enables what the tests read, and the far
/// board it mounts at /repos/notes.
struct Boards {
    personal: Personal,
    far: Scenario,
}

impl Boards {
    /// The far board holds `files` and has `origin`, when given.
    fn with(files: &[(&str, String)], origin: Option<&str>) -> Self {
        let personal = Personal::enabling(&["rules", "boundary", "tasks", "foreign", "priorities"]);
        let (far, commit) = repository(&["tasks"], files);
        if let Some(origin) = origin {
            git(far.workdir(), &["remote", "add", "origin", origin]);
        }
        personal.write("repos/notes.json", &mount_of(&far.path(), commit));
        Self { personal, far }
    }

    /// The far board holds one task with an id, and has an origin.
    fn new() -> Self {
        Self::with(
            &[("tasks/release.md", task(Some(ID), "Release Board", "open"))],
            Some(ORIGIN),
        )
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

    /// Runs `board --json call foreign.<capability>` with `input` on stdin.
    fn run(&self, capability: &str, input: &Value) -> (Output, Value) {
        let target = format!("foreign.{capability}");
        let ran = self.personal.run_in(
            self.personal.board.workdir(),
            &["--json", "call", &target, "--stdin"],
            &input.to_string(),
        );
        let document = json(&ran);
        (ran, document)
    }

    /// The output of `foreign.<capability>`, which must answer.
    fn call(&self, capability: &str, input: &Value) -> Value {
        let (ran, document) = self.run(capability, input);
        assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
        document["data"]["output"].clone()
    }

    /// The refusal of `foreign.<capability>`, which must fail.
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

    /// The one row `resolve` gives for `path`.
    fn resolved(&self, path: &str) -> Value {
        let output = self.call("resolve", &json!({"paths": [path]}));
        output["rows"][0].clone()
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

fn adding(title: &str, target: &str) -> Value {
    json!({"title": title, "target": target})
}

#[test]
fn add_with_a_target_writes_the_repository_and_id_and_the_repository_record_once() {
    let boards = Boards::with(
        &[
            ("tasks/release.md", task(Some(ID), "Release Board", "open")),
            ("tasks/docs.md", task(Some(OTHER_ID), "Write docs", "open")),
        ],
        Some(ORIGIN),
    );
    let output = boards.call(
        "add",
        &adding("Ana's release task", "/repos/notes/tasks/release.md"),
    );
    assert_eq!(
        output,
        json!({
            "path": "/foreign/ana-s-release-task",
            "unchanged": false,
            "written": ["/foreign/ana-s-release-task", REMOTE],
        })
    );
    let stored: Value =
        serde_json::from_str(&boards.file("foreign/ana-s-release-task.json").unwrap()).unwrap();
    assert_eq!(
        stored,
        json!({
            "$type": "foreign/ref/v1",
            "title": "Ana's release task",
            "board": REMOTE,
            "id": ID,
        })
    );
    let repository: Value =
        serde_json::from_str(&boards.file("repositories/octo/notes.json").unwrap()).unwrap();
    assert_eq!(
        repository,
        json!({"$type": "board/repo/v2", "remote": "octo/notes"})
    );
    let output = boards.call(
        "add",
        &json!({"title": "Docs", "target": "/repos/notes/tasks/docs.md", "name": "docs"}),
    );
    assert_eq!(output["written"], json!(["/foreign/docs"]));
    assert_eq!(
        boards.checked("/foreign"),
        codes(&[
            ("/foreign/ana-s-release-task", None),
            ("/foreign/docs", None)
        ])
    );
}

#[test]
fn add_writes_a_page_and_a_named_thing_with_no_board() {
    let boards = Boards::new();
    let page = boards.call(
        "add",
        &json!({"title": "The launch page", "url": "https://example.com/launch"}),
    );
    assert_eq!(page["written"], json!(["/foreign/the-launch-page"]));
    let concept = boards.call(
        "add",
        &json!({"title": "The spring offsite", "description": "Planned with the team."}),
    );
    assert_eq!(concept["path"], "/foreign/the-spring-offsite");
    let stored: Value =
        serde_json::from_str(&boards.file("foreign/the-spring-offsite.json").unwrap()).unwrap();
    assert_eq!(
        stored,
        json!({
            "$type": "foreign/ref/v1",
            "title": "The spring offsite",
            "description": "Planned with the team.",
        })
    );
    let rows = boards.call(
        "resolve",
        &json!({"paths": ["/foreign/the-launch-page", "/foreign/the-spring-offsite"]}),
    );
    assert_eq!(
        (&rows["rows"][0]["state"], &rows["rows"][1]["state"]),
        (&json!("url_only"), &json!("no_target"))
    );
}

#[test]
fn a_second_add_of_the_same_target_returns_the_reference_unchanged() {
    let boards = Boards::new();
    boards.call("add", &adding("Release", "/repos/notes/tasks/release.md"));
    let before = boards.file("foreign/release.json").unwrap();
    let again = boards.call(
        "add",
        &adding("Another name", "/repos/notes/tasks/release.md"),
    );
    assert_eq!(
        again,
        json!({"path": "/foreign/release", "unchanged": true, "written": []})
    );
    assert_eq!(boards.file("foreign/another-name.json"), None);
    assert_eq!(boards.file("foreign/release.json").unwrap(), before);
    let page = json!({"title": "Launch", "url": "https://example.com/launch"});
    boards.call("add", &page);
    assert_eq!(boards.call("add", &page)["unchanged"], json!(true));
}

#[test]
fn add_refuses_a_slug_in_use_and_writes_nothing_and_another_name_is_admitted() {
    let boards = Boards::new();
    boards.call(
        "add",
        &json!({"title": "Launch", "url": "https://example.com/a"}),
    );
    let refused = boards.refused(
        "add",
        &json!({"title": "Launch", "url": "https://example.com/b"}),
    );
    assert_eq!(refused["code"], "foreign::add::taken");
    let output = boards.call(
        "add",
        &json!({"title": "Launch", "url": "https://example.com/b", "name": "launch-b"}),
    );
    assert_eq!(output["path"], "/foreign/launch-b");
}

#[test]
fn add_refuses_a_target_in_its_own_board_and_names_a_typed_ref() {
    let boards = Boards::new();
    boards
        .personal
        .write("tasks/local.md", &task(Some(OTHER_ID), "Local", "open"));
    let refused = boards.refused("add", &adding("Local", "/tasks/local.md"));
    assert_eq!(refused["code"], "foreign::add::own_board");
    assert!(
        refused["recovery"]["text"]
            .as_str()
            .unwrap()
            .contains("typed reference"),
        "{refused}"
    );
    assert_eq!(boards.file("foreign/local.json"), None);
    boards.call("add", &adding("Far", "/repos/notes/tasks/release.md"));
}

#[test]
fn add_refuses_a_target_with_no_id_and_says_ids_come_with_the_backfill() {
    let boards = Boards::with(
        &[
            ("tasks/old.md", task(None, "Old task", "open")),
            ("tasks/new.md", task(Some(ID), "New task", "open")),
        ],
        Some(ORIGIN),
    );
    let refused = boards.refused("add", &adding("Old", "/repos/notes/tasks/old.md"));
    assert_eq!(refused["code"], "foreign::add::no_id");
    assert!(
        refused["recovery"]["text"]
            .as_str()
            .unwrap()
            .contains("record-ids backfill"),
        "{refused}"
    );
    assert_eq!(boards.file("foreign/old.json"), None);
    assert_eq!(boards.file("repositories/octo/notes.json"), None);
    boards.call("add", &adding("New", "/repos/notes/tasks/new.md"));
}

#[test]
fn add_refuses_a_target_whose_clone_has_no_origin() {
    let boards = Boards::with(
        &[("tasks/release.md", task(Some(ID), "Release Board", "open"))],
        None,
    );
    let refused = boards.refused("add", &adding("Release", "/repos/notes/tasks/release.md"));
    assert_eq!(refused["code"], "foreign::add::no_remote");
    assert_eq!(boards.file("foreign/release.json"), None);
    git(boards.far.workdir(), &["remote", "add", "origin", ORIGIN]);
    boards.call("add", &adding("Release", "/repos/notes/tasks/release.md"));
}

/// A boundary in the personal board that checks every part `foreign.add`
/// sends against a rule forbidding names such as `acme-123`.
fn forbid_names(boards: &Boards) {
    boards
        .personal
        .write("private/names.txt", "acme-\\d{3}\n")
        .write(
            "controls/names.json",
            &json!({
                "$type": "controls/control/v1",
                "requirement": "A test.",
                "purpose": "A test.",
                "rule": {"check": "pattern", "file": "/private/names.txt", "quote": "match-only"},
            })
            .to_string(),
        )
        .write(
            "boundaries/board.json",
            &json!({
                "$type": "boundary/boundary/v1",
                "to": "board:*",
                "actions": ["foreign.add"],
                "checks": [{"rule": "/controls/names", "parts": ["*"]}],
            })
            .to_string(),
        );
}

#[test]
fn add_refuses_a_title_a_boundary_rule_forbids_and_writes_nothing() {
    let boards = Boards::new();
    forbid_names(&boards);
    let refused = boards.refused(
        "add",
        &json!({"title": "Work for acme-123", "url": "https://example.com/a"}),
    );
    assert_eq!(refused["code"], "foreign::boundary::refused");
    assert_eq!(refused["fields"]["code"], "boundary::check::failed");
    assert_eq!(boards.file("foreign/work-for-acme-123.json"), None);
    let named = boards.refused(
        "add",
        &json!({"title": "Work", "url": "https://example.com/a", "name": "acme-123"}),
    );
    assert_eq!(named["fields"]["code"], "boundary::check::failed");
    boards.call(
        "add",
        &json!({"title": "Work for the client", "url": "https://example.com/a"}),
    );
}

#[test]
fn add_refuses_a_url_a_boundary_rule_forbids_and_writes_nothing() {
    let boards = Boards::new();
    forbid_names(&boards);
    let refused = boards.refused(
        "add",
        &json!({"title": "Ticket", "url": "https://example.com/browse/acme-123"}),
    );
    assert_eq!(refused["fields"]["code"], "boundary::check::failed");
    assert_eq!(boards.file("foreign/ticket.json"), None);
    boards.call(
        "add",
        &json!({"title": "Ticket", "url": "https://example.com/browse/release"}),
    );
}

#[test]
fn add_refuses_a_target_whose_remote_a_boundary_rule_forbids_and_writes_nothing() {
    let boards = Boards::with(
        &[("tasks/release.md", task(Some(ID), "Release Board", "open"))],
        Some("git@github.com:octo/acme-123-notes.git"),
    );
    forbid_names(&boards);
    let refused = boards.refused("add", &adding("Release", "/repos/notes/tasks/release.md"));
    assert_eq!(refused["fields"]["code"], "boundary::check::failed");
    assert_eq!(boards.file("foreign/release.json"), None);
    assert_eq!(boards.file("repositories/octo/acme-123-notes.json"), None);
    git(
        boards.far.workdir(),
        &["remote", "set-url", "origin", ORIGIN],
    );
    boards.call("add", &adding("Release", "/repos/notes/tasks/release.md"));
}

#[test]
fn sharing_a_reference_copies_its_repository_record_and_never_the_far_title() {
    let boards = Boards::new();
    boards.call("add", &adding("Release", "/repos/notes/tasks/release.md"));
    for plugin in ["share"] {
        let enabled = boards.personal.run(&["plugin", "enable", plugin]);
        assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    }
    let team = Scenario::new();
    let config = r#"{"$type": "board/config/v1", "commit_on_put": true}"#;
    team.write(".board/board.json", Item::File(config));
    let first = team.commit(&[(".board/board.json", config)]);
    team.track(first).identified();
    boards
        .personal
        .write("team.json", &mount_of(&team.path(), first));
    let shared = boards.personal.run(&[
        "--json",
        "call",
        "share.to",
        "--path",
        "/foreign/release",
        "--to",
        "/team",
        "--yes",
    ]);
    assert_eq!(shared.code, 0, "{}", text(&shared.stdout));
    let files = team.head().unwrap().files;
    assert!(
        files.contains_key("foreign/release.json"),
        "{:?}",
        files.keys()
    );
    let repository: Value = serde_json::from_slice(&files["repositories/octo/notes.json"]).unwrap();
    assert_eq!(
        repository,
        json!({"$type": "board/repo/v2", "remote": "octo/notes"})
    );
    for (path, bytes) in &files {
        assert!(
            !String::from_utf8_lossy(bytes).contains("Release Board"),
            "{path} holds the far title"
        );
    }
    let checked = boards
        .personal
        .run(&["--json", "check", "--healthy", "--all"]);
    let report = json(&checked);
    let team_codes: Vec<&Value> = (report["data"].as_array().unwrap().iter())
        .filter(|entry| {
            entry["logical"].as_str().is_some_and(|logical| {
                logical.starts_with("/team/foreign") || logical.starts_with("/team/repositories")
            })
        })
        .map(|entry| &entry["code"])
        .collect();
    assert_eq!(team_codes, [&Value::Null, &Value::Null], "{report}");
}

#[test]
fn resolve_reads_the_far_record_live_through_renames_deletes_and_unmounts() {
    let boards = Boards::new();
    boards.call("add", &adding("Release", "/repos/notes/tasks/release.md"));
    let stored = boards.file("foreign/release.json").unwrap();
    assert_eq!(
        boards.resolved("/foreign/release"),
        json!({
            "path": "/foreign/release",
            "state": "resolved",
            "read": "/repos/notes/tasks/release.md",
            "title": "Release Board",
            "status": "open",
        })
    );
    boards.far_at(&[(
        "tasks/shipped/board-0-2.md",
        task(Some(ID), "Ship Board 0.2", "done"),
    )]);
    assert_eq!(
        boards.resolved("/foreign/release"),
        json!({
            "path": "/foreign/release",
            "state": "resolved",
            "read": "/repos/notes/tasks/shipped/board-0-2.md",
            "title": "Ship Board 0.2",
            "status": "done",
        })
    );
    boards.far_at(&[
        ("tasks/a.md", task(Some(ID), "A", "open")),
        ("tasks/b.md", task(Some(ID), "B", "open")),
    ]);
    assert_eq!(boards.resolved("/foreign/release")["state"], "ambiguous");
    boards.far_at(&[("tasks/other.md", task(Some(OTHER_ID), "Other", "open"))]);
    assert_eq!(
        boards.resolved("/foreign/release"),
        json!({
            "path": "/foreign/release",
            "state": "missing",
            "read": null,
            "title": null,
            "status": null,
        })
    );
    boards
        .personal
        .board
        .write("repos/notes.json", Item::Deleted);
    assert_eq!(boards.resolved("/foreign/release")["state"], "unmounted");
    assert_eq!(boards.file("foreign/release.json").unwrap(), stored);
}

#[test]
fn resolve_refuses_more_than_200_paths_and_a_path_that_is_no_reference() {
    let boards = Boards::new();
    let paths: Vec<String> = (0..201).map(|at| format!("/foreign/r{at}")).collect();
    let refused = boards.refused("resolve", &json!({"paths": paths}));
    assert_eq!(refused["code"], "foreign::resolve::too_many");
    boards
        .personal
        .write("tasks/local.md", &task(None, "Local", "open"));
    let wrong = boards.refused("resolve", &json!({"paths": ["/tasks/local.md"]}));
    assert_eq!(wrong["code"], "foreign::ref::wrong_type");
    let absent = boards.refused("resolve", &json!({"paths": ["/foreign/nothing"]}));
    assert_eq!(absent["code"], "foreign::ref::not_found");
}

#[test]
fn list_gives_each_reference_with_its_row_and_the_local_records_that_name_it() {
    let boards = Boards::new();
    boards.call("add", &adding("Release", "/repos/notes/tasks/release.md"));
    boards.call("add", &json!({"title": "Offsite"}));
    let set = boards.personal.run_in(
        boards.personal.board.workdir(),
        &["--json", "call", "priorities.set", "--stdin"],
        &json!({"horizon": "short", "id": "release", "title": "Ship the release", "covers": ["/foreign/release"]})
            .to_string(),
    );
    assert_eq!(set.code, 0, "{}", text(&set.stdout));
    let listed = boards.call("list", &json!({}));
    assert_eq!(
        listed["references"],
        json!([
            {
                "path": "/foreign/offsite",
                "title": "Offsite",
                "board": null,
                "id": null,
                "url": null,
                "resolved": {"path": "/foreign/offsite", "state": "no_target", "read": null, "title": null, "status": null},
                "referenced_by": 0,
            },
            {
                "path": "/foreign/release",
                "title": "Release",
                "board": REMOTE,
                "id": ID,
                "url": null,
                "resolved": {
                    "path": "/foreign/release",
                    "state": "resolved",
                    "read": "/repos/notes/tasks/release.md",
                    "title": "Release Board",
                    "status": "open",
                },
                "referenced_by": 1,
            },
        ])
    );
}

#[test]
fn a_priorities_entry_covering_a_foreign_reference_checks_and_lists_its_resolved_row() {
    let boards = Boards::new();
    boards.call("add", &adding("Release", "/repos/notes/tasks/release.md"));
    let set = boards.personal.run_in(
        boards.personal.board.workdir(),
        &["--json", "call", "priorities.set", "--stdin"],
        &json!({"horizon": "short", "id": "release", "title": "Ship the release", "covers": ["/foreign/release"]})
            .to_string(),
    );
    assert_eq!(set.code, 0, "{}", text(&set.stdout));
    assert_eq!(
        boards.checked("/priorities"),
        codes(&[("/priorities", None)])
    );
    let listed = boards.personal.run(&["--json", "call", "priorities.list"]);
    assert_eq!(listed.code, 0, "{}", text(&listed.stdout));
    assert_eq!(
        json(&listed)["data"]["output"]["short"][0]["covers"],
        json!([{
            "path": "/foreign/release",
            "type": "foreign/ref/v1",
            "title": "Release",
            "status": null,
            "resolved": {
                "path": "/foreign/release",
                "state": "resolved",
                "read": "/repos/notes/tasks/release.md",
                "title": "Release Board",
                "status": "open",
            },
        }])
    );
}
