//! `new`, `edit` and `check` through the binary, in the personal board of
//! [`Boards`] made to commit each put: `new` writes a project in one
//! commit and each refusal writes nothing beside an admitted twin, `edit` sets fields and keeps the body's bytes, and
//! `check` lists each kind of problem and exits 0 on a clean board.

use super::*;

/// Runs git in the personal board's root, which must succeed, and gives
/// what it printed, trimmed.
#[expect(
    clippy::disallowed_methods,
    reason = "the test commits the fixture with git and counts the commits a call makes"
)]
fn board_git(boards: &Boards, arguments: &[&str]) -> String {
    let ran = std::process::Command::new("git")
        .args(arguments)
        .current_dir(boards.personal.board.workdir())
        .output()
        .unwrap();
    assert!(ran.status.success(), "git {arguments:?}: {ran:?}");
    String::from_utf8(ran.stdout).unwrap().trim().to_owned()
}

/// [`Boards::new`], committing each put, with every file committed.
fn committing() -> Boards {
    let boards = Boards::new();
    let path = boards.personal.board.workdir().join(".board/board.json");
    let mut config: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    config["commit_on_put"] = json!(true);
    boards
        .personal
        .write(".board/board.json", &config.to_string());
    for arguments in [
        ["config", "user.name", "t"].as_slice(),
        &["config", "user.email", "t@t"],
        &["add", "-A"],
        &["commit", "-qm", "fixture"],
    ] {
        board_git(&boards, arguments);
    }
    boards
}

/// How many commits the personal board's HEAD holds.
fn commits(boards: &Boards) -> u32 {
    board_git(boards, &["rev-list", "--count", "HEAD"])
        .parse()
        .unwrap()
}

/// The text of the file at `path` from the personal board's root, or none.
fn file(boards: &Boards, path: &str) -> Option<String> {
    std::fs::read_to_string(boards.personal.board.workdir().join(path)).ok()
}

/// The input that makes the project `web` titled Web.
fn web(fields: &Value) -> Value {
    let mut input = json!({"name": "web", "title": "Web"});
    for (key, value) in fields.as_object().unwrap() {
        input[key] = value.clone();
    }
    input
}

#[test]
fn new_writes_the_project_alone_with_its_brief_as_the_body_in_one_commit() {
    let boards = committing();
    boards
        .personal
        .write("tasks/web-root.md", &task("Web root", "open", &json!({})));
    board_git(&boards, &["add", "-A"]);
    board_git(&boards, &["commit", "-qm", "root task"]);
    let before = commits(&boards);
    let input = web(&json!({
        "parent": "/projects/home.md",
        "repositories": ["/repositories/crumbkit/board"],
        "tasks": ["/tasks/web-root.md"],
        "brief": "The web site.",
    }));
    let output = boards.call("new", &input);
    assert_eq!(output["path"], "/projects/web.md", "{output}");
    assert_eq!(commits(&boards), before + 1);
    let record = file(&boards, "projects/web.md").unwrap();
    assert_eq!(
        record,
        "---\n$type: \"projects/project/v1\"\nparent: \"/projects/home.md\"\n\
         repositories: [\"/repositories/crumbkit/board\"]\nstatus: \"active\"\n\
         tasks: [\"/tasks/web-root.md\"]\ntitle: \"Web\"\n---\n\nThe web site.\n"
    );
    assert_eq!(file(&boards, "projects/web/tasks/README.md"), None);
    let shown = boards.call("show", &json!({"path": "/projects/web.md"}));
    assert_eq!(shown["project"]["realm"], "/projects/home.md");
    let checked = boards.checked("/projects/web");
    assert!(checked.contains_key("/projects/web.md"), "{checked:?}");
    assert!(checked.values().all(Option::is_none), "{checked:?}");
}

/// Each refusal of `new` makes no commit and writes no file, and the twin
/// that differs only in the refused value is written.
#[test]
fn each_refusal_of_new_writes_nothing_and_its_admitted_twin_is_written() {
    let boards = committing();
    boards
        .personal
        .write(
            "tasks/child.md",
            &task("Child", "open", &json!({"parent": "/tasks/ship.md"})),
        )
        .write(
            "tasks/v2.md",
            "---\n$type: tasks/task/v2\ntitle: Old\nstatus: open\n---\n",
        )
        .write("tasks/free.md", &task("Free", "open", &json!({})))
        .write(
            "projects/crew.json",
            &json!({"$type": "plans/decision/v1", "decision": "Crew it", "why": "A name",
                "by": {"session": "local_0a1b"}, "decided": "2026-10-05T09:00:00Z"})
            .to_string(),
        );
    board_git(&boards, &["add", "-A"]);
    board_git(&boards, &["commit", "-qm", "more"]);
    let cases = [
        (json!({"name": "Web Site"}), json!({}), "board::"),
        (json!({"name": "board"}), json!({}), "projects::name::taken"),
        (json!({"name": "crew"}), json!({}), "projects::name::taken"),
        (
            json!({"parent": "/projects/gone.md"}),
            json!({"parent": "/projects/home.md"}),
            "projects::parent::not_found",
        ),
        (
            json!({"parent": "/repos/notes/projects/team.md"}),
            json!({"parent": "/projects/board.md"}),
            "projects::parent::not_found",
        ),
        (
            json!({"repositories": ["/tasks/free.md"]}),
            json!({"repositories": ["/repositories/octo/notes"]}),
            "projects::repository::wrong_type",
        ),
        (
            json!({"tasks": ["/tasks/v2.md"]}),
            json!({"tasks": ["/tasks/free.md"]}),
            "projects::task::unfit",
        ),
        (
            json!({"tasks": ["/tasks/child.md"]}),
            json!({"tasks": ["/tasks/free.md"]}),
            "projects::task::unfit",
        ),
        (
            json!({"tasks": ["/tasks/ship.md"]}),
            json!({"tasks": ["/tasks/free.md"]}),
            "projects::task::unfit",
        ),
        (
            json!({"tasks": ["/repos/notes/tasks/release.md"]}),
            json!({"tasks": ["/tasks/free.md"]}),
            "projects::task::unfit",
        ),
    ];
    for (at, (refused, admitted, code)) in cases.iter().enumerate() {
        let before = commits(&boards);
        let document = boards.refused("new", &web(refused));
        let got = document["code"].as_str().unwrap();
        assert!(got.starts_with(code), "{refused}: {document}");
        assert_eq!(commits(&boards), before, "{refused}");
        assert_eq!(file(&boards, "projects/web.md"), None, "{refused}");
        let name = format!("web-{at}");
        let mut twin = web(admitted);
        twin["name"] = json!(name);
        if twin.get("tasks").is_some() {
            let free = format!("tasks/free-{at}.md");
            boards
                .personal
                .write(&free, &task("Free", "open", &json!({})));
            twin["tasks"] = json!([format!("/{free}")]);
        }
        let output = boards.call("new", &twin);
        assert_eq!(output["path"], format!("/projects/{name}.md"), "{twin}");
        assert_eq!(commits(&boards), before + 1, "{twin}");
    }
}

#[test]
fn new_takes_a_name_whose_folder_holds_only_this_boards_own_records() {
    let boards = committing();
    boards.personal.write(
        "projects/lead/decisions/kept.json",
        &json!({"$type": "plans/decision/v1", "decision": "Keep it", "why": "It works",
            "by": {"session": "local_0a1b"}, "decided": "2026-10-05T09:00:00Z"})
        .to_string(),
    );
    board_git(&boards, &["add", "-A"]);
    board_git(&boards, &["commit", "-qm", "folder"]);
    let before = commits(&boards);
    let output = boards.call("new", &json!({"name": "lead", "title": "Lead"}));
    assert_eq!(output["path"], "/projects/lead.md", "{output}");
    assert_eq!(commits(&boards), before + 1);
}

#[test]
fn edit_refuses_paused_without_a_reason_stores_one_given_and_active_removes_it_keeping_the_body() {
    let boards = committing();
    let path = "/projects/board.md";
    let before = file(&boards, "projects/board.md").unwrap();
    let body = before.split_once("\n---\n").unwrap().1.to_owned();
    let refused = boards.refused("edit", &json!({"path": path, "status": "paused"}));
    assert_eq!(refused["code"], "projects::status::reason", "{refused}");
    assert_eq!(file(&boards, "projects/board.md").unwrap(), before);
    let paused = json!({"path": path, "status": "paused", "reason": "Waits on the owner"});
    boards.call("edit", &paused);
    let shown = boards.board()["project"].clone();
    assert_eq!(
        (&shown["status"], &shown["reason"]),
        (&json!("paused"), &json!("Waits on the owner"))
    );
    let edited = file(&boards, "projects/board.md").unwrap();
    assert!(edited.ends_with(&format!("\n---\n{body}")), "{edited}");
    let active = json!({"path": path, "status": "active", "title": "Board itself"});
    boards.call("edit", &active);
    let shown = boards.board()["project"].clone();
    assert_eq!(
        (&shown["status"], &shown["reason"], &shown["title"]),
        (&json!("active"), &Value::Null, &json!("Board itself"))
    );
    let edited = file(&boards, "projects/board.md").unwrap();
    assert!(!edited.contains("reason:"), "{edited}");
    assert!(edited.ends_with(&format!("\n---\n{body}")), "{edited}");
}

#[test]
fn edit_refuses_a_parent_that_makes_a_cycle_and_admits_one_that_does_not() {
    let boards = committing();
    let refused = boards.refused(
        "edit",
        &json!({"path": "/projects/home.md", "parent": "/projects/board-app.md"}),
    );
    assert_eq!(refused["code"], "projects::parent::cycle", "{refused}");
    boards
        .personal
        .write("projects/other.md", &project("Other", "active", &json!({})));
    boards.call(
        "edit",
        &json!({"path": "/projects/home.md", "parent": "/projects/other.md"}),
    );
    assert_eq!(
        boards.listed("/projects/board-app.md")["realm"],
        "/projects/other.md"
    );
}

#[test]
fn check_lists_each_kind_of_problem_and_exits_1_and_a_clean_board_exits_0() {
    let boards = Boards::new();
    let clean = boards.call("check", &json!({}));
    assert_eq!(clean["clean"], true, "{clean}");
    boards
        .personal
        .write(
            "projects/loose/decisions/d.json",
            &json!({"$type": "plans/decision/v1", "decision": "Go", "why": "Now",
                "by": {"session": "local_0a1b"}, "decided": "2026-10-04T09:00:00Z"})
            .to_string(),
        )
        .write(
            "tasks/old-project.md",
            "---\n$type: tasks/task/v2\ntitle: Old\nstatus: open\nkind: project\n---\n",
        )
        .write(
            "projects/one.md",
            &project(
                "One",
                "active",
                &json!({"tasks": ["/tasks/ship-list.md", "/tasks/free.md"],
                    "parent": "/projects/two.md"}),
            ),
        )
        .write(
            "projects/two.md",
            &project(
                "Two",
                "active",
                &json!({"tasks": ["/tasks/free.md"], "parent": "/projects/one.md"}),
            ),
        )
        .write("tasks/free.md", &task("Free", "open", &json!({})));
    let document = boards.refused("check", &json!({}));
    assert_eq!(document["code"], "projects::check::found", "{document}");
    let fields = &document["fields"];
    assert_eq!(fields["folders"], json!(["/projects/loose"]), "{document}");
    assert_eq!(
        fields["project_tasks"],
        json!(["/tasks/old-project.md"]),
        "{document}"
    );
    assert_eq!(
        fields["parented"],
        json!([{"project": "/projects/one.md", "task": "/tasks/ship-list.md"}]),
        "{document}"
    );
    assert_eq!(
        fields["shared"],
        json!([{"task": "/tasks/free.md",
            "projects": ["/projects/one.md", "/projects/two.md"]}]),
        "{document}"
    );
    assert_eq!(
        fields["cycles"],
        json!(["/projects/one.md", "/projects/two.md"]),
        "{document}"
    );
}

#[test]
fn edit_refuses_a_project_in_a_mounted_board_and_edits_its_own_twin() {
    let boards = committing();
    let refused = boards.refused(
        "edit",
        &json!({"path": "/repos/notes/projects/team.md", "title": "Crew"}),
    );
    assert_eq!(refused["code"], "projects::project::not_local", "{refused}");
    assert_eq!(
        boards.listed("/repos/notes/projects/team.md")["title"],
        "Team"
    );
    boards.call(
        "edit",
        &json!({"path": "/projects/board.md", "title": "Crew"}),
    );
    assert_eq!(boards.listed("/projects/board.md")["title"], "Crew");
}
