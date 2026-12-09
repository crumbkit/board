//! A claim in a repo whose stored task schema is older than the one the
//! plugin ships, whose `owner` is text.

use super::*;

/// A personal notes repo holding one open task, committed and mounted, with
/// the tasks/task/v2 schema the plugin ships, or with the copy written
/// before the shapes migration, whose `owner` is text, when `stale`: the
/// board and the clone.
fn notes_with_task(stale: bool) -> (Tasks, PathBuf) {
    let tasks = Tasks::new();
    tasks.configure(true);
    let personal = json!({"covers": [], "personal": true});
    let task = open("Report", json!({}));
    let clone = tasks.notes_repo("personal", Some(personal), &[("report", &task)]);
    if stale {
        let mut schema: Value = serde_json::from_str(SCHEMA).unwrap();
        schema["properties"]["owner"] = json!({"type": "string", "minLength": 1});
        let file = clone.join(".board/types/tasks/task/v2.schema.json");
        write_file(&file, &schema.to_string());
        git(
            &clone,
            &["commit", "-qam", "the schema before the shapes migration"],
        );
        git(&clone, &["push", "-q", "origin", "main"]);
        tasks.mount("personal", &clone);
    }
    (tasks, clone)
}

const REPORT: &str = "/repos/personal/tasks/report.md";
const SESSION: &str = "local_0a1b";

/// A notes repo that still stores the old schema takes the claim, and the
/// claim's commit there replaces the schema.
#[test]
fn a_claim_in_a_mounted_notes_repo_with_the_old_task_schema_replaces_it_and_is_stored() {
    let (tasks, clone) = notes_with_task(true);
    let output = tasks.call("claim", &["--path", REPORT, "--session", SESSION]);
    assert_eq!(output.unwrap()["owner"], json!({"session": SESSION}));
    let changed = git(&clone, &["show", "--format=", "--name-only", "HEAD"]);
    assert_eq!(
        changed.lines().collect::<Vec<_>>(),
        [".board/types/tasks/task/v2.schema.json", "tasks/report.md"]
    );
    let held = std::fs::read_to_string(clone.join(".board/types/tasks/task/v2.schema.json"));
    let held: Value = serde_json::from_str(&held.unwrap()).unwrap();
    assert_eq!(held["properties"]["owner"], shipped_owner());
}

/// The twin: with the schema the plugin ships, the claim is stored as the
/// Actor, `board check` finds the task valid and `available` lists it as
/// held by the session.
#[test]
fn a_claim_in_a_mounted_notes_repo_with_the_shipped_task_schema_is_stored_and_listed_as_held() {
    let (tasks, clone) = notes_with_task(false);
    let output = tasks.call("claim", &["--path", REPORT, "--session", SESSION]);
    assert_eq!(output.unwrap()["owner"], json!({"session": SESSION}));
    let stored = std::fs::read_to_string(clone.join("tasks/report.md")).unwrap();
    assert!(
        stored.contains("owner: {\"session\":\"local_0a1b\"}\n"),
        "{stored}"
    );
    let report = json(&tasks.run(&["--json", "check", "--healthy", "--all"], 0, None, ""));
    let entry = (report["data"].as_array().unwrap().iter())
        .find(|entry| entry["logical"] == REPORT)
        .unwrap();
    assert_eq!(entry.get("code"), None, "{entry}");
    let listed = tasks.call("available", &["--session", SESSION]).unwrap();
    assert_eq!(listed["available"]["tasks"][0]["path"], REPORT, "{listed}");
}

/// `board call` replaces the schemas the plugin ships in the board's own
/// tree when no task needs the board's copy: a claim in a board whose own tasks/task/v2
/// schema is the old one replaces it and claims.
#[test]
fn a_claim_in_the_boards_own_tree_with_the_old_task_schema_replaces_it_and_claims() {
    let tasks = Tasks::new();
    old_owner_schema(&tasks);
    tasks.write("tasks/a.md", &open("A", json!({})));
    let output = tasks.call("claim", &["--path", "/tasks/a.md", "--session", SESSION]);
    assert_eq!(output.unwrap()["owner"], json!({"session": SESSION}));
    let held = tasks.read(".board/types/tasks/task/v2.schema.json");
    let held: Value = serde_json::from_str(&held).unwrap();
    assert_eq!(held["properties"]["owner"], shipped_owner());
}

/// While a task's text owner needs the old schema, the claim is refused by
/// `board call`'s own check, naming that task, and never as a stale notes
/// repo, whose hint names a clone the board's own tree lacks.
#[test]
fn a_claim_while_a_task_needs_the_old_task_schema_is_refused_by_board_call_naming_it_and_not_as_a_stale_repo()
 {
    let tasks = Tasks::new();
    old_owner_schema(&tasks);
    tasks.write("tasks/a.md", &open("A", json!({})));
    tasks.write("tasks/b.md", &open("B", json!({"owner": "lead-1"})));
    let refused = tasks.refused("claim", &["--path", "/tasks/a.md", "--session", SESSION]);
    assert_eq!(
        refused["code"], "board::plugin::schema_differs",
        "{refused}"
    );
    assert_eq!(refused["fields"]["needed_by"], json!(["/tasks/b.md"]));
    let held = tasks.read(".board/types/tasks/task/v2.schema.json");
    let held: Value = serde_json::from_str(&held).unwrap();
    assert_ne!(held["properties"]["owner"], shipped_owner());
}

/// Writes the board's tasks/task/v2 schema as an older one whose owner is
/// text.
fn old_owner_schema(tasks: &Tasks) {
    let mut schema: Value = serde_json::from_str(SCHEMA).unwrap();
    schema["properties"]["owner"] = json!({"type": "string", "minLength": 1});
    tasks.write(
        ".board/types/tasks/task/v2.schema.json",
        &schema.to_string(),
    );
}

/// The owner the shipped tasks/task/v2 schema describes.
fn shipped_owner() -> Value {
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    schema["properties"]["owner"].clone()
}
