//! `edit`: a new body, a new list of contexts, or both, with every other
//! byte of the task kept.

use super::*;

const HEAD: &str =
    "---\n$type: tasks/task/v3\ntitle: Pay rent  # monthly\nstatus: open\nid: \"r1\"\n";

fn edit(tasks: &Tasks, flags: &[&str]) -> Result<Value, Value> {
    tasks.call("edit", &[&["--path", "/tasks/rent.md"], flags].concat())
}

#[test]
fn edit_replaces_the_body_and_keeps_the_frontmatter_but_for_reviewed() {
    let tasks = Tasks::new();
    tasks.write("tasks/rent.md", &format!("{HEAD}---\n\nOld.\n\n- a\n"));
    let output = edit(&tasks, &["--text", "New.\n\nTwo lines."]).unwrap();
    assert_eq!(
        (&output["path"], &output["status"], &output["context"]),
        (&json!("/tasks/rent.md"), &json!("open"), &json!([]))
    );
    assert_eq!(
        tasks.read("tasks/rent.md"),
        format!(
            "{HEAD}reviewed: \"{}\"\n---\n\nNew.\n\nTwo lines.\n",
            day(0)
        )
    );
}

#[test]
fn edit_replaces_the_contexts_and_keeps_the_body() {
    let tasks = Tasks::new();
    let held = "context: [\"/projects/garden.md\"]\n";
    tasks.write("projects/house.md", "The house.\n");
    tasks.write(
        "tasks/rent.md",
        &format!("{HEAD}{held}---\n\nBody.  \n\nKept.\n"),
    );
    let flags = ["--context", "/projects/house.md", "--context", GARDEN];
    let output = edit(&tasks, &flags).unwrap();
    assert_eq!(output["context"], json!(["/projects/house.md", GARDEN]));
    let written = tasks.read("tasks/rent.md");
    assert!(written.ends_with("---\n\nBody.  \n\nKept.\n"), "{written}");
    let listed = tasks
        .call("available", &["--context", "/projects/house.md"])
        .unwrap();
    assert_eq!(shown(&listed), ["Pay rent"]);
    let refused = edit(&tasks, &["--context", "/projects/none.md"]).unwrap_err();
    assert_eq!(
        refused["fields"]["code"], "board::foreign::not_found",
        "{refused}"
    );
    assert_eq!(tasks.read("tasks/rent.md"), written);
}

#[test]
fn edit_of_nothing_is_refused_and_an_edit_of_a_finished_task_is_admitted() {
    let tasks = Tasks::new();
    let text = task("Rent", "done", &json!({}), "\nOld.\n");
    tasks.write("tasks/rent.md", &text);
    let refused = edit(&tasks, &[]).unwrap_err();
    assert_eq!(refused["code"], "tasks::edit::nothing", "{refused}");
    assert_eq!(tasks.read("tasks/rent.md"), text);
    let output = edit(&tasks, &["--text", "Paid on the 1st."]).unwrap();
    assert_eq!(output["status"], "done");
    assert!(
        tasks
            .read("tasks/rent.md")
            .ends_with("---\n\nPaid on the 1st.\n")
    );
}
