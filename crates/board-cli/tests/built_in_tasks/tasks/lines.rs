//! The file names and the line edits of the write calls, which keep every
//! byte of a task they do not change.

use super::*;

/// What `reviewed` writes over a v2 task whose frontmatter ends with
/// `lines`: the new file, or the refusal.
fn edited(tasks: &Tasks, lines: &str) -> Result<String, Value> {
    let text = format!("---\n$type: tasks/task/v2\ntitle: T\nstatus: open\n{lines}---\n\nBody.\n");
    tasks.write("tasks/t.md", &text);
    tasks.call("reviewed", &["--path", "/tasks/t.md"])?;
    Ok(tasks.read("tasks/t.md"))
}

#[test]
fn a_value_on_one_line_is_replaced_and_a_block_is_refused_naming_its_key() {
    let tasks = Tasks::new();
    let stamp = format!("status: open\nreviewed: \"{}\"\n---\n\nBody.\n", day(0));
    for line in [
        "reviewed: 2026-10-01\n",
        "reviewed: 2026-10-01  # after the trip\n",
        "reviewed: \"2026-10-01\"\n",
        "reviewed: '2026-10-01' # quoted\n",
    ] {
        let written = edited(&tasks, line).unwrap();
        assert!(written.ends_with(&stamp), "{line}: {written}");
    }
    for line in ["reviewed: |-\n  2026-10-01\n", "reviewed:\n  2026-10-01\n"] {
        let refused = edited(&tasks, line).unwrap_err();
        assert_eq!(
            (&refused["code"], &refused["fields"]["key"]),
            (&json!("tasks::task::not_plain"), &json!("reviewed")),
            "{line}: {refused}"
        );
        assert!(tasks.read("tasks/t.md").contains(line), "{line}");
    }
}

#[test]
fn an_owner_written_as_json_is_replaced_and_a_yaml_mapping_is_refused() {
    let tasks = Tasks::new();
    let claim = |owner: &str| {
        let text =
            format!("---\n$type: tasks/task/v2\ntitle: T\nstatus: open\nowner: {owner}\n---\n");
        tasks.write("tasks/t.md", &text);
        tasks.call("claim", &["--path", "/tasks/t.md", "--person", "lead"])
    };
    let output = claim(r#"{"person": "lead"}"#).unwrap();
    assert_eq!(output["owner"], json!({"person": "lead"}));
    let refused = claim("{person: lead}").unwrap_err();
    assert_eq!(refused["code"], "tasks::task::not_plain", "{refused}");
}

#[test]
fn windows_line_endings_are_kept() {
    let tasks = Tasks::new();
    let text = "---\n$type: tasks/task/v2\ntitle: T\nstatus: open\n---\n\nBody.\n";
    tasks.write("tasks/t.md", &text.replace('\n', "\r\n"));
    tasks.call("done", &["--path", "/tasks/t.md"]).unwrap();
    let done = format!("status: \"done\"\nreviewed: \"{}\"\n", day(0));
    assert_eq!(
        tasks.read("tasks/t.md"),
        text.replace("status: open\n", &done).replace('\n', "\r\n")
    );
}

#[test]
fn a_new_tasks_file_is_named_by_the_letters_and_digits_of_its_title() {
    let tasks = Tasks::new();
    for (title, name) in [
        ("Call  the_bank -- now!", "call-the-bank-now"),
        ("???", "untitled"),
        ("Con", "con-note"),
        // An accent that is a character of its own is left out.
        ("Cafe\u{301} two", "cafe-two"),
        (
            "A title whose slug runs past the sixtieth character of its name",
            "a-title-whose-slug-runs-past-the-sixtieth-character-of-its-n",
        ),
    ] {
        let output = tasks.call("add", &["--title", title]).unwrap();
        assert_eq!(output["path"], format!("/tasks/{name}.md"), "{title}");
    }
}

#[test]
fn add_tries_ten_names_and_then_refuses_and_a_free_one_is_taken() {
    let tasks = Tasks::new();
    let add = || tasks.call("add", &["--title", "Same"]);
    for _ in 0..10 {
        add().unwrap();
    }
    assert!(tasks.board.workdir().join("tasks/same-10.md").exists());
    let refused = add().unwrap_err();
    assert_eq!(refused["code"], "tasks::add::names_taken", "{refused}");
    assert!(!tasks.board.workdir().join("tasks/same-11.md").exists());
    tasks.board.write("tasks/same-4.md", Item::Deleted);
    assert_eq!(add().unwrap()["path"], "/tasks/same-4.md");
}
