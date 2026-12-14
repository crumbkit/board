//! A plugin call that writes a task with a warning shows each span
//! gitleaks finds a credential in as `*`, on stderr and in the call
//! report's warnings, for each row of the shared table of credential
//! shapes.

use board_scenario::credentials::{ESCAPED_AGAIN, shapes};

use super::super::super::credential::gitleaks;
use super::*;

#[test]
fn a_calls_warning_shows_each_credential_shape_as_a_star() {
    for (shape, value) in shapes() {
        if ESCAPED_AGAIN.contains(&shape) {
            continue;
        }
        let tasks = Tasks::new();
        *tasks.gitleaks.borrow_mut() = Some(gitleaks());
        tasks.write("tasks/held.md", &open("Held", json!({"repeat": value})));
        git(tasks.board.workdir(), &["add", "-A"]);
        git(tasks.board.workdir(), &["commit", "-q", "-m", "held"]);
        let arguments = ["--json", "call", "tasks.done", "--path", "/tasks/held.md"];
        let output = tasks.run(&arguments, 0, Some(tasks.outside.path()), "");
        let (stdout, stderr) = (text(&output.stdout), text(&output.stderr));
        assert_eq!(output.code, 0, "{shape}: {stdout}{stderr}");
        assert!(
            !stdout.contains(&value) && !stderr.contains(&value),
            "{shape}: {stdout}{stderr}"
        );
        let document = json(&output);
        let warnings = document["data"]["warnings"].to_string();
        assert!(
            warnings.contains("board::record::invalid") && warnings.contains('*'),
            "{shape}: {document}"
        );
    }
}
