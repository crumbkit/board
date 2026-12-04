//! `migrate` through the binary, in a personal board that commits each put
//! and mounts a notes repository at /repos/notes, whose origin names a
//! GitHub repository and whose main follows a bare remote: the proposal pairs a
//! task with a folder only through typed evidence, applying it writes the
//! project records, deletes or keeps each project task, writes a notes
//! task's project with no root task, rewrites the references through a
//! pointer and names
//! the `board rm` that removes it, and leaves
//! nothing for `tasks migrate` to refuse; a changed task's entry is
//! refused alone, and a run after a crash between commits rewrites only
//! the far task.

use std::path::PathBuf;

use super::*;

/// The far project task's stable id.
const FAR_ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy7";

/// The plugins the personal board enables.
const PLUGINS: [&str; 5] = ["rules", "boundary", "tasks", "plans", "projects"];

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
        // The origin names the notes repository on GitHub, and main follows
        // a second remote, the bare one, which sync uses.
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

    /// The hint `migrate` gives the entry for `task`, if any.
    fn hint(output: &Value, task: &str) -> Value {
        (output["entries"].as_array().unwrap().iter())
            .find(|row| row["task"] == task)
            .unwrap_or_else(|| panic!("no row for {task}: {output}"))["hint"]
            .clone()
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

/// The notes project task's project lists no root task, because a project
/// lists only tasks in its own board, and the far task is pushed as v3
/// with its child left as it is.
fn assert_release_far(migrating: &Migrating) {
    let release = migrating.record("projects/release.md");
    assert_eq!(release.get("tasks"), None, "{release}");
    let far = migrating.pushed("tasks/release.md");
    assert!(far.contains("$type: \"tasks/task/v3\""), "{far}");
    assert!(!far.contains("kind:"), "{far}");
    assert!(
        (migrating.pushed("tasks/release-part.md")).contains("parent:"),
        "the far task's children are left as they are"
    );
}

#[test]
fn applying_moves_refs_keeps_a_blocked_task_writes_a_notes_tasks_project_rewrites_pointer_refs_and_tasks_migrate_then_succeeds()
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
    assert_release_far(&migrating);
    let tasks = migrating.run("tasks.migrate", &json!({"yes": true}));
    assert_eq!(tasks.0.code, 0, "{}", tasks.1);
    for prefix in ["/projects/", "/tasks/"] {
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
    let before = migrating.own_tasks();
    let applied = migrating.migrate(&json!({"plan": "/proposals/two.md", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/repos/notes/tasks/release.md").0,
        "done",
        "{applied}"
    );
    assert_eq!(migrating.own("projects/release.md").unwrap(), recorded);
    assert_eq!(migrating.own_tasks(), before - 1, "only web's task went");
    let far = migrating.pushed("tasks/release.md");
    assert!(far.contains("$type: \"tasks/task/v3\""), "{far}");
}

impl Migrating {
    /// The refusal `projects.migrate` gives `input`, which must exit non-zero.
    fn refused(&self, input: &Value) -> Value {
        let (ran, document) = self.run("projects.migrate", input);
        assert_ne!(ran.code, 0, "{document}");
        document
    }

    /// Stores `proposal` as the JSON record at `path`, as the owner's edit
    /// of a proposal leaves it.
    fn put_proposal(&self, path: &str, proposal: &Value) {
        let ran = self.personal.run_in(
            &self.own_root(),
            &["--json", "put", path],
            &proposal.to_string(),
        );
        assert_eq!(ran.code, 0, "{}", text(&ran.stdout));
    }

    /// The proposal `migrate` makes now, with each entry changed by `edit`.
    fn edited(&self, edit: impl Fn(&mut Value)) -> Value {
        let mut proposal = self.migrate(&json!({}))["proposal"].clone();
        for entry in proposal["projects"].as_array_mut().unwrap() {
            edit(entry);
        }
        proposal
    }

    /// How many files the personal board's tasks folder holds, none when
    /// it is gone.
    fn own_tasks(&self) -> usize {
        std::fs::read_dir(self.own_root().join("tasks")).map_or(0, Iterator::count)
    }
}

/// The far project task, with its stable id.
fn far_release() -> (&'static str, String) {
    (
        "tasks/release.md",
        format!(
            "---\n$id: \"{FAR_ID}\"\n$type: tasks/task/v2\ntitle: Release\nstatus: open\n\
             kind: project\n---\n# Release\n"
        ),
    )
}

#[test]
fn an_entry_whose_recorded_flag_disagrees_with_the_board_is_refused_and_its_twin_applies() {
    let migrating = Migrating::new(
        &[
            ("tasks/maps.md", project_task("Maps", &json!({}), "")),
            ("tasks/web.md", project_task("Web", &json!({}), "")),
        ],
        &[],
    );
    let proposal = migrating.edited(|entry| {
        if entry["task"] == "/tasks/maps.md" {
            entry["recorded"] = json!(true);
        }
    });
    migrating.put_proposal("/proposals/edited", &proposal);
    let applied = migrating.migrate(&json!({"plan": "/proposals/edited", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/tasks/maps.md"),
        ("refused".to_owned(), json!("projects::task::changed")),
        "{applied}"
    );
    assert_eq!(Migrating::state(&applied, "/tasks/web.md").0, "done");
    assert!(migrating.own("projects/maps.md").is_none());
    assert!(migrating.own("tasks/maps.md").is_some());
    assert!(migrating.own("projects/web.md").is_some());
}

#[test]
fn migrate_refuses_a_taken_name_a_missing_reason_and_an_unknown_parent_each_alone_beside_applied_twins()
 {
    let migrating = Migrating::new(
        &[
            (
                "projects/existing.md",
                "---\n$type: projects/project/v1\ntitle: Existing\nstatus: active\n---\n"
                    .to_owned(),
            ),
            ("tasks/a.md", project_task("A", &json!({}), "")),
            ("tasks/b.md", project_task("B", &json!({}), "")),
            ("tasks/c.md", project_task("C", &json!({}), "")),
            ("tasks/d.md", project_task("D", &json!({}), "")),
            ("tasks/e.md", project_task("E", &json!({}), "")),
            ("tasks/f.md", project_task("F", &json!({}), "")),
        ],
        &[],
    );
    let proposal = migrating.edited(|entry| match entry["task"].as_str().unwrap() {
        "/tasks/a.md" => entry["name"] = json!("existing"),
        "/tasks/b.md" => entry["status"] = json!("paused"),
        "/tasks/c.md" => entry["parent"] = json!("nowhere"),
        "/tasks/e.md" => {
            entry["status"] = json!("paused");
            entry["reason"] = json!("Waits on the release");
        }
        "/tasks/f.md" => entry["parent"] = json!("d"),
        _ => {}
    });
    migrating.put_proposal("/proposals/edited", &proposal);
    let applied = migrating.migrate(&json!({"plan": "/proposals/edited", "yes": true}));
    for (task, code) in [
        ("/tasks/a.md", "projects::name::taken"),
        ("/tasks/b.md", "projects::status::reason"),
        ("/tasks/c.md", "projects::parent::not_found"),
    ] {
        assert_eq!(
            Migrating::state(&applied, task),
            ("refused".to_owned(), json!(code)),
            "{task}: {applied}"
        );
    }
    for task in ["/tasks/d.md", "/tasks/e.md", "/tasks/f.md"] {
        assert_eq!(
            Migrating::state(&applied, task).0,
            "done",
            "{task}: {applied}"
        );
    }
    assert_eq!(
        migrating.record("projects/e.md")["reason"],
        "Waits on the release"
    );
    assert_eq!(
        migrating.record("projects/f.md")["parent"],
        "/projects/d.md"
    );
    for task in ["tasks/a.md", "tasks/b.md", "tasks/c.md"] {
        assert!(migrating.own(task).is_some(), "{task}");
    }
}

#[test]
fn migrate_refuses_misused_flags_and_a_plan_that_is_no_proposal_and_admits_their_twins() {
    let migrating = Migrating::new(
        &[("tasks/maps.md", project_task("Maps", &json!({}), ""))],
        &[],
    );
    for (input, code) in [
        (json!({"yes": true}), "projects::migrate::input"),
        (
            json!({"out": "/proposals/a.md", "plan": "/proposals/a.md"}),
            "projects::migrate::input",
        ),
        (
            json!({"plan": "/tasks/maps.md"}),
            "projects::proposal::invalid",
        ),
    ] {
        let document = migrating.refused(&input);
        assert_eq!(document["code"], code, "{input}: {document}");
    }
    assert!(migrating.own("proposals/a.md").is_none());
    let stored = migrating.migrate(&json!({"out": "/proposals/a.md"}));
    assert_eq!(stored["out"], "/proposals/a.md");
    let checked = migrating.migrate(&json!({"plan": "/proposals/a.md"}));
    assert_eq!(Migrating::state(&checked, "/tasks/maps.md").0, "proposed");
    assert_eq!(checked["wrote"], false);
}

#[test]
fn a_child_whose_parent_is_a_far_entry_applies_under_that_entrys_project() {
    let migrating = Migrating::new(
        &[("tasks/child.md", project_task("Child", &json!({}), ""))],
        &[far_release()],
    );
    let parented = |entry: &mut Value| {
        if entry["task"] == "/tasks/child.md" {
            entry["parent"] = json!("release");
        }
    };
    migrating.put_proposal("/proposals/one", &migrating.edited(parented));
    let applied = migrating.migrate(&json!({"plan": "/proposals/one", "yes": true}));
    for task in ["/repos/notes/tasks/release.md", "/tasks/child.md"] {
        assert_eq!(
            Migrating::state(&applied, task).0,
            "done",
            "{task}: {applied}"
        );
    }
    assert_eq!(
        migrating.record("projects/child.md")["parent"],
        "/projects/release.md"
    );
}

#[test]
fn a_skipped_child_project_keeps_its_parent_task_and_stays_a_project_task_until_its_own_run() {
    let migrating = Migrating::new(
        &[
            ("tasks/top.md", project_task("Top", &json!({}), "")),
            (
                "tasks/sub.md",
                project_task("Sub", &json!({"parent": "/tasks/top.md"}), ""),
            ),
        ],
        &[],
    );
    let proposal = migrating.edited(|entry| {
        if entry["task"] == "/tasks/sub.md" {
            entry["skip"] = json!(true);
        }
    });
    migrating.put_proposal("/proposals/one", &proposal);
    let applied = migrating.migrate(&json!({"plan": "/proposals/one", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/tasks/top.md").0,
        "done",
        "{applied}"
    );
    assert_eq!(Migrating::state(&applied, "/tasks/sub.md").0, "skipped");
    assert_eq!(
        migrating.record("projects/top.md")["tasks"],
        json!(["/tasks/top.md"])
    );
    let sub = migrating.record("tasks/sub.md");
    assert_eq!(
        (&sub["$type"], &sub["kind"], &sub["parent"]),
        (
            &json!("tasks/task/v2"),
            &json!("project"),
            &json!("/tasks/top.md")
        )
    );

    let again = migrating.migrate(&json!({"out": "/proposals/two.md"}));
    let applied = migrating.migrate(&json!({"plan": "/proposals/two.md", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/tasks/sub.md").0,
        "done",
        "{again}"
    );
    assert_eq!(
        migrating.record("projects/sub.md")["parent"],
        "/projects/top.md",
        "the kept parent task's project is the child's parent"
    );
}

#[test]
fn a_paired_folder_keeps_its_name_against_an_unpaired_task_that_sorts_first_or_matches_a_folder() {
    let migrating = Migrating::new(
        &[
            ("tasks/maps.md", project_task("Maps", &json!({}), "")),
            ("tasks/web.md", project_task("Web", &json!({}), "")),
            (
                "projects/cartography/decisions/d.json",
                decision(&["/tasks/maps.md"]),
            ),
            ("projects/web/decisions/w.json", decision(&[])),
            ("tasks/team.md", project_task("Team", &json!({}), "")),
            (
                "projects/team.json",
                json!({"$type": "board/mount/v1", "path": "/repos/notes/projects/team"})
                    .to_string(),
            ),
        ],
        &[
            (
                "tasks/cartography.md",
                project_task("Cartography", &json!({}), ""),
            ),
            ("projects/team/notes.md", "# Team\n".to_owned()),
        ],
    );
    let output = migrating.migrate(&json!({}));
    for (task, name) in [
        ("/tasks/maps.md", "cartography"),
        ("/repos/notes/tasks/cartography.md", "cartography-2"),
        ("/tasks/web.md", "web-2"),
        ("/tasks/team.md", "team-2"),
    ] {
        assert_eq!(
            Migrating::entry(&output, task)["name"],
            name,
            "{task}: {output}"
        );
    }
}

/// Writes a project at `projects/<name>.md` titled `title` with no root
/// task and the brief `brief`, as a run that stopped before the notes
/// commit, or the owner, leaves it.
fn written_project(migrating: &Migrating, name: &str, title: &str, brief: &str) {
    migrating.personal.write(
        &format!("projects/{name}.md"),
        &format!("---\n$type: projects/project/v1\ntitle: {title}\nstatus: active\n---\n{brief}"),
    );
    migrating.commit("written");
}

#[test]
fn a_recorded_entry_renamed_by_the_owner_is_refused_and_its_unrenamed_twin_applies() {
    let migrating = Migrating::new(&[], &[far_release()]);
    written_project(&migrating, "release", "Release", "# Release\n");
    let renamed = migrating.edited(|entry| {
        assert_eq!(entry["recorded"], true, "{entry}");
        entry["name"] = json!("shipping");
        entry["recorded"] = json!(false);
    });
    migrating.put_proposal("/proposals/renamed", &renamed);
    let applied = migrating.migrate(&json!({"plan": "/proposals/renamed", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/repos/notes/tasks/release.md"),
        ("refused".to_owned(), json!("projects::task::changed")),
        "{applied}"
    );
    assert!(migrating.own("projects/shipping.md").is_none());
    let twin = migrating.edited(|_| {});
    migrating.put_proposal("/proposals/twin", &twin);
    let applied = migrating.migrate(&json!({"plan": "/proposals/twin", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/repos/notes/tasks/release.md").0,
        "done",
        "{applied}"
    );
    assert!(
        migrating
            .pushed("tasks/release.md")
            .contains("tasks/task/v3")
    );
}

#[test]
fn a_project_with_another_name_and_title_is_not_taken_as_recorded_and_the_entry_applies() {
    let migrating = Migrating::new(&[], &[far_release()]);
    written_project(&migrating, "ops", "Ops", "# Ops\n");
    let proposed = migrating.migrate(&json!({"out": "/proposals/one.md"}));
    let release = Migrating::entry(&proposed, "/repos/notes/tasks/release.md");
    assert_eq!(
        (&release["name"], release.get("recorded")),
        (&json!("release"), None),
        "{proposed}"
    );
    let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/repos/notes/tasks/release.md").0,
        "done",
        "{applied}"
    );
    assert_eq!(migrating.record("projects/release.md")["title"], "Release");
    assert_eq!(migrating.record("projects/ops.md")["title"], "Ops");
}

#[test]
fn a_far_child_of_a_far_entry_applies_under_its_parents_project_without_any_id() {
    let migrating = Migrating::new(
        &[],
        &[
            (
                "tasks/alpha.md",
                "---\n$type: tasks/task/v2\ntitle: Alpha\nstatus: open\nkind: project\n---\n"
                    .to_owned(),
            ),
            (
                "tasks/beta.md",
                "---\n$type: tasks/task/v2\ntitle: Beta\nstatus: open\nkind: project\n\
                 parent: /tasks/alpha.md\n---\n"
                    .to_owned(),
            ),
        ],
    );
    migrating.migrate(&json!({"out": "/proposals/one.md"}));
    let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
    for task in ["/repos/notes/tasks/alpha.md", "/repos/notes/tasks/beta.md"] {
        assert_eq!(
            Migrating::state(&applied, task).0,
            "done",
            "{task}: {applied}"
        );
    }
    assert_eq!(
        migrating.record("projects/beta.md")["parent"],
        "/projects/alpha.md"
    );
}

#[test]
fn two_entries_that_share_a_name_refuse_the_second_and_apply_the_first() {
    let migrating = Migrating::new(
        &[
            ("tasks/p.md", project_task("P", &json!({}), "")),
            ("tasks/q.md", project_task("Q", &json!({}), "")),
        ],
        &[],
    );
    let proposal = migrating.edited(|entry| entry["name"] = json!("z"));
    migrating.put_proposal("/proposals/one", &proposal);
    let applied = migrating.migrate(&json!({"plan": "/proposals/one", "yes": true}));
    assert_eq!(
        Migrating::state(&applied, "/tasks/p.md").0,
        "done",
        "{applied}"
    );
    assert_eq!(
        Migrating::state(&applied, "/tasks/q.md"),
        ("refused".to_owned(), json!("projects::name::taken")),
        "{applied}"
    );
    assert_eq!(migrating.record("projects/z.md")["title"], "P");
    assert!(migrating.own("tasks/q.md").is_some());
}

#[test]
fn a_path_a_proposal_cannot_hold_refuses_migrate_and_its_renamed_twin_is_proposed() {
    let migrating = Migrating::new(
        &[(
            "tasks/big plan.md",
            project_task("Big plan", &json!({}), ""),
        )],
        &[],
    );
    let document = migrating.refused(&json!({"out": "/proposals/one.md"}));
    assert_eq!(document["code"], "projects::proposal::path", "{document}");
    assert!(
        document.to_string().contains("/tasks/big plan.md"),
        "{document}"
    );
    assert!(migrating.own("proposals/one.md").is_none());
    run_git(
        &migrating.own_root(),
        &["mv", "tasks/big plan.md", "tasks/big-plan.md"],
    );
    migrating.commit("renamed");
    let output = migrating.migrate(&json!({"out": "/proposals/one.md"}));
    assert_eq!(
        Migrating::entry(&output, "/tasks/big-plan.md")["name"],
        "big-plan"
    );
}

/// A far v2 project task at `tasks/<stem>.md` in the notes repository,
/// titled `title`, with the body `# <stem>`.
fn far_task(stem: &str, title: &str) -> (String, String) {
    (
        format!("tasks/{stem}.md"),
        format!(
            "---\n$type: tasks/task/v2\ntitle: {title}\nstatus: open\nkind: project\n---\n# {stem}\n"
        ),
    )
}

/// The owner's projects that share the far release task's name or title
/// but lack some evidence that migrate wrote them for it: each refuses the
/// entry and leaves the project and the far task as they were.
#[test]
fn an_owner_project_that_shares_a_far_tasks_name_or_title_refuses_the_entry_and_is_left_alone() {
    let owners = [
        ("release", "Shipping", "# Release\n", None),
        ("shipping", "Release", "# Release\n", None),
        ("release", "Release", "The owner's own brief.\n", None),
        ("release", "Release", "# Release\n", Some("/tasks/root.md")),
    ];
    for (name, title, brief, root) in owners {
        let migrating = Migrating::new(
            &[(
                "tasks/root.md",
                "---\n$type: tasks/task/v3\ntitle: Root\nstatus: open\n---\n".to_owned(),
            )],
            &[far_release()],
        );
        let tasks = root.map_or(String::new(), |root| format!("tasks: [\"{root}\"]\n"));
        let project = format!(
            "---\n$type: projects/project/v1\ntitle: {title}\nstatus: active\n{tasks}---\n{brief}"
        );
        migrating
            .personal
            .write(&format!("projects/{name}.md"), &project);
        migrating.commit("the owner's project");
        let proposed = migrating.migrate(&json!({"out": "/proposals/one.md"}));
        let release = Migrating::entry(&proposed, "/repos/notes/tasks/release.md");
        assert_eq!(release.get("recorded"), None, "{name}: {proposed}");
        let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
        assert_eq!(
            Migrating::state(&applied, "/repos/notes/tasks/release.md"),
            ("refused".to_owned(), json!("projects::project::collides")),
            "{name} {title}: {applied}"
        );
        assert_eq!(
            Migrating::hint(&applied, "/repos/notes/tasks/release.md"),
            json!(collides_hint(name)),
            "{applied}"
        );
        assert_eq!(
            migrating.own(&format!("projects/{name}.md")).unwrap(),
            project
        );
        assert!(
            (migrating.pushed("tasks/release.md")).contains("kind: project"),
            "{name} {title}"
        );
    }
}

/// The hint `projects::project::collides` gives the far release task's
/// entry when it collides with `projects/<name>.md`.
fn collides_hint(name: &str) -> String {
    format!(
        "if a run of migrate wrote /projects/{name}.md from an edited entry and stopped, the \
         project counts as recorded only when its name is the task's file-name slug, alone \
         or with a `-<n>` suffix: rename the project to such a name if it has another, give \
         the project the task's title or the task the project's title, and run migrate again; \
         otherwise set `skip: true` to leave /repos/notes/tasks/release.md as it is, or rename \
         or retitle /projects/{name}.md or the task so they share neither, and run migrate again"
    )
}

/// The twin of the collides refusal: a project that a run wrote from an
/// edited entry before it stopped is recorded, and the entry applies,
/// once the owner does what the hint says: gives the project the task's
/// title, gives it the task's file-name slug as its name, or gives the
/// task the project's title.
#[test]
fn a_project_written_from_an_edited_entry_is_recorded_once_the_owner_follows_the_collides_hint() {
    let edited = [
        ("release", "Shipping", "retitle the project"),
        ("shipping", "Release", "rename the project"),
        ("release", "Shipping", "retitle the task"),
    ];
    for (name, title, recovery) in edited {
        let migrating = Migrating::new(&[], &[far_release()]);
        written_project(&migrating, name, title, "# Release\n");
        let proposed = migrating.migrate(&json!({"out": "/proposals/one.md"}));
        let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
        assert_eq!(
            Migrating::state(&applied, "/repos/notes/tasks/release.md").1,
            json!("projects::project::collides"),
            "{recovery}: {proposed} {applied}"
        );
        let recorded = match recovery {
            "retitle the project" => {
                written_project(&migrating, "release", "Release", "# Release\n");
                ("release", "Release")
            }
            "rename the project" => {
                run_git(
                    &migrating.own_root(),
                    &["mv", "projects/shipping.md", "projects/release.md"],
                );
                migrating.commit("renamed");
                ("release", "Release")
            }
            _ => {
                let (path, text) = far_release();
                migrating.clone.write(
                    path,
                    Item::Fresh(&text.replace("title: Release", "title: Shipping")),
                );
                let root = migrating.clone.workdir().to_path_buf();
                run_git(&root, &["commit", "-qam", "retitled"]);
                run_git(&root, &["push", "-q", "bare", "main"]);
                let head = run_git(&root, &["rev-parse", "HEAD"]);
                let pointer = json!({"$type": "board/mount/v1", "repo": root,
                    "follow": "main", "commit": head});
                migrating
                    .personal
                    .write("repos/notes.json", &pointer.to_string());
                // Board may already have moved the pin as it follows main,
                // which leaves nothing to commit.
                let own = migrating.own_root();
                run_git(&own, &["add", "-A"]);
                run_git(
                    &own,
                    &["commit", "-qm", "the task retitled", "--allow-empty"],
                );
                ("release", "Shipping")
            }
        };
        let proposed = migrating.migrate(&json!({"out": "/proposals/two.md"}));
        let release = Migrating::entry(&proposed, "/repos/notes/tasks/release.md");
        assert_eq!(
            (&release["name"], &release["recorded"]),
            (&json!(recorded.0), &json!(true)),
            "{recovery}: {proposed}"
        );
        let applied = migrating.migrate(&json!({"plan": "/proposals/two.md", "yes": true}));
        assert_eq!(
            Migrating::state(&applied, "/repos/notes/tasks/release.md").0,
            "done",
            "{recovery}: {applied}"
        );
        assert_eq!(migrating.record("projects/release.md")["title"], recorded.1);
        assert!(
            migrating.own("projects/shipping.md").is_none(),
            "{recovery}"
        );
        assert!(
            migrating
                .pushed("tasks/release.md")
                .contains("tasks/task/v3")
        );
    }
}

/// The twin: a project that has the far task's name, alone or with a
/// number, and its title, lists no root task and holds the far task's body
/// as its brief is the one migrate wrote, so the entry is recorded and
/// applying it rewrites only the far task.
#[test]
fn a_project_migrate_wrote_for_a_far_task_is_recorded_and_the_entry_rewrites_only_the_far_task() {
    for name in ["release", "release-2"] {
        let migrating = Migrating::new(&[], &[far_release()]);
        written_project(&migrating, name, "Release", "# Release\n");
        let written = migrating.own(&format!("projects/{name}.md")).unwrap();
        let proposed = migrating.migrate(&json!({"out": "/proposals/one.md"}));
        let release = Migrating::entry(&proposed, "/repos/notes/tasks/release.md");
        assert_eq!(
            (&release["name"], &release["recorded"]),
            (&json!(name), &json!(true)),
            "{proposed}"
        );
        let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
        assert_eq!(
            Migrating::state(&applied, "/repos/notes/tasks/release.md").0,
            "done",
            "{name}: {applied}"
        );
        assert_eq!(
            migrating.own(&format!("projects/{name}.md")).unwrap(),
            written
        );
        assert!(
            migrating
                .pushed("tasks/release.md")
                .contains("tasks/task/v3")
        );
    }
}

/// Two far tasks share a title. With only the first's project written, the
/// second is not taken as recorded through it, nor refused by it: it gets
/// its own project. Its twin, with both projects written, records each
/// entry under its own project.
#[test]
fn two_far_tasks_that_share_a_title_are_each_recorded_only_under_their_own_project() {
    for written in [&["alpha"][..], &["alpha", "beta"]] {
        let notes = [far_task("alpha", "Ship"), far_task("beta", "Ship")];
        let notes: Vec<(&str, String)> = (notes.iter())
            .map(|(path, text)| (path.as_str(), text.clone()))
            .collect();
        let migrating = Migrating::new(&[], &notes);
        for name in written {
            written_project(&migrating, name, "Ship", &format!("# {name}\n"));
        }
        let proposed = migrating.migrate(&json!({"out": "/proposals/one.md"}));
        for name in ["alpha", "beta"] {
            let entry = Migrating::entry(&proposed, &format!("/repos/notes/tasks/{name}.md"));
            let recorded = written.contains(&name);
            assert_eq!(
                (&entry["name"], entry.get("recorded").is_some()),
                (&json!(name), recorded),
                "{written:?}: {proposed}"
            );
        }
        let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
        for name in ["alpha", "beta"] {
            assert_eq!(
                Migrating::state(&applied, &format!("/repos/notes/tasks/{name}.md")).0,
                "done",
                "{written:?}: {applied}"
            );
            let project = migrating.own(&format!("projects/{name}.md")).unwrap();
            assert!(project.ends_with(&format!("# {name}\n")), "{project}");
        }
    }
}

/// Two far tasks share a file-name slug, title and body, so the first run
/// names their projects `release` and `release-2`. With both projects
/// written before a crash, the next run records each task under its own
/// project and leaves neither project behind; with only the first written,
/// the second task is not taken as recorded through it.
#[test]
fn two_far_tasks_that_share_a_slug_title_and_body_are_each_recorded_under_their_own_project() {
    let task = "---\n$type: tasks/task/v2\ntitle: Release\nstatus: open\nkind: project\n---\n\
                # Release\n";
    for written in [&["release"][..], &["release", "release-2"]] {
        let migrating = Migrating::new(
            &[],
            &[
                ("tasks/release.md", task.to_owned()),
                ("tasks/release_.md", task.to_owned()),
            ],
        );
        let first = migrating.migrate(&json!({}));
        for (path, name) in [("release", "release"), ("release_", "release-2")] {
            let entry = Migrating::entry(&first, &format!("/repos/notes/tasks/{path}.md"));
            assert_eq!(entry["name"], name, "{first}");
        }
        for name in written {
            written_project(&migrating, name, "Release", "# Release\n");
        }
        let proposed = migrating.migrate(&json!({"out": "/proposals/one.md"}));
        for (path, name) in [("release", "release"), ("release_", "release-2")] {
            let entry = Migrating::entry(&proposed, &format!("/repos/notes/tasks/{path}.md"));
            assert_eq!(
                (&entry["name"], entry.get("recorded").is_some()),
                (&json!(name), written.contains(&name)),
                "{written:?}: {proposed}"
            );
        }
        let applied = migrating.migrate(&json!({"plan": "/proposals/one.md", "yes": true}));
        for path in ["release", "release_"] {
            assert_eq!(
                Migrating::state(&applied, &format!("/repos/notes/tasks/{path}.md")).0,
                "done",
                "{written:?}: {applied}"
            );
            assert!(
                (migrating.pushed(&format!("tasks/{path}.md"))).contains("tasks/task/v3"),
                "{path}"
            );
        }
        for name in ["release", "release-2"] {
            assert_eq!(
                migrating.record(&format!("projects/{name}.md"))["title"],
                "Release"
            );
        }
    }
}
