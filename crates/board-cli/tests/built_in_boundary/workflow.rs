//! The workflow plugin through the binary: `workflow.start`, `brief`,
//! `next` and `list` against a built board, each refusal beside its
//! admitted twin.

use super::*;

mod approvals;

/// A workflow of three steps, whose first step's brief names every
/// placeholder.
const WORKFLOW: &str = r#"{"$type": "workflow/workflow/v1", "title": "Development", "steps": [
    {"name": "plan", "actor": "owner", "brief": "Plan {task} as {change} at {step} on {branch}; {unknown} stays."},
    {"name": "build", "actor": "agent", "brief": "Build {change}."},
    {"name": "review", "actor": "/people/ana", "brief": "Review {pr}."}
]}"#;

const SESSION: (&str, &str) = ("BOARD_SESSION", "local_84ccdcef-4c52");

/// A `tasks/task/v3` titled `title`, with `fields` added to its frontmatter.
fn task(title: &str, fields: &str) -> String {
    format!(
        "---\n$type: \"tasks/task/v3\"\ntitle: {title:?}\nstatus: \"open\"\n{fields}---\n\nThe task.\n"
    )
}

/// A board with the tasks and workflow plugins, the workflow at
/// /workflows/development and the task /tasks/fix-the-sync.md.
fn board() -> Fixture {
    let board = Fixture::enabling(&["tasks", "workflow"]);
    board
        .write("workflows/development.json", WORKFLOW)
        .write("tasks/fix-the-sync.md", &task("Fix the sync", ""));
    board
}

/// Starts a change on /tasks/fix-the-sync.md with `flags` added.
fn start(board: &Fixture, flags: &[&str]) -> Value {
    let mut arguments = vec![
        "--task",
        "/tasks/fix-the-sync.md",
        "--workflow",
        "/workflows/development",
    ];
    arguments.extend(flags);
    board.call("workflow.start", &arguments)
}

/// The change record at `/changes/<name>`.
fn change(board: &Fixture, name: &str) -> Value {
    serde_json::from_str(&board.read(&format!("changes/{name}.json"))).unwrap()
}

#[test]
fn start_writes_a_change_named_for_the_tasks_title_at_the_first_step_with_its_links() {
    let board = board();
    let output = start(&board, &["--link", "branch=fix-sync"]);
    assert_eq!(
        output,
        json!({"change": "/changes/fix-the-sync", "step": "plan", "actor": "owner"})
    );
    let record = change(&board, "fix-the-sync");
    assert_eq!(record["$type"], "changes/change/v3");
    assert_eq!(record["title"], "Fix the sync");
    assert_eq!(record["workflow"], "/workflows/development");
    assert_eq!(record["task"], "/tasks/fix-the-sync.md");
    assert_eq!(record["step"], "plan");
    assert_eq!(record["links"], json!({"branch": "fix-sync"}));
    assert!(
        record["started"].as_str().unwrap().ends_with('Z'),
        "{record}"
    );
    assert_eq!(
        board.checked("/changes/"),
        BTreeMap::from([("/changes/fix-the-sync".to_owned(), None)])
    );
}

#[test]
fn a_start_where_the_change_exists_is_refused_and_one_given_another_name_is_admitted() {
    let board = board();
    start(&board, &[]);
    let refused = board.refusal(
        "workflow.start",
        &[
            "--task",
            "/tasks/fix-the-sync.md",
            "--workflow",
            "/workflows/development",
        ],
    );
    assert_eq!(refused["code"], "workflow::start::exists", "{refused}");
    let output = start(&board, &["--name", "fix-sync-again"]);
    assert_eq!(output["change"], "/changes/fix-sync-again");
    assert_eq!(change(&board, "fix-sync-again")["step"], "plan");
}

#[test]
fn a_start_whose_task_or_workflow_is_missing_is_refused_writing_nothing_and_both_present_admitted()
{
    let board = board();
    for (task, workflow, code) in [
        (
            "/tasks/gone.md",
            "/workflows/development",
            "workflow::start::no_task",
        ),
        (
            "/tasks/fix-the-sync.md",
            "/workflows/gone",
            "workflow::start::no_workflow",
        ),
        (
            "/tasks/fix-the-sync.md",
            "/tasks/fix-the-sync.md",
            "workflow::start::no_workflow",
        ),
    ] {
        let refused = board.refusal("workflow.start", &["--task", task, "--workflow", workflow]);
        assert_eq!(refused["code"], code, "{refused}");
        assert!(board.checked("/changes/").is_empty(), "{task} {workflow}");
    }
    start(&board, &[]);
    assert_eq!(board.checked("/changes/").len(), 1);
}

#[test]
fn a_workflow_with_no_steps_a_repeated_step_or_one_named_done_is_refused_and_one_with_unique_steps_admitted()
 {
    let board = board();
    let step = |name: &str| json!({"name": name, "actor": "agent", "brief": "Do it."});
    for steps in [
        json!([]),
        json!([step("plan"), step("plan")]),
        json!([step("plan"), step("done")]),
    ] {
        let workflow = json!({"$type": "workflow/workflow/v1", "title": "Bad", "steps": steps});
        board.write("workflows/bad.json", &workflow.to_string());
        let refused = board.refusal(
            "workflow.start",
            &[
                "--task",
                "/tasks/fix-the-sync.md",
                "--workflow",
                "/workflows/bad",
            ],
        );
        assert_eq!(
            refused["code"], "workflow::start::bad_workflow",
            "{refused}"
        );
        assert!(board.checked("/changes/").is_empty(), "{steps}");
    }
    let workflow = json!({"$type": "workflow/workflow/v1", "title": "Good",
        "steps": [step("plan"), step("build")]});
    board.write("workflows/bad.json", &workflow.to_string());
    let output = board.call(
        "workflow.start",
        &[
            "--task",
            "/tasks/fix-the-sync.md",
            "--workflow",
            "/workflows/bad",
        ],
    );
    assert_eq!(output["step"], "plan");
}

#[test]
fn brief_fills_the_placeholders_and_appends_the_task_links_notes_at_the_step_and_next_command() {
    let board = board();
    start(
        &board,
        &[
            "--link",
            "branch=fix-sync",
            "--link",
            "pr=https://example.com/pull/7",
        ],
    );
    board.call(
        "workflow.next",
        &[
            "--change",
            "/changes/fix-the-sync",
            "--stay",
            "--note",
            "Ana holds it.",
        ],
    );
    let output = board.call("workflow.brief", &["--change", "/changes/fix-the-sync"]);
    assert_eq!(output["brief_line"], "board-brief: /changes/fix-the-sync");
    assert_eq!(
        (&output["step"], &output["actor"]),
        (&json!("plan"), &json!("owner"))
    );
    let at = change(&board, "fix-the-sync")["notes"][0]["at"].clone();
    let expected = format!(
        "board-brief: /changes/fix-the-sync\n\n\
         Plan /tasks/fix-the-sync.md as /changes/fix-the-sync at plan on fix-sync; {{unknown}} stays.\n\n\
         Task: /tasks/fix-the-sync.md, Fix the sync\n\n\
         Links:\n- branch: fix-sync\n- pr: https://example.com/pull/7\n\n\
         Notes at plan:\n- {} Ana holds it.\n\n\
         When the step is done, run: board workflow next --change /changes/fix-the-sync\n",
        at.as_str().unwrap()
    );
    assert_eq!(output["brief"].as_str().unwrap(), expected);
}

#[test]
fn brief_of_a_named_step_gives_that_steps_text_and_actor_and_no_notes_from_another_step() {
    let board = board();
    start(&board, &[]);
    board.call(
        "workflow.next",
        &[
            "--change",
            "/changes/fix-the-sync",
            "--stay",
            "--note",
            "At plan.",
        ],
    );
    let output = board.call(
        "workflow.brief",
        &["--change", "/changes/fix-the-sync", "--step", "build"],
    );
    assert_eq!(
        (&output["step"], &output["actor"]),
        (&json!("build"), &json!("agent"))
    );
    let brief = output["brief"].as_str().unwrap();
    assert!(
        brief.contains("\n\nBuild /changes/fix-the-sync.\n\n"),
        "{brief}"
    );
    assert!(!brief.contains("At plan."), "{brief}");
}

#[test]
fn next_moves_through_the_steps_in_order_and_past_the_last_to_done_and_a_done_change_is_refused() {
    let board = board();
    start(&board, &[]);
    let path = ["--change", "/changes/fix-the-sync"];
    for (from, to, actor) in [
        ("plan", "build", json!("agent")),
        ("build", "review", json!("/people/ana")),
        ("review", "done", Value::Null),
    ] {
        let output = board.call("workflow.next", &path);
        assert_eq!(
            output,
            json!({"change": "/changes/fix-the-sync", "from": from, "step": to, "actor": actor})
        );
        assert_eq!(change(&board, "fix-the-sync")["step"], to);
    }
    let refused = board.refusal("workflow.next", &path);
    assert_eq!(refused["code"], "workflow::next::finished", "{refused}");
    let refused = board.refusal("workflow.brief", &path);
    assert_eq!(refused["code"], "workflow::brief::finished", "{refused}");
}

#[test]
fn next_to_a_step_done_or_dropped_moves_there_and_to_an_unknown_step_is_refused_naming_the_steps() {
    let board = board();
    start(&board, &[]);
    let refused = board.refusal(
        "workflow.next",
        &["--change", "/changes/fix-the-sync", "--to", "ship"],
    );
    assert_eq!(refused["code"], "workflow::next::no_step", "{refused}");
    let message = refused["message"].as_str().unwrap();
    assert!(
        message.contains("plan, build, review, done or dropped"),
        "{message}"
    );
    assert_eq!(change(&board, "fix-the-sync")["step"], "plan");
    for to in ["review", "build", "dropped"] {
        let output = board.call(
            "workflow.next",
            &["--change", "/changes/fix-the-sync", "--to", to],
        );
        assert_eq!(output["step"], to);
    }
    start(&board, &["--name", "other"]);
    let output = board.call(
        "workflow.next",
        &["--change", "/changes/other", "--to", "done"],
    );
    assert_eq!(
        (&output["step"], &output["actor"]),
        (&json!("done"), &Value::Null)
    );
}

#[test]
fn next_stay_adds_a_note_at_the_current_step_by_the_session_and_leaves_the_step() {
    let board = board();
    start(&board, &[]);
    let arguments = [
        "--json",
        "call",
        "workflow.next",
        "--change",
        "/changes/fix-the-sync",
        "--stay",
        "--note",
        "Ana holds it.",
        "--link",
        "pr=https://example.com/pull/7",
    ];
    let output = board.run_inheriting(&arguments, "", &[SESSION]);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let record = change(&board, "fix-the-sync");
    assert_eq!(record["step"], "plan");
    assert_eq!(record["links"], json!({"pr": "https://example.com/pull/7"}));
    let note = &record["notes"][0];
    assert_eq!(
        (&note["step"], &note["by"], &note["text"]),
        (
            &json!("plan"),
            &json!({"session": SESSION.1}),
            &json!("Ana holds it.")
        )
    );
    // Claude Code outside the desktop app names its session by a bare id.
    let bare = [("CLAUDE_CODE_SESSION_ID", "84ccdcef-4c53")];
    let arguments = [&arguments[..6], &["--note", "Bo holds it."]].concat();
    let output = board.run_inheriting(&arguments, "", &bare);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let record = change(&board, "fix-the-sync");
    assert_eq!(
        (&record["notes"][1]["text"], &record["notes"][1]["by"]),
        (
            &json!("Bo holds it."),
            &json!({"session": "local_84ccdcef-4c53"})
        )
    );
    // Without a session the note names no one.
    board.call(
        "workflow.next",
        &["--change", "/changes/fix-the-sync", "--note", "Planned."],
    );
    let record = change(&board, "fix-the-sync");
    assert_eq!(record["step"], "build");
    assert_eq!(record["notes"][2]["step"], "plan");
    assert_eq!(record["notes"][2].get("by"), None);
    assert_eq!(
        board.checked("/changes/"),
        BTreeMap::from([("/changes/fix-the-sync".to_owned(), None)])
    );
}

#[test]
fn a_link_that_is_not_key_equals_value_is_refused_and_a_well_formed_one_admitted() {
    let board = board();
    start(&board, &[]);
    for link in ["no-equals", "Bad Key=x", "key="] {
        let refused = board.refusal(
            "workflow.next",
            &[
                "--change",
                "/changes/fix-the-sync",
                "--stay",
                "--link",
                link,
            ],
        );
        assert_eq!(
            refused["code"], "workflow::next::bad_link",
            "{link}: {refused}"
        );
    }
    board.call(
        "workflow.next",
        &[
            "--change",
            "/changes/fix-the-sync",
            "--stay",
            "--link",
            "repo=/repos/board",
        ],
    );
    assert_eq!(
        change(&board, "fix-the-sync")["links"],
        json!({"repo": "/repos/board"})
    );
}

#[test]
fn brief_on_a_step_the_workflow_lost_is_refused_naming_the_steps_and_next_to_recovers_it() {
    let board = board();
    start(&board, &[]);
    let lost = WORKFLOW.replace(r#""name": "plan""#, r#""name": "design""#);
    board.write("workflows/development.json", &lost);
    let path = ["--change", "/changes/fix-the-sync"];
    let refused = board.refusal("workflow.brief", &path);
    assert_eq!(refused["code"], "workflow::brief::no_step", "{refused}");
    let message = refused["message"].as_str().unwrap();
    assert!(message.contains("design, build, review"), "{message}");
    let refused = board.refusal("workflow.next", &path);
    assert_eq!(refused["code"], "workflow::next::no_step", "{refused}");
    board.call(
        "workflow.next",
        &["--change", "/changes/fix-the-sync", "--to", "design"],
    );
    let output = board.call("workflow.brief", &path);
    assert_eq!(output["step"], "design");
}

#[test]
fn a_change_that_is_not_there_is_refused_and_one_that_is_admitted() {
    let board = board();
    for target in ["workflow.brief", "workflow.next"] {
        let refused = board.refusal(target, &["--change", "/changes/gone"]);
        assert_eq!(
            refused["code"],
            format!("{}::no_change", target.replace('.', "::"))
        );
    }
    start(&board, &[]);
    board.call("workflow.brief", &["--change", "/changes/fix-the-sync"]);
}

#[test]
fn list_gives_open_changes_with_step_actor_and_holder_and_with_a_context_only_its_own() {
    let board = board();
    board
        .write("projects/a/tasks/under.md", &task("Under", ""))
        .write(
            "tasks/refers.md",
            &task("Refers", "refs: [\"/projects/a\"]\n"),
        )
        .write("tasks/done.md", &task("Done", ""));
    let begin = |task: &str| {
        board.call(
            "workflow.start",
            &["--task", task, "--workflow", "/workflows/development"],
        )
    };
    begin("/projects/a/tasks/under.md");
    begin("/tasks/refers.md");
    begin("/tasks/done.md");
    start(&board, &[]);
    board.call(
        "workflow.next",
        &["--change", "/changes/done", "--to", "done"],
    );
    board.call(
        "workflow.next",
        &[
            "--change",
            "/changes/under",
            "--stay",
            "--note",
            "Ana holds it.",
        ],
    );
    let output = board.call("workflow.list", &[]);
    assert_eq!(output["workflows"], Value::Null);
    let paths: Vec<&str> = (output["changes"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        ["/changes/fix-the-sync", "/changes/refers", "/changes/under"]
    );
    let under = &output["changes"][2];
    assert_eq!(
        (&under["title"], &under["step"], &under["actor"]),
        (&json!("Under"), &json!("plan"), &json!("owner"))
    );
    assert_eq!(under["holder"]["text"], "Ana holds it.");
    assert_eq!(output["changes"][0]["holder"], Value::Null);
    let output = board.call("workflow.list", &["--context", "/projects/a"]);
    let paths: Vec<&str> = (output["changes"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["/changes/refers", "/changes/under"]);
}

/// A workflow titled `title` that sets `execute` and applies to `applies_to`.
fn executing(title: &str, applies_to: &[&str]) -> String {
    json!({"$type": "workflow/workflow/v1", "title": title, "execute": true,
        "applies_to": applies_to,
        "steps": [{"name": "do", "actor": "agent", "brief": "Do it."}]})
    .to_string()
}

/// The paths and execute marks `workflow.list --workflows` gives with
/// `flags`.
fn workflows(board: &Fixture, flags: &[&str]) -> Vec<(String, bool)> {
    let mut arguments = vec!["--workflows"];
    arguments.extend(flags);
    let output = board.call("workflow.list", &arguments);
    assert_eq!(output["changes"], Value::Null);
    (output["workflows"].as_array().unwrap().iter())
        .map(|row| {
            (
                row["path"].as_str().unwrap().to_owned(),
                row["execute"].as_bool().unwrap(),
            )
        })
        .collect()
}

#[test]
fn list_workflows_for_a_context_marks_the_boards_own_then_a_mounted_boards_then_the_one_stored_under_it()
 {
    let context = "/boards/team/projects/x";
    let team_files = |team: bool, local: bool| {
        let mut files = Vec::new();
        if team {
            files.push(("workflows/team.json", executing("Team", &["/projects/x"])));
        }
        if local {
            files.push(("projects/x/workflows/local.json", executing("Local", &[])));
        }
        files
    };
    for (own, team, local, marked) in [
        (true, true, true, "/workflows/own"),
        (false, true, true, "/boards/team/workflows/team"),
        (
            false,
            false,
            true,
            "/boards/team/projects/x/workflows/local",
        ),
    ] {
        let board = board();
        if own {
            board.write("workflows/own.json", &executing("Own", &[context]));
        }
        let (repository, commit) = repository(&["workflow"], &team_files(team, local));
        mount(&board, "boards/team.json", &repository, commit);
        let listed = workflows(&board, &["--context", context]);
        let execute: Vec<&str> = (listed.iter())
            .filter(|(_, execute)| *execute)
            .map(|(path, _)| path.as_str())
            .collect();
        assert_eq!(execute, [marked], "{listed:?}");
        assert!(
            !listed
                .iter()
                .any(|(path, _)| path == "/workflows/development"),
            "{listed:?}"
        );
        assert_eq!(listed[0].0, marked, "{listed:?}");
    }
    let board = board();
    board.write("workflows/own.json", &executing("Own", &[context]));
    assert_eq!(
        workflows(&board, &[]),
        [
            ("/workflows/development".to_owned(), false),
            ("/workflows/own".to_owned(), true)
        ]
    );
}

/// A mounted board's `applies_to` names paths from the mounted board's
/// root, and never from a folder above or inside it.
#[test]
fn a_mounted_workflow_applies_below_its_own_mount_alone() {
    let board = board();
    let (repository, commit) = repository(
        &["workflow"],
        &[("workflows/team.json", executing("Team", &["/projects/x"]))],
    );
    mount(&board, "boards/team.json", &repository, commit);
    let listed = workflows(&board, &["--context", "/boards/team/projects/x"]);
    assert_eq!(listed, [("/boards/team/workflows/team".to_owned(), true)]);
    for elsewhere in [
        "/projects/x",
        "/boards/projects/x",
        "/boards/team/workflows/projects/x",
    ] {
        assert_eq!(workflows(&board, &["--context", elsewhere]), []);
    }
}

/// A link within a board to the path `to`.
fn link(to: &str) -> String {
    json!({"$type": "board/mount/v1", "path": to}).to_string()
}

/// The paths of the changes `workflow.list --context <context>` gives.
fn changes_of(board: &Fixture, context: &str) -> Vec<String> {
    let output = board.call("workflow.list", &["--context", context]);
    (output["changes"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap().to_owned())
        .collect()
}

/// The paths of the workflows `workflow.list --workflows --context
/// <context>` gives.
fn workflows_of(board: &Fixture, context: &str) -> Vec<String> {
    (workflows(board, &["--context", context]).into_iter())
        .map(|(path, _)| path)
        .collect()
}

/// A context and the target of a reference are the same when they lead to
/// the same place, whichever of them runs through a link.
#[test]
fn list_matches_a_context_and_a_target_that_lead_to_one_place_through_links_and_not_one_elsewhere()
{
    let board = board();
    board
        .write("projects/x/tasks/under.md", &task("Under", ""))
        .write("projects/x/notes.md", "# Notes\n")
        .write("projects/y/notes.md", "# Notes\n")
        .write("alias.json", &link("/projects/x"))
        .write("other.json", &link("/alias"))
        .write("note.json", &link("/projects/x/notes.md"))
        .write("workflows/real.json", &executing("Real", &["/projects/x"]))
        .write("workflows/linked.json", &executing("Linked", &["/alias"]))
        .write(
            "workflows/real-note.json",
            &executing("Note", &["/projects/x/notes.md"]),
        )
        .write("workflows/linked-note.json", &executing("Note", &["/note"]))
        .write(
            "projects/x/workflows/stored.json",
            &executing("Stored", &[]),
        );
    for (name, target) in [
        ("real", "/projects/x"),
        ("linked", "/alias"),
        ("below", "/alias/notes.md"),
        ("gone", "/alias/gone.md"),
        ("note", "/note"),
        ("elsewhere", "/projects/y/notes.md"),
    ] {
        board.write(
            &format!("tasks/{name}.md"),
            &task(name, &format!("refs: [{target:?}]\n")),
        );
    }
    for path in [
        "/alias/tasks/under.md",
        "/tasks/real.md",
        "/tasks/linked.md",
        "/tasks/below.md",
        "/tasks/gone.md",
        "/tasks/note.md",
        "/tasks/elsewhere.md",
    ] {
        board.call(
            "workflow.start",
            &["--task", path, "--workflow", "/workflows/development"],
        );
    }
    board.write(
        "changes/lost.json",
        &json!({"$type": "changes/change/v3", "title": "Lost",
            "workflow": "/workflows/development", "task": "/alias/tasks/lost.md",
            "step": "plan", "started": "2026-12-05T00:00:00Z"})
        .to_string(),
    );
    for context in ["/projects/x", "/alias", "/other", "/alias/"] {
        assert_eq!(
            changes_of(&board, context),
            [
                "/changes/below",
                "/changes/gone",
                "/changes/linked",
                "/changes/lost",
                "/changes/note",
                "/changes/real",
                "/changes/under"
            ],
            "{context}"
        );
        assert_eq!(
            workflows_of(&board, context),
            [
                "/projects/x/workflows/stored",
                "/workflows/linked",
                "/workflows/real"
            ],
            "{context}"
        );
    }
    for context in ["/projects/x/notes.md", "/alias/notes.md", "/note"] {
        assert_eq!(
            changes_of(&board, context),
            ["/changes/below", "/changes/note"],
            "{context}"
        );
        assert_eq!(
            workflows_of(&board, context),
            ["/workflows/linked-note", "/workflows/real-note"],
            "{context}"
        );
    }
    assert_eq!(changes_of(&board, "/projects/y"), ["/changes/elsewhere"]);
    for context in ["/workflows", "/projects/gone", "/alias/none"] {
        assert_eq!(changes_of(&board, context), Vec::<String>::new());
    }
    for context in ["/projects/y", "/projects/gone", "/alias/none"] {
        assert_eq!(workflows_of(&board, context), Vec::<String>::new());
    }
}

/// A link here that leads into a mounted board, and a link inside the
/// mounted board, whose path starts at that board's root, reach the mounted
/// board's project, its workflows and its changes.
#[test]
fn list_follows_links_into_and_inside_a_mounted_board_and_lists_nothing_for_its_other_project() {
    let board = board();
    let workflow = |title: &str, to: &str| executing(title, &[to]);
    let change = |title: &str, task: &str| {
        json!({"$type": "changes/change/v3", "title": title,
            "workflow": "/workflows/real", "task": task,
            "step": "do", "started": "2026-12-05T00:00:00Z"})
        .to_string()
    };
    let (repository, commit) = repository(
        &["tasks", "workflow"],
        &[
            ("projects/x/notes.md", "# X\n".to_owned()),
            ("projects/y/notes.md", "# Y\n".to_owned()),
            ("alias.json", link("/projects/x")),
            ("workflows/real.json", workflow("Real", "/projects/x")),
            ("workflows/linked.json", workflow("Linked", "/alias")),
            ("projects/x/workflows/stored.json", executing("Stored", &[])),
            ("tasks/real.md", task("Real", "refs: [\"/projects/x\"]\n")),
            ("tasks/linked.md", task("Linked", "refs: [\"/alias\"]\n")),
            ("changes/real.json", change("Real", "/tasks/real.md")),
            ("changes/linked.json", change("Linked", "/tasks/linked.md")),
        ],
    );
    mount(&board, "boards/team.json", &repository, commit);
    board
        .write("projects/x.json", &link("/boards/team/projects/x"))
        .write("projects/y.json", &link("/boards/team/projects/y"))
        .write("workflows/own.json", &executing("Own", &["/projects/x"]))
        .write("tasks/own.md", &task("Own", "refs: [\"/projects/x\"]\n"));
    board.call(
        "workflow.start",
        &["--task", "/tasks/own.md", "--workflow", "/workflows/own"],
    );
    for context in [
        "/projects/x",
        "/boards/team/projects/x",
        "/boards/team/alias",
    ] {
        let listed = workflows(&board, &["--context", context]);
        assert_eq!(
            listed,
            [
                ("/workflows/own".to_owned(), true),
                ("/boards/team/workflows/linked".to_owned(), false),
                ("/boards/team/workflows/real".to_owned(), false),
                ("/boards/team/projects/x/workflows/stored".to_owned(), false),
            ],
            "{context}"
        );
        assert_eq!(
            changes_of(&board, context),
            [
                "/boards/team/changes/linked",
                "/boards/team/changes/real",
                "/changes/own"
            ],
            "{context}"
        );
    }
    for context in ["/projects/y", "/boards/team/projects/y"] {
        assert_eq!(workflows_of(&board, context), Vec::<String>::new());
        assert_eq!(changes_of(&board, context), Vec::<String>::new());
    }
}

/// A board's copy of the plugin runs without external programs and still
/// resolves links in a context path via `board.locate`.
#[test]
fn a_boards_copy_of_the_plugin_lists_for_a_real_path() {
    let board = board();
    board
        .write("projects/x/notes.md", "# X\n")
        .write("workflows/real.json", &executing("Real", &["/projects/x"]));
    let copied = board.run(&["plugin", "copy", "--name", "workflow"]);
    assert_eq!(copied.code, 0, "{}", text(&copied.stderr));
    assert_eq!(workflows_of(&board, "/projects/x"), ["/workflows/real"]);
}

/// `workflow.list --context` resolves paths in-process via `board.locate`
/// even when no external `board` binary is available.
#[test]
fn list_resolves_a_context_in_process_without_running_board() {
    let mut board = board();
    board.runs_board = false;
    assert_eq!(changes_of(&board, "/projects/x"), Vec::<String>::new());
}

/// A context or a target in a mount Board cannot read is compared as it is
/// written, so the list still answers.
#[test]
fn list_compares_a_path_in_a_mount_board_cannot_read_as_written_and_lists_the_others() {
    let board = board();
    let (repository, _) = repository(&["workflow"], &[]);
    let gone = ObjectId::from_hex(&"1".repeat(40)).unwrap();
    mount(&board, "boards/team.json", &repository, gone);
    board
        .write("projects/x/notes.md", "# X\n")
        .write(
            "workflows/both.json",
            &executing("Both", &["/boards/team/projects/x", "/projects/x"]),
        )
        .write("workflows/here.json", &executing("Here", &["/projects/x"]));
    assert_eq!(
        workflows_of(&board, "/projects/x"),
        ["/workflows/both", "/workflows/here"]
    );
    assert_eq!(
        workflows_of(&board, "/boards/team/projects/x"),
        ["/workflows/both"]
    );
}

/// A mounted board names a record outside it through a foreign ref, which
/// reaches the context its target is at, also when the target runs through a
/// link.
#[test]
fn a_mounted_workflow_and_task_reach_a_context_outside_the_mount_through_a_foreign_ref() {
    for named in ["/projects/x.md", "/alias"] {
        reaches_through_a_foreign_ref(named);
    }
}

/// Checks that a foreign ref whose target is `named`, a path of this board
/// that leads to /projects/x.md, reaches that context and no other.
fn reaches_through_a_foreign_ref(named: &str) {
    const ID: &str = "05h8xgjwbwbkphmq0aqfj1kzy6";
    let board = board();
    board
        .write(
            ".board/board.json",
            &json!({
                "$type": "board/config/v1",
                "commit_on_put": false,
                "min_board": {"version": "0.0.0", "board_id": ID},
                "plugins": ["tasks", "workflow"],
            })
            .to_string(),
        )
        .write("projects/x.md", "# X\n")
        .write("alias.json", &link("/projects/x.md"))
        .write("projects/y.md", "# Y\n");
    let target: board_model::BoardUri = format!("board://~{ID}{named}").parse().unwrap();
    let stored = format!("/foreign/{}", board_model::slug(&target));
    let foreign = json!({
        "$type": "board/foreign/v1",
        "target": target,
        "blob": "0".repeat(40),
        "seen": "2026-12-01T09:00:00Z",
    });
    let (repository, commit) = repository(
        &["tasks", "workflow"],
        &[
            (&format!("{}.json", &stored[1..]), foreign.to_string()),
            ("workflows/team.json", executing("Team", &[&stored])),
            (
                "tasks/refers.md",
                task("Refers", &format!("refs: [{stored:?}]\n")),
            ),
        ],
    );
    mount(&board, "boards/team.json", &repository, commit);
    board.call(
        "workflow.start",
        &[
            "--task",
            "/boards/team/tasks/refers.md",
            "--workflow",
            "/workflows/development",
        ],
    );
    for (context, workflow, changes) in [
        ("/projects/x.md", vec!["/boards/team/workflows/team"], 1),
        ("/alias", vec!["/boards/team/workflows/team"], 1),
        ("/projects/y.md", vec![], 0),
    ] {
        let listed = workflows(&board, &["--context", context]);
        let paths: Vec<&str> = listed.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(paths, workflow, "{named} {context}");
        let output = board.call("workflow.list", &["--context", context]);
        assert_eq!(
            output["changes"].as_array().unwrap().len(),
            changes,
            "{output}"
        );
    }
}

/// A board that mounts another at /boards/team, each with its own workflow
/// at /workflows/development. The team's change /changes/team-change is at
/// the team's first step.
fn board_with_a_teams_change() -> (Fixture, Scenario) {
    let board = board();
    let workflow = json!({"$type": "workflow/workflow/v1", "title": "Team", "steps": [
        {"name": "plan", "actor": "/people/ana", "brief": "The team plans {task}."},
        {"name": "ship", "actor": "agent", "brief": "The team ships."},
    ]});
    let change = json!({"$type": "changes/change/v3", "title": "Team change",
        "workflow": "/workflows/development", "task": "/projects/x/tasks/t.md",
        "step": "plan", "started": "2026-12-05T00:00:00Z"});
    let (repository, commit) = repository(
        &["tasks", "workflow"],
        &[
            ("people/ana.md", "# Ana\n".to_owned()),
            ("projects/x/tasks/t.md", task("Team change", "")),
            ("workflows/development.json", workflow.to_string()),
            ("changes/team-change.json", change.to_string()),
        ],
    );
    mount(&board, "boards/team.json", &repository, commit);
    (board, repository)
}

/// A record names paths from the root of the board that holds it, so a
/// mounted change follows its own board's workflow and not the one at the
/// same path here, and a change here still follows the one here.
#[test]
fn brief_and_list_read_a_mounted_changes_workflow_task_and_actor_from_its_own_board() {
    let (board, _team) = board_with_a_teams_change();
    let path = "/boards/team/changes/team-change";
    let task = "/boards/team/projects/x/tasks/t.md";
    let output = board.call("workflow.brief", &["--change", path]);
    assert_eq!(output["actor"], "/boards/team/people/ana");
    let brief = output["brief"].as_str().unwrap();
    assert!(
        brief.contains(&format!("The team plans {task}.")),
        "{brief}"
    );
    assert!(brief.contains(&format!("Task: {task}, ")), "{brief}");

    start(&board, &[]);
    let own = board.call("workflow.brief", &["--change", "/changes/fix-the-sync"]);
    assert_eq!(own["actor"], "owner");

    let team = json!({"path": path, "title": "Team change",
        "workflow": "/boards/team/workflows/development", "task": task,
        "step": "plan", "actor": "/boards/team/people/ana", "holder": null});
    let output = board.call("workflow.list", &[]);
    assert_eq!(output["changes"][0], team);
    assert_eq!(output["changes"][1]["actor"], "owner");
    for (context, changes) in [
        ("/boards/team/projects/x", json!([team])),
        ("/projects/x", json!([])),
    ] {
        let output = board.call("workflow.list", &["--context", context]);
        assert_eq!(output["changes"], changes, "{context}");
    }
}

#[test]
fn next_moves_a_mounted_change_through_its_own_boards_steps_and_refuses_a_step_only_this_board_has()
{
    let (board, team) = board_with_a_teams_change();
    // A write through the mount needs the team's working tree to hold its
    // commit, and a git identity to commit as.
    let checked_out = std::process::Command::new("git")
        .args(["reset", "--quiet", "--hard"])
        .current_dir(team.identified().workdir())
        .status()
        .unwrap();
    assert!(checked_out.success());
    let path = "/boards/team/changes/team-change";
    let refused = board.refusal("workflow.next", &["--change", path, "--to", "build"]);
    assert_eq!(refused["code"], "workflow::next::no_step");
    let message = refused["message"].as_str().unwrap();
    assert!(
        message.contains("/boards/team/workflows/development has no step build; give plan, ship"),
        "{message}"
    );
    let moved = board.call("workflow.next", &["--change", path]);
    assert_eq!(
        moved,
        json!({"change": path, "from": "plan", "step": "ship", "actor": "agent"})
    );
    let written = &team.head().unwrap().files["changes/team-change.json"];
    let written: Value = serde_json::from_slice(written).unwrap();
    assert_eq!(written["step"], "ship");
    assert_eq!(written["workflow"], "/workflows/development");
}

/// The actor of a mounted workflow's step is a path from that board's root,
/// whichever board holds the change.
#[test]
fn a_change_here_that_follows_a_mounted_workflow_names_its_actor_by_the_path_here() {
    let (board, _team) = board_with_a_teams_change();
    let started = board.call(
        "workflow.start",
        &[
            "--task",
            "/tasks/fix-the-sync.md",
            "--workflow",
            "/boards/team/workflows/development",
        ],
    );
    assert_eq!(started["actor"], "/boards/team/people/ana");
    let path = "/changes/fix-the-sync";
    let brief = board.call("workflow.brief", &["--change", path]);
    assert_eq!(brief["actor"], "/boards/team/people/ana");
    let stayed = board.call("workflow.next", &["--change", path, "--stay"]);
    assert_eq!(stayed["actor"], "/boards/team/people/ana");
    let moved = board.call("workflow.next", &["--change", path]);
    assert_eq!(moved["actor"], "agent");
}

#[test]
fn list_names_a_record_its_schema_refuses_in_warnings_and_lists_the_others_and_one_that_dangles() {
    let board = board();
    start(&board, &[]);
    let change = |fields: Value| {
        record(
            json!({"$type": "changes/change/v3", "title": "C", "task": "/tasks/fix-the-sync.md",
                "workflow": "/workflows/development", "started": "2026-12-05T00:00:00Z"}),
            &fields,
        )
    };
    board
        .write("changes/no-step.json", &change(json!({})))
        .write(
            "changes/dangles.json",
            &change(json!({"step": "plan", "task": "/tasks/gone.md"})),
        )
        .write(
            "changes/on-broken.json",
            &change(json!({"step": "do", "workflow": "/workflows/broken"})),
        )
        .write(
            "workflows/broken.json",
            r#"{"$type": "workflow/workflow/v1", "steps": [{"actor": "agent"}]}"#,
        )
        .write("workflows/dangles.json", &executing("D", &["/gone"]));
    let listed = |output: &Value, kind: &str| -> Vec<String> {
        (output[kind].as_array().unwrap().iter())
            .map(|row| row["path"].as_str().unwrap().to_owned())
            .collect()
    };
    let output = board.call("workflow.list", &[]);
    assert_eq!(
        listed(&output, "changes"),
        [
            "/changes/dangles",
            "/changes/fix-the-sync",
            "/changes/on-broken"
        ]
    );
    assert_eq!(output["changes"][2]["actor"], Value::Null);
    assert_eq!(
        listed(&output, "warnings"),
        ["/changes/no-step", "/workflows/broken"]
    );
    for flags in [
        vec!["--workflows"],
        vec!["--workflows", "--context", "/workflows"],
    ] {
        let output = board.call("workflow.list", &flags);
        let mut paths = listed(&output, "workflows");
        paths.sort();
        assert_eq!(paths, ["/workflows/dangles", "/workflows/development"]);
        assert_eq!(listed(&output, "warnings"), ["/workflows/broken"]);
    }
    board.delete("changes/no-step.json");
    board.delete("changes/on-broken.json");
    board.delete("workflows/broken.json");
    assert_eq!(board.call("workflow.list", &[])["warnings"], json!([]));
}

/// For a context that is a mounted board, that board's own workflow comes
/// before one in a repository mounted inside it, which is marked once the
/// board has none.
#[test]
fn a_mounted_boards_own_workflow_is_marked_before_one_in_a_repository_mounted_inside_it() {
    for (own, marked) in [
        (true, "/boards/team/workflows/dev"),
        (false, "/boards/team/repos/app/workflows/app"),
    ] {
        let board = board();
        let (app, at) = repository(
            &["workflow"],
            &[("workflows/app.json", executing("App", &[]))],
        );
        let mut files = vec![("repos/app.json", mount_of(&app.path(), at))];
        if own {
            files.push(("workflows/dev.json", executing("Dev", &[])));
        }
        let (team, commit) = repository(&["workflow"], &files);
        mount(&board, "boards/team.json", &team, commit);
        let listed = workflows(&board, &["--context", "/boards/team"]);
        assert_eq!(listed[0], (marked.to_owned(), true), "{listed:?}");
        assert_eq!(listed.len(), if own { 2 } else { 1 }, "{listed:?}");
    }
}

#[test]
fn a_board_listing_the_former_names_changes_and_github_reaches_the_workflow_plugin() {
    let board = Fixture::enabling(&[]);
    board
        .write(
            ".board/board.json",
            r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["changes", "github", "tasks"]}"#,
        )
        .write("workflows/development.json", WORKFLOW)
        .write("tasks/fix-the-sync.md", &task("Fix the sync", ""));
    for (path, schema) in shipped("workflow").into_iter().chain(shipped("tasks")) {
        board.write(&path, &schema);
    }
    let output = start(&board, &[]);
    assert_eq!(output["change"], "/changes/fix-the-sync");
    let output = board.call("changes.list", &[]);
    assert_eq!(output["changes"][0]["path"], "/changes/fix-the-sync");
}

#[test]
fn a_github_capability_that_no_longer_exists_is_refused_saying_it_was_removed_and_what_replaces_it()
{
    let board = Fixture::enabling(&[]);
    board.write(
        ".board/board.json",
        r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["changes", "github"]}"#,
    );
    for (path, schema) in shipped("workflow") {
        board.write(&path, &schema);
    }
    let removed = board.refusal("github.push", &[]);
    assert_eq!(removed["code"], "board::plugin::no_capability", "{removed}");
    assert_eq!(
        removed["message"],
        "github.push was removed in release 0.2.0; plugin workflow has no capability push",
        "{removed}"
    );
    assert!(
        removed["recovery"]["text"]
            .as_str()
            .unwrap()
            .contains("git push"),
        "{removed}"
    );
    let pr = board.refusal("github.pr-create", &[]);
    assert!(
        pr["recovery"]["text"]
            .as_str()
            .unwrap()
            .contains("gh pr create"),
        "{pr}"
    );
    let dropped = board.refusal("changes.drop", &[]);
    assert!(
        dropped["recovery"]["text"]
            .as_str()
            .unwrap()
            .contains("board workflow next --change <change> --to dropped"),
        "{dropped}"
    );
    // The plugin offers approve again, so changes.approve runs it.
    let approve = board.refusal("changes.approve", &[]);
    assert_eq!(approve["code"], "board::plugin::bad_input", "{approve}");
    let never_had = board.refusal("workflow.push", &[]);
    assert_eq!(
        never_had["code"], "board::plugin::no_capability",
        "{never_had}"
    );
    assert!(
        !never_had["message"].as_str().unwrap().contains("removed"),
        "{never_had}"
    );
}

#[test]
fn every_capability_the_workflow_manifest_lists_as_removed_is_refused_saying_it_was_removed() {
    let board = Fixture::enabling(&[]);
    board.write(
        ".board/board.json",
        r#"{"$type": "board/config/v1", "commit_on_put": false, "plugins": ["changes", "github"]}"#,
    );
    for (path, schema) in shipped("workflow") {
        board.write(&path, &schema);
    }
    let manifest = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plugins/workflow/plugin.json"
    );
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(manifest).unwrap()).unwrap();
    let removed = manifest["removed"].as_array().unwrap();
    assert!(!removed.is_empty(), "{manifest}");
    for gone in removed {
        let former = gone["former"].as_str().unwrap();
        for capability in gone["capabilities"].as_array().unwrap() {
            let called = format!("{former}.{}", capability.as_str().unwrap());
            let refused = board.refusal(&called, &[]);
            assert!(
                refused["message"]
                    .as_str()
                    .is_some_and(|message| message.starts_with(&format!("{called} was removed"))),
                "{called}: {refused}"
            );
        }
    }
}

/// The SHA-256 of each active schema file Board ships for the workflow and
/// rules plugins so unintended schema drift is caught by tests while
/// existing records continue to validate.
const SHIPPED_BEFORE: [(&str, &str, &str); 20] = [
    (
        "workflow",
        "changes/amendment/v1",
        "8ee9bc5f79329fc50c3b6ed884a69f834b8c53a5b612be7baf55abd2a8bb1c3e",
    ),
    (
        "workflow",
        "changes/attempt/v1",
        "2603c28af4a25331480c260cfb41ba664e675c91a940b04a6c766bc24bf20790",
    ),
    (
        "workflow",
        "changes/change/v2",
        "2699b281c668cf51572064cf828727c7b16fe643b7b39c126781fbcc4cf4116f",
    ),
    (
        "workflow",
        "changes/conformance/v1",
        "7c471c8ba70fa5943ba2a840d168ed07316fcaa9ab1701c96409310b8b620f62",
    ),
    (
        "workflow",
        "changes/fix/v1",
        "a285f9b8b27bb8f3d5d7df222ec2a1657737d47ff7210e43a406e9dd4ab7c78a",
    ),
    (
        "workflow",
        "changes/flow/v1",
        "6e9e1584ca7422eebcf59def280b77a11ccd3aeda153ffeee02ccdfb8d37d6bb",
    ),
    (
        "workflow",
        "changes/lifecycle/v1",
        "86c6530a207bae97bd5bcc73ab55ecc6f157133178d6011e063db821e2bb0ebe",
    ),
    (
        "workflow",
        "changes/plan/v1",
        "620cd749d5cd01077d16452012cac229c0fdddd461e55cd51aa38612862c5242",
    ),
    (
        "workflow",
        "changes/prototype/v1",
        "92cc0b4297db18ac6af2b272f006a2ea15126e1fec0b2f5af48cd7f5d6393a6e",
    ),
    (
        "workflow",
        "changes/reopen/v1",
        "737e95f9fc7324cda057f3ef0e6e747833bbb80db7df2e096fa0e48e0687c578",
    ),
    (
        "workflow",
        "changes/settings/v1",
        "e20d774cf478e65ffc429aca2010351affd90e4a7ffedf2b9167bfc93fffae53",
    ),
    (
        "workflow",
        "changes/stop/v1",
        "ece43d5aa57e5e9b569a7805d296d7a82739d7b67f32f41ce822f70a83fd8153",
    ),
    (
        "workflow",
        "changes/understanding/v1",
        "9913e5bdfa3d5c419181baeecd9c9952e707fe99c6cf91e280dddbd175984b36",
    ),
    (
        "workflow",
        "github/issue/v2",
        "c8bbfed1b15cc16e6eb8aa2c3bd1011eb7addd4f4cbbad89ebc777f269693636",
    ),
    (
        "workflow",
        "github/pull/v2",
        "9cfe4bb6c39e40387fb1b35fdc2c51abf47a13ccbefa3fd01bf29e9d975b8921",
    ),
    (
        "rules",
        "rules/group/v1",
        "a89197e04a3a456f2593f413a05b302e4cedc261b0c7326a02a86d513a51e095",
    ),
    (
        "rules",
        "rules/report/v3",
        "48956f78d5285e649efd1c316dffe5b777d1b166a30ed23bd4f3ab1f033de70f",
    ),
    (
        "rules",
        "rules/rule/v1",
        "10234d4c0611be14ad28210ff44c35dd0ec9cf795a107ddd5572000ae474c8c3",
    ),
    (
        "rules",
        "rules/rule/v2",
        "a08c9379e31a1a4f33eed8c0ed8537383ea985a39724c5f0427b78b954f9a715",
    ),
    (
        "rules",
        "rules/source/v1",
        "ceede01b311165ec78ed74187f8c94b323bb9dfd78fe42cf9dca48d2b31e298a",
    ),
];

#[test]
fn every_schema_board_shipped_before_ships_byte_for_byte_unchanged() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    for (plugin, record_type, digest) in SHIPPED_BEFORE {
        let file = root.join(format!("{plugin}/types/{record_type}.schema.json"));
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(
            board_model::Digest::of(&bytes).hex(),
            digest,
            "{} changed",
            file.display()
        );
        let shipped = shipped(plugin);
        assert!(
            (shipped.iter())
                .any(|(path, _)| path == &format!(".board/types/{record_type}.schema.json")),
            "{plugin} does not ship {record_type}"
        );
    }
}

/// A workflow whose first step's brief names a command with a link value.
const COMMANDING: &str = r#"{"$type": "workflow/workflow/v1", "title": "Commanding", "steps": [
    {"name": "build", "actor": "agent", "brief": "Run `board put {change}/plan.md --repo={repo}` for {task}."}
]}"#;

/// Each value a brief puts in a command, a link's here, reaches `board` as
/// one word in sh, bash, zsh and fish, and a quoted part joins the path after
/// it into one word.
#[cfg(unix)]
#[test]
fn a_brief_puts_each_link_value_into_its_command_as_one_word() {
    use crate::built_in_common::shells::{PLAIN, VALUES, assert_one_word, commands};
    let brief = |value: &str| {
        let board = board();
        board.write("workflows/commanding.json", COMMANDING);
        board.call(
            "workflow.start",
            &[
                "--task",
                "/tasks/fix-the-sync.md",
                "--workflow",
                "/workflows/commanding",
                "--link",
                &format!("repo={value}"),
            ],
        );
        let output = board.call("workflow.brief", &["--change", "/changes/fix-the-sync"]);
        output["brief"].as_str().unwrap().to_owned()
    };
    let twin = brief(PLAIN);
    let twin = commands(&twin)[0];
    assert_eq!(
        twin,
        "board put /changes/fix-the-sync/plan.md --repo=plainvalue"
    );
    // A value that starts with `-` leaves its placeholder instead; see
    // a_brief_leaves_a_link_value_that_starts_with_a_dash_as_its_placeholder.
    for value in VALUES.iter().filter(|value| !value.starts_with('-')) {
        let text = brief(value);
        assert_one_word(commands(&text)[0], twin, value);
    }
}

/// A link value with a format character, or with a backtick that would end
/// the code span around the command, leaves its placeholder in the brief,
/// and the Links list beside it names the value.
#[test]
fn a_brief_leaves_a_link_value_that_cannot_be_one_word_as_its_placeholder() {
    for value in ["a\u{202e}b", "a`b"] {
        let board = board();
        board.write("workflows/commanding.json", COMMANDING);
        board.call(
            "workflow.start",
            &[
                "--task",
                "/tasks/fix-the-sync.md",
                "--workflow",
                "/workflows/commanding",
                "--link",
                &format!("repo={value}"),
            ],
        );
        let output = board.call("workflow.brief", &["--change", "/changes/fix-the-sync"]);
        let text = output["brief"].as_str().unwrap();
        assert!(
            text.contains("`board put /changes/fix-the-sync/plan.md --repo=<repo>`"),
            "{value:?}: {text}"
        );
        assert!(
            text.contains(&format!("- repo: {value}")),
            "{value:?}: {text}"
        );
        assert!(text.contains(&left_out("repo")), "{value:?}: {text}");
    }
}

/// The sentence a brief adds when it leaves the placeholder `<key>` in its
/// commands.
fn left_out(key: &str) -> String {
    format!(
        "\n\nThe value of <{key}> was left out of the commands above and must not be put in by hand.\n"
    )
}

/// A workflow whose brief names two link placeholders in one command.
const NAMING: &str = r#"{"$type": "workflow/workflow/v1", "title": "Naming", "steps": [
    {"name": "build", "actor": "agent", "brief": "Run `board put {change}/plan.md --repo={repo} --zz={zz}`."}
]}"#;

/// A brief fills its placeholders in one pass, so a link value that names
/// another placeholder stays as written, and the value of that other link
/// still reaches `board` as one word in sh, bash, zsh and fish.
#[cfg(unix)]
#[test]
fn a_brief_fills_no_placeholder_inside_a_value_it_has_put_in() {
    use crate::built_in_common::shells::{PLAIN, VALUES, assert_one_word, commands};
    let brief = |value: &str| {
        let board = board();
        board.write("workflows/naming.json", NAMING);
        board.call(
            "workflow.start",
            &[
                "--task",
                "/tasks/fix-the-sync.md",
                "--workflow",
                "/workflows/naming",
                "--link",
                "repo={zz}",
                "--link",
                &format!("zz={value}"),
            ],
        );
        let output = board.call("workflow.brief", &["--change", "/changes/fix-the-sync"]);
        output["brief"].as_str().unwrap().to_owned()
    };
    let twin = brief(PLAIN);
    let twin = commands(&twin)[0];
    assert_eq!(
        twin,
        "board put /changes/fix-the-sync/plan.md --repo='{zz}' --zz=plainvalue"
    );
    // A value that starts with `-` leaves its placeholder instead; see
    // a_brief_leaves_a_link_value_that_starts_with_a_dash_as_its_placeholder.
    for value in VALUES.iter().filter(|value| !value.starts_with('-')) {
        let text = brief(value);
        assert_one_word(commands(&text)[0], twin, value);
    }
}

/// A workflow whose brief puts a link value where a command takes an
/// operand.
const OPERAND: &str = r#"{"$type": "workflow/workflow/v1", "title": "Operand", "steps": [
    {"name": "read", "actor": "agent", "brief": "Run `board get {target} --json`."}
]}"#;

/// The brief of a change made from [`OPERAND`] with the link
/// `target=<value>`.
fn operand_brief(value: &str) -> String {
    let board = board();
    board.write("workflows/operand.json", OPERAND);
    board.call(
        "workflow.start",
        &[
            "--task",
            "/tasks/fix-the-sync.md",
            "--workflow",
            "/workflows/operand",
            "--link",
            &format!("target={value}"),
        ],
    );
    let output = board.call("workflow.brief", &["--change", "/changes/fix-the-sync"]);
    output["brief"].as_str().unwrap().to_owned()
}

/// A link value that starts with `-` leaves its placeholder in the brief's
/// command, so no shell hands it to the program as an option, and the Links
/// list names the value. A value without a leading `-` still fills it.
#[cfg(unix)]
#[test]
fn a_brief_leaves_a_link_value_that_starts_with_a_dash_as_its_placeholder() {
    use crate::built_in_common::shells::{commands, read_back};
    let twin = operand_brief("/tasks/a");
    assert_eq!(commands(&twin)[0], "board get /tasks/a --json");
    assert!(!twin.contains("was left out"), "{twin}");
    for (shell, reading) in read_back(commands(&twin)[0]) {
        let runs = reading.unwrap_or_else(|fault| panic!("{shell}: {fault}"));
        assert_eq!(runs, [["get", "/tasks/a", "--json"]], "{shell}");
    }
    for value in ["-x", "--all", "-"] {
        let text = operand_brief(value);
        let command = commands(&text)[0];
        assert_eq!(command, "board get <target> --json", "{value}: {text}");
        assert!(text.contains(&format!("\n- target: {value}\n")), "{text}");
        assert!(text.contains(&left_out("target")), "{text}");
        for (shell, reading) in read_back(command) {
            let Ok(runs) = reading else { continue };
            assert!(
                runs.iter().flatten().all(|word| word != value),
                "{shell} handed {value} to board: {runs:?}"
            );
        }
    }
}

#[test]
fn skill_only_workflow_starts_without_workflow_flag_and_renders_skill_in_brief() {
    let board = Fixture::enabling(&["tasks", "workflow"]);
    board
        .write(
            "skills/work/SKILL.md",
            "# Work Skill\n\nImplement {task} in {change} at step {step}.\n",
        )
        .write(
            "workflows/default.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Default Work", "skill": "/skills/work/SKILL.md", "default": true}"#,
        )
        .write("tasks/ship-it.md", &task("Ship it", ""));

    assert_eq!(
        board.checked("/workflows/"),
        BTreeMap::from([("/workflows/default".to_owned(), None)])
    );

    let resolved = board.call("workflow.resolve", &["--for", "/tasks/ship-it.md"]);
    assert_eq!(resolved["workflow"], "/workflows/default");
    assert_eq!(resolved["source_layer"], "default");
    assert_eq!(resolved["overridden"], Value::Null);
    assert_eq!(
        resolved["steps"],
        json!([{
            "name": "run",
            "actor": "agent",
            "skill": "/skills/work/SKILL.md",
            "has_brief": false,
        }])
    );

    let started = board.call("workflow.start", &["--task", "/tasks/ship-it.md"]);
    assert_eq!(
        started,
        json!({"change": "/changes/ship-it", "step": "run", "actor": "agent"})
    );
    let brief = board.call("workflow.brief", &["--change", "/changes/ship-it"]);
    let text = brief["brief"].as_str().unwrap();
    assert!(text.contains("Skill: /skills/work/SKILL.md"), "{text}");
    assert!(
        text.contains("Implement /tasks/ship-it.md in /changes/ship-it at step run."),
        "{text}"
    );

    // Missing skill file refuses cleanly with workflow::brief::no_skill.
    board
        .write(
            "workflows/broken.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Broken", "skill": "/skills/missing/SKILL.md"}"#,
        )
        .write("tasks/other.md", &task("Other", ""));
    board.call(
        "workflow.start",
        &[
            "--task",
            "/tasks/other.md",
            "--workflow",
            "/workflows/broken",
        ],
    );
    let refused = board.refusal("workflow.brief", &["--change", "/changes/other"]);
    assert_eq!(refused["code"], "workflow::brief::no_skill", "{refused}");
}

#[test]
fn workflow_resolve_and_start_follow_three_layer_overlay_precedence() {
    let board = Fixture::enabling(&["tasks", "workflow"]);
    // Refuse when nothing matches.
    board.write("tasks/alone.md", &task("Alone", ""));
    let none = board.refusal("workflow.resolve", &["--for", "/tasks/alone.md"]);
    assert_eq!(none["code"], "workflow::resolve::none", "{none}");

    let (repo, commit) = super::repository(
        &["workflow"],
        &[
            (
                "skills/repo/SKILL.md",
                "# Repo Skill\nRun repo build for {task}.\n".to_owned(),
            ),
            (
                "workflows/repo-wf.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Repo Default", "skill": "/skills/repo/SKILL.md", "default": true}"#
                    .to_owned(),
            ),
        ],
    );
    mount(&board, "repos/foo.json", &repo, commit);
    board
        .write(
            "tasks/foo-task.md",
            &task("Fix foo", "context: \"/repos/foo\"\n"),
        )
        .write("skills/personal/SKILL.md", "# Personal Skill\n")
        .write("skills/overlay/SKILL.md", "# Overlay Skill\n");

    // Layer 3: mounted repo default workflow matches mount and task referencing it.
    let layer3 = board.call("workflow.resolve", &["--for", "/repos/foo"]);
    assert_eq!(layer3["workflow"], "/repos/foo/workflows/repo-wf");
    assert_eq!(layer3["source_layer"], "repo");
    assert_eq!(layer3["overridden"], Value::Null);
    let task_layer3 = board.call("workflow.resolve", &["--for", "/tasks/foo-task.md"]);
    assert_eq!(task_layer3["workflow"], "/repos/foo/workflows/repo-wf");
    assert_eq!(task_layer3["source_layer"], "repo");

    // Layer 2: personal workflow with applies_to beats repo workflow.
    board.write(
        "workflows/personal-foo.json",
        r#"{"$type": "workflow/workflow/v1", "title": "Personal Foo", "applies_to": ["/repos/foo"], "skill": "/skills/personal/SKILL.md"}"#,
    );
    let layer2 = board.call("workflow.resolve", &["--for", "/repos/foo"]);
    assert_eq!(layer2["workflow"], "/workflows/personal-foo");
    assert_eq!(layer2["source_layer"], "personal");
    assert_eq!(layer2["overridden"], Value::Null);

    // Layer 1: personal-overlay with `overrides` (inheriting scope!) beats personal & repo.
    board.write(
        "workflows/overlay-foo.json",
        r#"{"$type": "workflow/workflow/v1", "title": "Overlay Foo", "overrides": "/repos/foo/workflows/repo-wf", "skill": "/skills/overlay/SKILL.md"}"#,
    );
    let layer1 = board.call("workflow.resolve", &["--for", "/repos/foo"]);
    assert_eq!(layer1["workflow"], "/workflows/overlay-foo");
    assert_eq!(layer1["source_layer"], "personal-overlay");
    assert_eq!(layer1["overridden"], "/repos/foo/workflows/repo-wf");

    // `workflow start --task` without `--workflow` auto-resolves to the personal overlay.
    let started = board.call("workflow.start", &["--task", "/tasks/foo-task.md"]);
    assert_eq!(started["change"], "/changes/fix-foo");
    assert_eq!(
        change(&board, "fix-foo")["workflow"],
        "/workflows/overlay-foo"
    );
    let brief = board.call("workflow.brief", &["--change", "/changes/fix-foo"]);
    assert!(
        brief["brief"]
            .as_str()
            .unwrap()
            .contains("Skill: /skills/overlay/SKILL.md"),
        "{brief}"
    );
}

#[test]
fn workflow_specifying_both_top_level_skill_and_steps_is_rejected() {
    let board = Fixture::enabling(&["workflow"]);
    board
        .write("skills/work/SKILL.md", "# Work Skill\n")
        .write(
            "workflows/both.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Both", "skill": "/skills/work/SKILL.md", "steps": [{"name": "build", "actor": "agent", "brief": "Do it."}]}"#,
        )
        .write(
            "workflows/step-both.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Step Both", "steps": [{"name": "build", "actor": "agent", "skill": "/skills/work/SKILL.md", "brief": "Extra brief."}]}"#,
        );

    let checked = board.checked("/workflows/");
    assert_eq!(
        checked.get("/workflows/both").and_then(Option::as_deref),
        Some("board::record::invalid"),
        "{checked:?}"
    );
    assert_eq!(
        checked.get("/workflows/step-both"),
        Some(&None),
        "{checked:?}"
    );
}

#[test]
fn workflow_resolve_handles_non_record_mount_paths_strict_tiers_and_scoped_overlays() {
    let board = Fixture::enabling(&["tasks", "workflow"]);
    let (bar_repo, bar_commit) = super::repository(
        &["tasks", "workflow"],
        &[
            ("skills/bar/SKILL.md", "# Bar Skill\n".to_owned()),
            (
                "workflows/bar-wf.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Bar Default", "skill": "/skills/bar/SKILL.md", "default": true}"#
                    .to_owned(),
            ),
            ("tasks/dep.md", task("Bar Dep", "")),
        ],
    );
    let (foo_repo, foo_commit) = super::repository(
        &["tasks", "workflow"],
        &[
            ("bar/readme.md", "# Bar area\n".to_owned()),
            ("docs/guide.md", "# Guide\n".to_owned()),
            ("skills/foo/SKILL.md", "# Foo Skill\n".to_owned()),
            ("skills/docs/SKILL.md", "# Foo Docs Skill\n".to_owned()),
            (
                "workflows/a-bar-wf.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Foo Bar Area", "applies_to": ["/bar"], "skill": "/skills/foo/SKILL.md"}"#
                    .to_owned(),
            ),
            (
                "workflows/default-wf.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Foo Default", "skill": "/skills/foo/SKILL.md", "default": true}"#
                    .to_owned(),
            ),
            (
                "workflows/docs-wf.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Foo Docs", "applies_to": ["/docs"], "skill": "/skills/docs/SKILL.md"}"#
                    .to_owned(),
            ),
            ("tasks/work.md", task("Foo Work", "refs: [\"/bar\"]\n")),
        ],
    );
    mount(&board, "repos/bar.json", &bar_repo, bar_commit);
    mount(&board, "repos/foo.json", &foo_repo, foo_commit);
    board
        .write("skills/personal/SKILL.md", "# Personal\n")
        .write("skills/overlay-default/SKILL.md", "# Overlay Default\n")
        .write("skills/overlay-docs/SKILL.md", "# Overlay Docs\n")
        .write(
            "tasks/ctx-task.md",
            &task(
                "Context Task",
                "context: [\"/repos/foo\"]\nafter: [\"/repos/bar/tasks/dep.md\"]\nrefs: [\"/repos/bar\"]\n",
            ),
        )
        .write(
            "tasks/after-only.md",
            &task("After Only", "after: [\"/repos/bar/tasks/dep.md\"]\n"),
        );

    // f2b: task inside /repos/foo with outgoing ref to earlier-sorting /bar area still resolves /repos/foo's default-wf, not a-bar-wf.
    let foo_task = board.call("workflow.resolve", &["--for", "/repos/foo/tasks/work.md"]);
    assert_eq!(foo_task["workflow"], "/repos/foo/workflows/default-wf");
    assert_eq!(foo_task["source_layer"], "repo");

    // f2b: root task with explicit `context: ["/repos/foo"]` and `after`/`refs` to earlier-sorting /repos/bar resolves /repos/foo.
    let ctx_task = board.call("workflow.resolve", &["--for", "/tasks/ctx-task.md"]);
    assert_eq!(ctx_task["workflow"], "/repos/foo/workflows/default-wf");
    assert_eq!(ctx_task["source_layer"], "repo");

    // f2b: outgoing `after` dependency alone never hijacks resolution.
    let after_only = board.refusal("workflow.resolve", &["--for", "/tasks/after-only.md"]);
    assert_eq!(
        after_only["code"], "workflow::resolve::none",
        "{after_only}"
    );

    // f2a: non-record folder & file under mount pick Layer 2 personal `applies_to: ["/repos/foo"]` over Layer 3 repo `default: true`.
    board.write(
        "workflows/personal-foo.json",
        r#"{"$type": "workflow/workflow/v1", "title": "Personal Foo", "applies_to": ["/repos/foo"], "skill": "/skills/personal/SKILL.md"}"#,
    );
    for path in ["/repos/foo/docs", "/repos/foo/docs/guide.md"] {
        let resolved = board.call("workflow.resolve", &["--for", path]);
        assert_eq!(resolved["workflow"], "/workflows/personal-foo", "{path}");
        assert_eq!(resolved["source_layer"], "personal", "{path}");
    }

    // f3: scoped overlay (`z-docs-overlay`) beats earlier-sorting default overlay (`a-default-overlay`).
    board
        .write(
            "workflows/a-default-overlay.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Default Overlay", "overrides": "/repos/foo/workflows/default-wf", "skill": "/skills/overlay-default/SKILL.md"}"#,
        )
        .write(
            "workflows/z-docs-overlay.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Docs Overlay", "overrides": "/repos/foo/workflows/docs-wf", "skill": "/skills/overlay-docs/SKILL.md"}"#,
        );
    let scoped = board.call("workflow.resolve", &["--for", "/repos/foo/docs"]);
    assert_eq!(scoped["workflow"], "/workflows/z-docs-overlay");
    assert_eq!(scoped["source_layer"], "personal-overlay");
    assert_eq!(scoped["overridden"], "/repos/foo/workflows/docs-wf");

    let fallback = board.call("workflow.resolve", &["--for", "/repos/foo"]);
    assert_eq!(fallback["workflow"], "/workflows/a-default-overlay");
    assert_eq!(fallback["source_layer"], "personal-overlay");
    assert_eq!(fallback["overridden"], "/repos/foo/workflows/default-wf");
}

#[test]
fn workflow_resolve_ignores_eval_fixtures_and_prefers_workflows_dir() {
    let board = Fixture::enabling(&["tasks", "workflow"]);
    let (repo, repo_commit) = super::repository(
        &["tasks", "workflow"],
        &[
            ("skills/eval/SKILL.md", "# Mounted Eval\n".to_owned()),
            ("skills/real/SKILL.md", "# Mounted Real\n".to_owned()),
            (
                "evals/trial/evidence/old.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Mounted Eval Fixture", "applies_to": ["/"], "skill": "/skills/eval/SKILL.md"}"#
                    .to_owned(),
            ),
            (
                "custom/a-stray.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Mounted Stray", "default": true, "skill": "/skills/eval/SKILL.md"}"#
                    .to_owned(),
            ),
            (
                "workflows/repo-default.json",
                r#"{"$type": "workflow/workflow/v1", "title": "Repo Default", "default": true, "skill": "/skills/real/SKILL.md"}"#
                    .to_owned(),
            ),
        ],
    );
    mount(&board, "repos/foo.json", &repo, repo_commit);
    board
        .write("skills/real/SKILL.md", "# Real\n")
        .write("skills/eval/SKILL.md", "# Eval\n")
        .write(
            "evals/my-eval/evidence/default.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Eval Default Fixture", "default": true, "skill": "/skills/eval/SKILL.md"}"#,
        )
        .write(
            "evals/my-eval/evidence/scoped.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Eval Scoped Fixture", "applies_to": ["/repos/foo"], "skill": "/skills/eval/SKILL.md"}"#,
        )
        .write(
            "custom/a-stray.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Stray", "default": true, "skill": "/skills/eval/SKILL.md"}"#,
        )
        .write(
            "workflows/change.json",
            r#"{"$type": "workflow/workflow/v1", "title": "Change", "default": true, "skill": "/skills/real/SKILL.md"}"#,
        )
        .write("tasks/work.md", &task("Work", ""));

    // Personal default: eval default fixture under /evals/ is ignored and
    // canonical /workflows/change beats earlier-sorting /custom/a-stray.
    let resolved = board.call("workflow.resolve", &["--for", "/tasks/work.md"]);
    assert_eq!(resolved["workflow"], "/workflows/change");
    assert_eq!(resolved["source_layer"], "default");

    // Mounted repo: both personal /evals/.../scoped.json (applies_to /repos/foo)
    // and mounted /repos/foo/evals/.../old.json (applies_to /) are ignored, and
    // canonical /repos/foo/workflows/repo-default beats mounted /custom/a-stray.
    let mounted = board.call("workflow.resolve", &["--for", "/repos/foo"]);
    assert_eq!(mounted["workflow"], "/repos/foo/workflows/repo-default");
    assert_eq!(mounted["source_layer"], "repo");
}
