//! `migrate` through the binary, in a personal board that commits each put
//! and mounts a notes repository at /repos/notes, whose origin names a
//! GitHub repository and whose main follows a bare remote: the proposal pairs a
//! task with a folder only through typed evidence, applying it writes the
//! project records, deletes or keeps each project task, gives a notes
//! task a stand-in, rewrites the references through a pointer and names
//! the `board rm` that removes it, and leaves
//! nothing for `tasks migrate` to refuse; a changed task's entry is
//! refused alone, and a run after a crash between commits rewrites only
//! the far task.

use std::path::PathBuf;

use super::*;

/// The far project task's stable id.
const FAR_ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy7";

/// The plugins the personal board enables.
const PLUGINS: [&str; 6] = ["rules", "boundary", "tasks", "foreign", "plans", "projects"];

/// Runs git in `directory`, which must succeed, and gives what it printed,
/// trimmed.
#[expect(
    clippy::disallowed_methods,
    reason = "the boards are committed, pushed and read with git"
)]
fn run_git(directory: &Path, arguments: &[&str]) -> String {
    let ran = std::process::Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {arguments:?}: {ran:?}");
    String::from_utf8(ran.stdout).unwrap().trim().to_owned()
}

/// A `tasks/task/v2` task: `fields` beside its type, title and status, then
/// `body`.
fn v2(title: &str, fields: &Value, body: &str) -> String {
    let mut record = json!({"$type": "tasks/task/v2", "title": title, "status": "open"});
    for (key, value) in fields.as_object().unwrap() {
        record[key] = value.clone();
    }
    markdown(record, body)
}

/// A v2 project task titled `title` with `fields` and `body`.
fn project_task(title: &str, fields: &Value, body: &str) -> String {
    let mut fields = fields.clone();
    fields["kind"] = json!("project");
    v2(title, &fields, body)
}

/// A decision whose `refs` are `refs`.
fn decision(refs: &[&str]) -> String {
    json!({"$type": "plans/decision/v1", "decision": "Go", "why": "Now",
        "by": {"session": "local_0a1b"}, "decided": "2026-10-04T09:00:00Z", "refs": refs})
    .to_string()
}

/// An open question that blocks `task`.
fn blocking(task: &str) -> String {
    json!({"$type": "plans/question/v1", "question": "Which way?",
        "by": {"session": "local_0a1b"}, "asked": "2026-10-01T09:00:00Z", "status": "open",
        "blocks": task})
    .to_string()
}

/// The personal board, committing each put, and the clone of the notes
/// repository it mounts at /repos/notes.
struct Migrating {
    personal: Personal,
    clone: Scenario,
    /// The bare remote the clone pushes to.
    beside: tempfile::TempDir,
}

impl Migrating {
    /// The boards, with `own` in the personal board's tree and `notes` in
    /// the notes repository, each committed.
    fn new(own: &[(&str, String)], notes: &[(&str, String)]) -> Self {
        let personal = Personal::enabling(&PLUGINS);
        let beside = tempfile::tempdir().unwrap();
        let remote = beside.path().join("notes.git");
        let bare = remote.to_str().unwrap();
        run_git(beside.path(), &["init", "-q", "--bare", "-b", "main", bare]);
        let clone = Scenario::new();
        let root = clone.workdir().to_path_buf();
        for arguments in [
            ["symbolic-ref", "HEAD", "refs/heads/main"].as_slice(),
            &["config", "user.name", "t"],
            &["config", "user.email", "t@t"],
        ] {
            run_git(&root, arguments);
        }
        let config = json!({"$type": "board/config/v1", "plugins": ["tasks"]}).to_string();
        clone.write(".board/board.json", Item::Fresh(&config));
        for (path, text) in shipped("tasks") {
            clone.write(&path, Item::Fresh(&text));
        }
        clone.write("daily/.gitkeep", Item::Fresh(""));
        for (path, text) in notes {
            clone.write(path, Item::Fresh(text));
        }
        // The origin names the repository a foreign reference records, and
        // main follows a second remote, the bare one, which sync uses.
        for arguments in [
            ["add", "."].as_slice(),
            &["commit", "-qm", "fixture"],
            &["remote", "add", "origin", "git@github.com:octo/notes.git"],
            &["remote", "add", "bare", bare],
            &["push", "-qu", "bare", "main"],
        ] {
            run_git(&root, arguments);
        }
        let head = run_git(&root, &["rev-parse", "HEAD"]);
        let pointer =
            json!({"$type": "board/mount/v1", "repo": root, "follow": "main", "commit": head});
        personal.write("repos/notes.json", &pointer.to_string());
        for (path, text) in own {
            personal.write(path, text);
        }
        let migrating = Self {
            personal,
            clone,
            beside,
        };
        let path = migrating.own_root().join(".board/board.json");
        let mut config: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        config["commit_on_put"] = json!(true);
        migrating
            .personal
            .write(".board/board.json", &config.to_string());
        migrating.commit("fixture");
        migrating
    }

    fn own_root(&self) -> PathBuf {
        self.personal.board.workdir().to_path_buf()
    }

    /// Commits every file of the personal board.
    fn commit(&self, message: &str) {
        let root = self.own_root();
        for arguments in [
            ["config", "user.name", "t"].as_slice(),
            &["config", "user.email", "t@t"],
            &["add", "-A"],
            &["commit", "-qm", message],
        ] {
            run_git(&root, arguments);
        }
    }

    /// The file at `path` in the personal board's tree, or none.
    fn own(&self, path: &str) -> Option<String> {
        std::fs::read_to_string(self.own_root().join(path)).ok()
    }

    /// The file at `path` on the bare remote's main.
    fn pushed(&self, path: &str) -> String {
        run_git(
            &self.beside.path().join("notes.git"),
            &["show", &format!("main:{path}")],
        )
    }

    /// Runs `board --json call <target>` with `input` on stdin.
    fn run(&self, target: &str, input: &Value) -> (Output, Value) {
        let ran = self.personal.run_in(
            &self.own_root(),
            &["--json", "call", target, "--stdin"],
            &input.to_string(),
        );
        let document = json(&ran);
        (ran, document)
    }

    /// The output of `projects.migrate` with `input`, which must answer.
    fn migrate(&self, input: &Value) -> Value {
        let (ran, document) = self.run("projects.migrate", input);
        assert_eq!(ran.code, 0, "{document}");
        document["data"]["output"].clone()
    }

    /// The proposal's entry for the project task at `task`.
    fn entry(output: &Value, task: &str) -> Value {
        (output["proposal"]["projects"].as_array().unwrap().iter())
            .find(|entry| entry["task"] == task)
            .cloned()
            .unwrap_or_else(|| panic!("no entry for {task}: {output}"))
    }

    /// The state `migrate` gives the entry for `task`, with its code.
    fn state(output: &Value, task: &str) -> (String, Value) {
        let row = (output["entries"].as_array().unwrap().iter())
            .find(|row| row["task"] == task)
            .unwrap_or_else(|| panic!("no row for {task}: {output}"));
        (
            row["state"].as_str().unwrap().to_owned(),
            row["code"].clone(),
        )
    }

    /// The frontmatter of the personal board's record at `path`.
    fn record(&self, path: &str) -> Value {
        let ran = self.personal.run(&["--json", "get", &format!("/{path}")]);
        let document = json(&ran);
        assert_eq!(ran.code, 0, "{document}");
        document["data"][0]["record"].clone()
    }

    /// Each entry's code from `board check --healthy --all` whose path
    /// starts with `prefix`.
    fn checked(&self, prefix: &str) -> BTreeMap<String, Option<String>> {
        let report = json(
            &self
                .personal
                .run(&["--json", "check", "--healthy", "--all"]),
        );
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

#[test]
fn migrate_pairs_a_folder_by_a_decisions_refs_never_by_title_and_lists_two_claimants_as_candidates()
{
    let migrating = Migrating::new(
        &[
            ("tasks/maps.md", project_task("Maps", &json!({}), "")),
            ("tasks/web-work.md", project_task("Web", &json!({}), "")),
            ("tasks/alpha.md", project_task("Alpha", &json!({}), "")),
            ("tasks/beta.md", project_task("Beta", &json!({}), "")),
            (
                "projects/cartography/decisions/d.json",
                decision(&["/tasks/maps.md"]),
            ),
            ("projects/web/decisions/w.json", decision(&[])),
            (
                "projects/shared/questions/q.json",
                blocking("/tasks/alpha.md"),
            ),
            (
                "projects/shared/decisions/e.json",
                decision(&["/tasks/beta.md"]),
            ),
        ],
        &[],
    );
    let output = migrating.migrate(&json!({"out": "/proposals/first.md"}));
    let maps = Migrating::entry(&output, "/tasks/maps.md");
    assert_eq!(
        (
            &maps["name"],
            &maps["folder"],
            &maps["evidence"],
            &maps["status"]
        ),
        (
            &json!("cartography"),
            &json!("/projects/cartography"),
            &json!([{"kind": "decision-refs", "record": "/projects/cartography/decisions/d"}]),
            &json!("active")
        ),
        "{output}"
    );
    let web = Migrating::entry(&output, "/tasks/web-work.md");
    assert_eq!(
        (&web["name"], web.get("folder"), &web["title"]),
        (&json!("web-work"), None, &json!("Web")),
        "{output}"
    );
    for task in ["/tasks/alpha.md", "/tasks/beta.md"] {
        let entry = Migrating::entry(&output, task);
        assert_eq!(entry.get("folder"), None, "{task}: {output}");
        assert_eq!(entry["candidates"], json!(["/projects/shared"]), "{task}");
    }
    let alpha = Migrating::entry(&output, "/tasks/alpha.md");
    assert_eq!(
        (&alpha["keep_task"], &alpha["blocking"]),
        (&json!(true), &json!(["/projects/shared/questions/q"]))
    );
    assert_eq!(output["out"], "/proposals/first.md");
    let stored = migrating.record("proposals/first.md");
    assert_eq!(stored["$type"], "projects/proposal/v1");
    assert_eq!(stored["projects"], output["proposal"]["projects"]);
    assert_eq!(
        migrating.checked("/proposals/"),
        codes(&[("/proposals/first.md", None)])
    );
    assert!(migrating.own("projects/cartography.md").is_none());
}

/// A board with a project task whose decision moves, a project task a
/// question blocks, a pointer into the notes repository, and a notes
/// project task with a child.
fn applying() -> Migrating {
    Migrating::new(
        &[
            (
                "tasks/maps.md",
                project_task("Maps", &json!({}), "\nMaps brief.\n"),
            ),
            (
                "tasks/maps-part.md",
                v2("Maps part", &json!({"parent": "/tasks/maps.md"}), ""),
            ),
            (
                "projects/cartography/decisions/d.json",
                decision(&["/tasks/maps.md", "/projects/team/notes.md"]),
            ),
            ("tasks/kept.md", project_task("Kept", &json!({}), "")),
            (
                "projects/keeping/questions/q.json",
                blocking("/tasks/kept.md"),
            ),
            (
                "projects/team.json",
                json!({"$type": "board/mount/v1", "path": "/repos/notes/projects/team"})
                    .to_string(),
            ),
            (
                "projects/release/decisions/r.json",
                decision(&["/repos/notes/tasks/release.md"]),
            ),
        ],
        &[
            (
                "tasks/release.md",
                format!(
                    "---\n$id: \"{FAR_ID}\"\n$type: tasks/task/v2\ntitle: Release\nstatus: open\n\
                     kind: project\n---\n# Release\n"
                ),
            ),
            (
                "tasks/release-part.md",
                v2("Release part", &json!({"parent": "/tasks/release.md"}), ""),
            ),
            ("projects/team/notes.md", "# Team\n".to_owned()),
        ],
    )
}

/// The notes project task has a local stand-in whose foreign reference
/// names its id, and the far task is pushed as v3 with its child left as
/// it is.
fn assert_release_stands_in(migrating: &Migrating) {
    let release = migrating.record("projects/release.md");
    let stand_in = release["tasks"][0].as_str().unwrap().to_owned();
    let standing = migrating.record(&stand_in[1..]);
    assert_eq!(
        (&standing["$type"], &standing["title"]),
        (&json!("tasks/task/v3"), &json!("Release"))
    );
    let foreign = migrating.record(&standing["stands_for"].as_str().unwrap()[1..]);
    assert_eq!(foreign["id"], FAR_ID);
    let far = migrating.pushed("tasks/release.md");
    assert!(far.contains("$type: \"tasks/task/v3\""), "{far}");
    assert!(!far.contains("kind:"), "{far}");
    assert!(
        (migrating.pushed("tasks/release-part.md")).contains("parent:"),
        "the far task's children are left as they are"
    );
}

#[test]
fn applying_moves_refs_keeps_a_blocked_task_stands_in_for_a_notes_task_rewrites_pointer_refs_and_tasks_migrate_then_succeeds()
 {
    let migrating = applying();
    let proposed = migrating.migrate(&json!({"out": "/proposals/one.md"}));
    let team = &proposed["proposal"]["pointers"][0];
    assert_eq!(
        (
            &team["path"],
            &team["target"],
            &team["refs"],
            &team["delete"]
        ),
        (
            &json!("/projects/team"),
            &json!("/repos/notes/projects/team"),
            &json!(["/projects/cartography/decisions/d"]),
            &json!(true)
        ),
        "{proposed}"
    );
    let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
    for task in [
        "/tasks/maps.md",
        "/tasks/kept.md",
        "/repos/notes/tasks/release.md",
    ] {
        assert_eq!(
            Migrating::state(&applied, task),
            ("done".to_owned(), Value::Null),
            "{task}: {applied}"
        );
    }
    let cartography = migrating.record("projects/cartography.md");
    assert_eq!(
        (
            &cartography["title"],
            &cartography["status"],
            &cartography["tasks"]
        ),
        (
            &json!("Maps"),
            &json!("active"),
            &json!(["/tasks/maps-part.md"])
        )
    );
    assert!(
        (migrating.own("projects/cartography.md").unwrap()).ends_with("\nMaps brief.\n"),
        "the task's body is the project's brief"
    );
    assert!(migrating.own("tasks/maps.md").is_none());
    let part = migrating.record("tasks/maps-part.md");
    assert_eq!(
        (&part["$type"], part.get("parent")),
        (&json!("tasks/task/v3"), None)
    );
    let moved = migrating.record("projects/cartography/decisions/d");
    assert_eq!(
        moved["refs"],
        json!([
            "/projects/cartography.md",
            "/repos/notes/projects/team/notes.md"
        ])
    );
    // Board lets only the owner remove a link, so the pointer stays and
    // the output names the command that removes it.
    assert!(migrating.own("projects/team.json").is_some());
    assert_eq!(
        (
            &applied["pointers"][0]["state"],
            &applied["pointers"][0]["remove"]
        ),
        (&json!("rewritten"), &json!("board rm /projects/team")),
        "{applied}"
    );
    let keeping = migrating.record("projects/keeping.md");
    assert_eq!(keeping["tasks"], json!(["/tasks/kept.md"]));
    let kept = migrating.record("tasks/kept.md");
    assert_eq!(
        (&kept["$type"], kept.get("kind")),
        (&json!("tasks/task/v3"), None)
    );
    assert_release_stands_in(&migrating);
    let tasks = migrating.run("tasks.migrate", &json!({"yes": true}));
    assert_eq!(tasks.0.code, 0, "{}", tasks.1);
    for prefix in ["/projects/", "/tasks/", "/foreign/"] {
        let checked = migrating.checked(prefix);
        let broken: Vec<_> = (checked.iter())
            .filter(|(_, code)| code.is_some())
            .collect();
        assert!(broken.is_empty(), "{prefix}: {broken:?}");
    }
}

#[test]
fn a_changed_tasks_entry_is_refused_while_others_apply_and_a_run_after_a_crash_rewrites_only_the_far_task()
 {
    let migrating = Migrating::new(
        &[
            ("tasks/maps.md", project_task("Maps", &json!({}), "")),
            ("tasks/web.md", project_task("Web", &json!({}), "")),
        ],
        &[(
            "tasks/release.md",
            format!(
                "---\n$id: \"{FAR_ID}\"\n$type: tasks/task/v2\ntitle: Release\nstatus: open\n\
                 kind: project\n---\n"
            ),
        )],
    );
    migrating.migrate(&json!({"out": "/proposals/one.md"}));
    migrating
        .personal
        .write("tasks/web.md", &project_task("Web site", &json!({}), ""));
    migrating.commit("web changed");
    // An edit the clone has not committed refuses the notes repository's
    // commit, as a crash after the board's own commit leaves it.
    let far = migrating.clone.workdir().join("tasks/release.md");
    let held = std::fs::read_to_string(&far).unwrap();
    let edited = format!("{held}\nAn edit.\n");
    migrating
        .clone
        .write("tasks/release.md", Item::Fresh(&edited));
    let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/tasks/web.md"),
        ("refused".to_owned(), json!("projects::task::changed")),
        "{applied}"
    );
    assert_eq!(
        Migrating::state(&applied, "/tasks/maps.md").0,
        "done",
        "{applied}"
    );
    assert_eq!(
        Migrating::state(&applied, "/repos/notes/tasks/release.md").0,
        "recorded",
        "{applied}"
    );
    assert!(migrating.own("projects/maps.md").is_some());
    assert!(migrating.own("projects/web.md").is_none());
    let recorded = migrating.own("projects/release.md").unwrap();
    assert!(
        migrating
            .pushed("tasks/release.md")
            .contains("kind: project")
    );

    migrating
        .clone
        .write("tasks/release.md", Item::Fresh(&held));
    let again = migrating.migrate(&json!({"out": "/proposals/two.md"}));
    let release = Migrating::entry(&again, "/repos/notes/tasks/release.md");
    assert_eq!(release["recorded"], true, "{again}");
    let stand_ins = |migrating: &Migrating| {
        std::fs::read_dir(migrating.own_root().join("tasks"))
            .unwrap()
            .count()
    };
    let before = stand_ins(&migrating);
    let applied = migrating.migrate(&json!({"plan": "/proposals/two.md", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/repos/notes/tasks/release.md").0,
        "done",
        "{applied}"
    );
    assert_eq!(migrating.own("projects/release.md").unwrap(), recorded);
    assert_eq!(stand_ins(&migrating), before - 1, "only web's task went");
    let far = migrating.pushed("tasks/release.md");
    assert!(far.contains("$type: \"tasks/task/v3\""), "{far}");
}
