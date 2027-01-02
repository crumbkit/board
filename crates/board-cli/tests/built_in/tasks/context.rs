//! The records a task belongs to: what `add` stores for a context inside
//! the task's repo and for one outside it, and which tasks `available
//! --context` keeps.

use super::*;

/// The board committing puts, with the projects plugin, a personal notes
/// repo, and the projects garden, its part beds, and kitchen: the notes
/// repo's clone.
fn projects() -> (Tasks, PathBuf) {
    let tasks = Tasks::new();
    let enabled = tasks.run(&["plugin", "enable", "projects"], 0, None, "");
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    let project = |title: &str, parent: &str| {
        format!("---\n$type: projects/project/v1\ntitle: {title}\nstatus: active\n{parent}---\n")
    };
    tasks.write("projects/garden.md", &project("Garden", ""));
    let beds = project("Beds", "parent: /projects/garden.md\n");
    tasks.write("projects/beds.md", &beds);
    tasks.write("projects/kitchen.md", &project("Kitchen", ""));
    tasks.configure(true);
    let personal = json!({"covers": [], "personal": true});
    let clone = tasks.notes_repo("personal", Some(personal), &[]);
    git(tasks.board.workdir(), &["add", "."]);
    git(tasks.board.workdir(), &["commit", "-qm", "fixture"]);
    (tasks, clone)
}

/// The files of `clone`'s `foreign/` folder.
fn foreign(clone: &Path) -> Vec<String> {
    let listed = git(clone, &["ls-tree", "-r", "--name-only", "HEAD", "foreign"]);
    listed.lines().map(str::to_owned).collect()
}

/// `add --repo / <flags>` in the board's own tree.
fn own(tasks: &Tasks, title: &str, context: &str) -> Value {
    let flags = [
        "--title",
        title,
        "--repo",
        "/",
        "--reason",
        "a test",
        "--context",
        context,
    ];
    tasks.call("add", &flags).unwrap()
}

#[test]
fn add_without_a_context_is_refused_before_it_routes_and_its_twin_is_written() {
    let tasks = Tasks::new();
    let outside = tasks.outside.path();
    // A repo that does not exist is refused too, once there is a context.
    let given = |context: Value| {
        let mut input = json!({"title": "Water", "repo": "/repos/elsewhere"});
        if !context.is_null() {
            input["context"] = context;
        }
        (tasks.call_with("add", &[], 0, outside, &input.to_string())).unwrap_err()
    };
    let refused = given(Value::Null);
    assert_eq!(refused["code"], "tasks::add::no_context", "{refused}");
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("--context /projects/"), "{hint}");
    let routed = given(json!([GARDEN]));
    assert_eq!(routed["code"], "tasks::repo::not_found", "{routed}");
    assert!(!tasks.board.workdir().join("tasks").exists());
    let written = tasks.call("add", &["--title", "Water", "--context", GARDEN]);
    assert_eq!(written.unwrap()["context"], json!([GARDEN]));
}

/// The hint of `add` without a context, given on `tasks`' board.
fn no_context_hint(tasks: &Tasks) -> String {
    let outside = tasks.outside.path();
    let refused = (tasks.call_with("add", &[], 0, outside, r#"{"title":"Dig"}"#)).unwrap_err();
    assert_eq!(refused["code"], "tasks::add::no_context", "{refused}");
    refused["recovery"]["text"].as_str().unwrap().to_owned()
}

/// Runs `arguments` on `tasks`' board as the hint names them, with `-C`.
fn runs(tasks: &Tasks, arguments: &[&str]) {
    let output = tasks.run(arguments, 0, Some(tasks.outside.path()), "");
    assert_eq!(output.code, 0, "{arguments:?}: {}", text(&output.stderr));
}

#[test]
fn without_projects_the_hint_names_plugin_enable_projects_and_its_twin_is_admitted() {
    let tasks = Tasks::new();
    let hint = no_context_hint(&tasks);
    assert!(hint.starts_with("run `board -C "), "{hint}");
    assert!(
        hint.contains(" plugin enable projects`, then `board -C "),
        "{hint}"
    );
    assert!(
        hint.contains(" projects new --name <name> --title '<title>'`"),
        "{hint}"
    );
    runs(&tasks, &["plugin", "enable", "projects"]);
    let written = tasks.call("add", &["--title", "Dig", "--context", GARDEN]);
    assert_eq!(written.unwrap()["context"], json!([GARDEN]));
}

#[test]
fn with_projects_and_none_the_hint_names_projects_new_and_that_command_runs() {
    let tasks = Tasks::new();
    runs(&tasks, &["plugin", "enable", "projects"]);
    let hint = no_context_hint(&tasks);
    assert!(hint.starts_with("run `board -C "), "{hint}");
    assert!(!hint.contains("plugin enable"), "{hint}");
    assert!(hint.contains(" projects new --name <name> --title '<title>'`, then give --context /projects/<name>.md"), "{hint}");
    runs(
        &tasks,
        &["projects", "new", "--name", "shed", "--title", "Shed"],
    );
}

#[test]
fn with_a_project_the_hint_names_projects_list_and_that_command_runs() {
    let (tasks, _clone) = projects();
    let hint = no_context_hint(&tasks);
    assert!(
        hint.contains("`board projects list` lists the projects"),
        "{hint}"
    );
    assert!(!hint.contains("projects new"), "{hint}");
    runs(&tasks, &["projects", "list"]);
}

#[test]
fn a_context_in_the_tasks_own_repo_is_stored_as_its_path_and_writes_no_foreign_ref() {
    let (tasks, clone) = projects();
    let output = own(&tasks, "Dig", GARDEN);
    assert_eq!(output["context"], json!([GARDEN]));
    let written = tasks.read("tasks/dig.md");
    assert!(
        written.contains("context: [\"/projects/garden.md\"]\n"),
        "{written}"
    );
    assert!(!tasks.board.workdir().join("foreign").exists());
    let inside = "/repos/personal/repo.txt";
    let flags = ["--title", "Read it", "--context", inside];
    let output = tasks.call("add", &flags).unwrap();
    assert_eq!(output["context"], json!([inside]));
    let written = std::fs::read_to_string(clone.join("tasks/read-it.md")).unwrap();
    assert!(written.contains("context: [\"/repo.txt\"]\n"), "{written}");
    assert_eq!(foreign(&clone), Vec::<String>::new());
}

#[test]
fn a_context_outside_the_tasks_repo_is_one_foreign_ref_that_two_tasks_share() {
    let (tasks, clone) = projects();
    let added = |title: &str| {
        let flags = ["--title", title, "--context", GARDEN];
        tasks.call("add", &flags).unwrap()
    };
    let first = added("Order seeds");
    let refs = foreign(&clone);
    assert_eq!(refs.len(), 1, "{refs:?}");
    let stored = format!("/{}", refs[0].trim_end_matches(".json"));
    assert_eq!(
        first["context"],
        json!([format!("/repos/personal{stored}")])
    );
    let record: Value =
        serde_json::from_str(&git(&clone, &["show", &format!("HEAD:{}", refs[0])])).unwrap();
    assert_eq!(
        (&record["$type"], &record["target"]),
        (
            &json!("board/foreign/v1"),
            &json!(format!("board://~{ID}/projects/garden.md"))
        )
    );
    let second = added("Order pots");
    assert_eq!(second["context"], first["context"]);
    assert_eq!(foreign(&clone), refs, "the second task wrote no ref");
    for name in ["order-seeds", "order-pots"] {
        let text = std::fs::read_to_string(clone.join(format!("tasks/{name}.md"))).unwrap();
        assert!(
            text.contains(&format!("context: [\"{stored}\"]\n")),
            "{text}"
        );
    }
}

#[test]
fn add_refuses_a_context_that_names_nothing_and_writes_nothing() {
    let (tasks, clone) = projects();
    let before = git(&clone, &["rev-parse", "HEAD"]);
    let flags = ["--title", "Lost", "--context", "/projects/none.md"];
    let refused = tasks.refused("add", &flags);
    assert_eq!(
        refused["fields"]["code"], "board::path::not_found",
        "{refused}"
    );
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), before);
    let flags = ["--title", "Found", "--context", "/projects/kitchen.md"];
    tasks.call("add", &flags).unwrap();
}

#[test]
fn add_and_edit_take_a_projects_folder_for_its_record_in_a_notes_repo_and_the_boards_tree() {
    let (tasks, clone) = projects();
    tasks.write("projects/garden/plan.md", "The plan.\n");
    let written = own(&tasks, "Dig", "/projects/garden");
    assert_eq!(written["context"], json!([GARDEN]));
    let by_record = ["--title", "Order seeds", "--context", GARDEN];
    let first = tasks.call("add", &by_record).unwrap();
    let by_folder = ["--title", "Order pots", "--context", "/projects/garden"];
    let second = tasks.call("add", &by_folder).unwrap();
    assert_eq!(second["context"], first["context"]);
    assert_eq!(foreign(&clone).len(), 1);
    for path in ["/tasks/dig.md", "/repos/personal/tasks/order-pots.md"] {
        let edited = |context: &str| {
            let flags = ["--path", path, "--context", context];
            tasks.call("edit", &flags).unwrap()["context"].clone()
        };
        let kitchen = edited("/projects/kitchen.md");
        edited(GARDEN);
        assert_eq!(edited("/projects/kitchen"), kitchen);
    }
    let titles = shown(
        &tasks
            .call("available", &["--context", "/projects/kitchen"])
            .unwrap(),
    );
    assert_eq!(titles, ["Dig", "Order pots"]);
}

#[test]
fn a_projects_folder_without_its_record_is_refused_with_the_command_that_writes_it() {
    let (tasks, clone) = projects();
    tasks.write("projects/shed/notes/roof.md", "The roof leaks.\n");
    own(&tasks, "Dig", GARDEN);
    let before = git(&clone, &["rev-parse", "HEAD"]);
    let new = "board projects new --name=shed --title '<title>'";
    for context in ["/projects/shed", "/projects/shed.md"] {
        let own_tree = ["--repo", "/", "--reason", "a test"];
        for place in [&own_tree[..], &[]] {
            let mut flags = vec!["--title", "Fix the roof", "--context", context];
            flags.extend(place);
            let refused = tasks.refused("add", &flags);
            assert_eq!(refused["code"], "tasks::context::no_record", "{refused}");
            assert_eq!(refused["fields"]["record"], "/projects/shed.md");
            let hint = refused["recovery"]["text"].as_str().unwrap();
            assert!(hint.contains(&format!("`{new}`")), "{hint}");
        }
        let flags = ["--path", "/tasks/dig.md", "--context", context];
        let refused = tasks.refused("edit", &flags);
        assert_eq!(refused["code"], "tasks::context::no_record", "{refused}");
    }
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), before);
    // A folder of a mounted board is that board's to write a record for.
    write_file(&clone.join("projects/attic/plan.md"), "The plan.\n");
    git(&clone, &["add", "."]);
    git(&clone, &["commit", "-qm", "attic"]);
    tasks.mount("personal", &clone);
    let attic = [
        "--title",
        "Sweep",
        "--context",
        "/repos/personal/projects/attic",
    ];
    let refused = tasks.refused("add", &attic);
    assert_eq!(refused["code"], "tasks::context::no_record", "{refused}");
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains("in the board mounted at /repos/personal"),
        "{hint}"
    );
    let words = ["projects", "new", "--name", "shed", "--title", "The shed"];
    let written = tasks.run(&words, 0, None, "");
    assert_eq!(written.code, 0, "{}", text(&written.stderr));
    let output = own(&tasks, "Fix the roof", "/projects/shed");
    assert_eq!(output["context"], json!(["/projects/shed.md"]));
}

#[test]
fn context_keeps_a_task_by_its_path_a_foreign_ref_its_folder_or_a_project_under_it() {
    let (tasks, _clone) = projects();
    own(&tasks, "Plain", GARDEN);
    own(&tasks, "Under", "/projects/beds.md");
    own(&tasks, "Elsewhere", "/projects/kitchen.md");
    for (title, context) in [
        ("Foreign", GARDEN),
        ("Foreign under", "/projects/beds.md"),
        ("Foreign elsewhere", "/projects/kitchen.md"),
    ] {
        let flags = ["--title", title, "--context", context];
        tasks.call("add", &flags).unwrap();
    }
    tasks.write(
        "projects/garden/tasks/stored.md",
        &open("Stored", json!({})),
    );
    tasks.write("tasks/bare.md", &open("Bare", json!({})));
    let kept = |context: &str| {
        let mut titles = shown(&tasks.call("available", &["--context", context]).unwrap());
        titles.sort();
        titles
    };
    let garden = ["Foreign", "Foreign under", "Plain", "Stored", "Under"];
    assert_eq!(kept(GARDEN), garden);
    assert_eq!(kept("/projects/garden"), garden, "its folder names it too");
    assert_eq!(kept("/projects/beds.md"), ["Foreign under", "Under"]);
    assert_eq!(
        kept("/projects/kitchen.md"),
        ["Elsewhere", "Foreign elsewhere"]
    );
    let every = tasks.call("available", &[]).unwrap();
    assert_eq!(every["available"]["total"], 8);
}

#[test]
fn available_refuses_a_context_that_names_nothing_and_answers_one_no_task_has() {
    let (tasks, _clone) = projects();
    own(&tasks, "Plain", GARDEN);
    let refused = tasks.refused("available", &["--context", "/projects/none.md"]);
    assert_eq!(
        refused["fields"]["code"], "board::path::not_found",
        "{refused}"
    );
    let empty = tasks
        .call("available", &["--context", "/projects/kitchen.md"])
        .unwrap();
    assert_eq!(empty["available"]["total"], 0);
}

#[test]
fn available_names_the_open_tasks_without_a_context_and_not_the_finished_ones() {
    let tasks = Tasks::new();
    tasks.call("add", &["--title", "Placed"]).unwrap();
    for number in 0..21 {
        let text = open(&format!("Bare {number:02}"), json!({"reviewed": day(0)}));
        tasks.write(&format!("tasks/bare-{number:02}.md"), &text);
    }
    tasks.write("tasks/old.md", &task("Old", "done", &json!({}), ""));
    let without = &tasks.call("available", &[]).unwrap()["without_context"];
    assert_eq!(without["total"], 21);
    let listed = without["tasks"].as_array().unwrap();
    assert_eq!(listed.len(), 20, "a listing of twenty");
    assert_eq!(
        listed[0],
        json!({"path": "/tasks/bare-00.md", "title": "Bare 00"})
    );
}

/// [`projects`], with a repository that is not a notes repo mounted at
/// `/repos/library` and committed: its clone.
fn with_library(tasks: &Tasks) -> PathBuf {
    let library = tasks.notes_repo("library", None, &[]);
    git(tasks.board.workdir(), &["add", "."]);
    git(tasks.board.workdir(), &["commit", "-qm", "library"]);
    library
}

#[test]
fn add_takes_a_mounted_repository_as_its_context_and_available_finds_it() {
    let (tasks, clone) = projects();
    let library = with_library(&tasks);
    let added = |title: &str| {
        let flags = ["--title", title, "--context", "/repos/library"];
        tasks.call("add", &flags).unwrap()
    };
    let first = added("Tidy the library");
    let refs = foreign(&clone);
    assert_eq!(refs.len(), 1, "{refs:?}");
    let record: Value =
        serde_json::from_str(&git(&clone, &["show", &format!("HEAD:{}", refs[0])])).unwrap();
    assert_eq!(
        record["target"],
        json!(format!("board://~{ID}/repos/library"))
    );
    let second = added("Index the library");
    assert_eq!(second["context"], first["context"]);
    assert_eq!(foreign(&clone), refs, "the second task wrote no ref");
    let kept = || {
        let found = tasks.call("available", &["--context", "/repos/library"]);
        let mut titles = shown(&found.unwrap());
        titles.sort();
        titles
    };
    assert_eq!(kept(), ["Index the library", "Tidy the library"]);
    // A mount update moves the pointer the ref keeps, so the ref reads
    // `changed`, and no check or listing fails because of it.
    write_file(&library.join("shelf.txt"), "A shelf.\n");
    git(&library, &["add", "."]);
    git(&library, &["commit", "-qm", "shelf"]);
    let ran = |words: &[&str]| {
        let output = tasks.run(words, 0, None, "");
        assert_eq!(output.code, 0, "{words:?}: {}", text(&output.stderr));
        output
    };
    ran(&["mount", "update", "/repos/library"]);
    let listed = json(&ran(&["--json", "foreign", "list"]));
    let rows: Vec<(&Value, &Value)> = (listed["data"].as_array().unwrap().iter())
        .map(|row| (&row["state"], &row["at"]))
        .collect();
    assert_eq!(
        rows,
        [(&json!("changed"), &json!("/repos/library"))],
        "{listed}"
    );
    ran(&["check"]);
    ran(&["plugin", "enable", "lint"]);
    ran(&["call", "lint.run"]);
    assert_eq!(kept(), ["Index the library", "Tidy the library"]);
}

#[test]
fn add_refuses_the_json_spelling_of_a_mount_and_its_hint_names_the_form_that_is_admitted() {
    let (tasks, clone) = projects();
    with_library(&tasks);
    let before = git(&clone, &["rev-parse", "HEAD"]);
    let flags = ["--title", "Tidy", "--context", "/repos/library.json"];
    let refused = tasks.refused("add", &flags);
    assert_eq!(
        refused["fields"]["code"], "board::foreign::not_found",
        "{refused}"
    );
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("leaves out .json"), "{hint}");
    assert!(
        hint.contains("`board foreign add /repos/library`"),
        "{hint}"
    );
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), before);
    let flags = ["--title", "Tidy", "--context", "/repos/library"];
    tasks.call("add", &flags).unwrap();
}
