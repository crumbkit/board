//! `--owner`, the one owner flag a released Board's `claim` and
//! `available` took, which each still accept beside `--session`,
//! `--program`, `--person` and `--agent`. It reads its text as the shapes
//! migration reads an old owner, so the two agree.

use super::*;

/// `--owner` names the owner the shapes migration makes of the same text: a
/// `local_` id is the session, Luke is the person, and any other words are
/// the agent's name, kept whole.
#[test]
fn owner_names_the_owner_the_shapes_migration_makes_of_the_same_text() {
    let tasks = Tasks::new();
    let cases = [
        ("local_0a1b", json!({"session": "local_0a1b"})),
        ("luke", json!({"person": "luke"})),
        ("lead-1", json!({"agent": "lead-1"})),
        (
            "Codex recording builder",
            json!({"program": "codex", "agent": "Codex recording builder"}),
        ),
    ];
    for (at, (owner, expected)) in cases.into_iter().enumerate() {
        let path = format!("/tasks/{at}.md");
        tasks.write(&path[1..], &open("A", json!({})));
        let output = tasks.call("claim", &["--path", path.as_str(), "--owner", owner]);
        assert_eq!(output.unwrap()["owner"], expected, "{owner}");
    }
}

/// A task a released Board's `claim --owner lead-1` wrote holds the owner
/// the migration made of it, and the same `--owner` claims it again and
/// lists it, while another name is refused.
#[test]
fn a_migrated_owner_is_claimed_and_listed_by_the_same_owner_text_and_refused_to_another() {
    let tasks = Tasks::new();
    let migrated = json!({"agent": "lead-1"});
    tasks.write("tasks/a.md", &open("A", json!({"owner": migrated})));
    let path = ["--path", "/tasks/a.md"];
    let output = tasks.call("claim", &[&path[..], &["--owner", "lead-1"]].concat());
    assert_eq!(output.unwrap()["owner"], migrated);
    let listed = tasks.call("available", &["--owner", "lead-1"]).unwrap();
    assert_eq!(listed["available"]["tasks"][0]["title"], json!("A"));
    let refused = tasks.refused("claim", &[&path[..], &["--owner", "lead-2"]].concat());
    assert_eq!(refused["code"], "tasks::task::held");
}

/// `available --owner` lists what that session holds, as it did before
/// owners were actors.
#[test]
fn available_by_owner_lists_the_tasks_that_session_holds_and_leaves_out_another_sessions() {
    let tasks = Tasks::new();
    let mine = json!({"session": "local_0a1b", "program": "claude-code"});
    tasks.write("tasks/mine.md", &open("Mine", json!({"owner": mine})));
    let theirs = json!({"session": "local_0c"});
    tasks.write("tasks/theirs.md", &open("Theirs", json!({"owner": theirs})));
    let listed = tasks.call("available", &["--owner", "local_0a1b"]).unwrap();
    let titles: Vec<&Value> = (listed["available"]["tasks"].as_array().unwrap().iter())
        .map(|task| &task["title"])
        .collect();
    assert_eq!(titles, [&json!("Mine")]);
}

/// `--owner` and the parts it stands for name the owner twice, so the two
/// together are refused, and `--owner` alone is admitted.
#[test]
fn owner_with_another_owner_flag_is_refused_by_claim_and_available_and_owner_alone_is_admitted() {
    let tasks = Tasks::new();
    tasks.write("tasks/a.md", &open("A", json!({})));
    let both = ["--owner", "local_0a1b", "--program", "codex"];
    let claim = ["--path", "/tasks/a.md"];
    for (capability, flags) in [("available", &[][..]), ("claim", &claim[..])] {
        let refused = tasks.refused(capability, &[flags, &both].concat());
        assert_eq!(refused["code"], "tasks::owner::twice", "{capability}");
        let admitted = tasks.call(capability, &[flags, &both[..2]].concat());
        assert!(admitted.is_ok(), "{capability}: {admitted:?}");
    }
}

/// A personal notes repo holding one open task, committed and mounted, with
/// the tasks/task/v2 schema the plugin ships, or with the copy written
/// before the shapes migration, whose `owner` is text, when `stale`: the
/// board and the clone.
fn notes_with_task(stale: bool) -> (Tasks, PathBuf) {
    let tasks = Tasks::new();
    tasks.configure(true);
    let personal = json!({"covers": [], "personal": true});
    let task = open("Report", json!({}));
    let clone = tasks.notes_repo("personal", Some(personal), &[("report", &task)], true);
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

/// A notes repo that still stores the tasks/task/v2 schema from before the
/// shapes migration, on its remote as in its clone, would refuse the Actor
/// a claim writes as its owner. The claim syncs the clone first, so it
/// takes a commit another clone pushed, and then refuses as stale before it
/// writes the task, with a hint that says the clone was synced and how to
/// update it, and no sync code. It proves the claim stops and names the
/// remedy.
#[test]
fn a_claim_in_a_mounted_notes_repo_with_the_old_task_schema_is_refused_as_stale_after_the_sync_and_writes_nothing()
 {
    let (tasks, clone) = notes_with_task(true);
    let phone = tasks.phone("personal");
    write_file(&phone.join("note.md"), "pushed from another clone\n");
    git(&phone, &["add", "note.md"]);
    git(&phone, &["commit", "-qm", "a note from another clone"]);
    git(&phone, &["push", "-q", "origin", "main"]);
    let pushed = git(&phone, &["rev-parse", "HEAD"]);
    let before = std::fs::read_to_string(clone.join("tasks/report.md")).unwrap();
    let refused = tasks.refused("claim", &["--path", REPORT, "--session", SESSION]);
    assert_eq!(refused["code"], "tasks::repo::schema_stale", "{refused}");
    assert_eq!(refused["fields"]["path"], REPORT);
    assert_eq!(
        refused["fields"]["clone"],
        json!(clone.canonicalize().unwrap())
    );
    assert_eq!(refused["fields"].get("unsynced"), None, "{refused}");
    let said = refused.to_string();
    assert!(said.contains("the task was not written"), "{said}");
    for step in ["was synced", "plugin enable", "board check", "mount update"] {
        assert!(said.contains(step), "{step}: {said}");
    }
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), pushed);
    let after = std::fs::read_to_string(clone.join("tasks/report.md")).unwrap();
    assert_eq!(after, before);
}

/// A claim whose sync cannot reach the remote checks the schema the clone
/// already holds, so a stale one is refused. The refusal carries the sync's
/// code, and its hint says to sync and to update the clone only once the
/// sync reaches the remote and the claim is still refused, so an offline
/// clone is not updated a second time.
#[test]
fn a_claim_whose_sync_fails_in_a_stale_notes_repo_is_refused_with_the_sync_code_and_a_hint_to_sync_first()
 {
    let (tasks, clone) = notes_with_task(true);
    let gone = clone.with_file_name("no-such-remote.git");
    git(
        &clone,
        &["remote", "set-url", "origin", gone.to_str().unwrap()],
    );
    let head = git(&clone, &["rev-parse", "HEAD"]);
    let before = std::fs::read_to_string(clone.join("tasks/report.md")).unwrap();
    let refused = tasks.refused("claim", &["--path", REPORT, "--session", SESSION]);
    assert_eq!(refused["code"], "tasks::repo::schema_stale", "{refused}");
    let code = refused["fields"]["unsynced"].as_str().unwrap_or_default();
    assert!(!code.is_empty(), "{refused}");
    let hint = refused["recovery"]["text"].as_str().unwrap();
    let canonical = clone.canonicalize().unwrap();
    let sync = format!("board -C {} sync", canonical.display());
    assert!(hint.contains(&sync), "{hint}");
    assert!(hint.contains(code), "{hint}");
    assert!(hint.contains("reaches the remote"), "{hint}");
    assert!(!hint.contains("was synced"), "{hint}");
    assert_eq!(git(&clone, &["rev-parse", "HEAD"]), head);
    let after = std::fs::read_to_string(clone.join("tasks/report.md")).unwrap();
    assert_eq!(after, before);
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

/// A notes repo migrated and pushed from another clone, while this mount
/// still pins the commit with the old schema, is claimed: the claim syncs
/// the clone and re-pins the mount before it checks the stored schema.
#[test]
fn a_claim_in_a_mounted_notes_repo_whose_schema_another_clone_migrated_and_pushed_is_stored() {
    let (tasks, clone) = notes_with_task(true);
    let phone = tasks.phone("personal");
    write_file(
        &phone.join(".board/types/tasks/task/v2.schema.json"),
        SCHEMA,
    );
    git(&phone, &["commit", "-qam", "the shipped task schema"]);
    git(&phone, &["push", "-q", "origin", "main"]);
    let output = tasks.call("claim", &["--path", REPORT, "--session", SESSION]);
    assert_eq!(output.unwrap()["owner"], json!({"session": SESSION}));
    let stored = std::fs::read_to_string(clone.join("tasks/report.md")).unwrap();
    assert!(
        stored.contains("owner: {\"session\":\"local_0a1b\"}\n"),
        "{stored}"
    );
}

/// The board's own tree is left out of the claim's stale check, since
/// `board call` replaces the schemas the plugin ships there when no task
/// needs the board's copy: a claim in a board whose own tasks/task/v2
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
