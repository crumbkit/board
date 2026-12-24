//! A plugin call that writes a task with a warning shows each span
//! gitleaks finds a credential in as `*`, on stderr and in the call
//! report's warnings, for each row of the shared table of credential
//! shapes.

use std::ops::Range;

use board_scenario::credentials::shapes;

use super::super::super::credential::gitleaks;
use super::*;

/// The rows of the table of shapes, in parts. One test runs each part, so
/// each stays well under the slow lane's one-minute limit for a test.
const PARTS: [Range<usize>; 4] = [0..5, 5..11, 11..17, 17..22];

/// Each row of the table of shapes is in exactly one part, so a new shape
/// is not left out silently.
#[test]
fn every_credential_shape_is_in_exactly_one_part_of_the_warning_tests() {
    let rows: Vec<usize> = PARTS.iter().cloned().flatten().collect();
    assert_eq!(rows, (0..shapes().len()).collect::<Vec<_>>());
}

/// For each shape in the rows `part` of the table, a call whose task
/// warns exits 0, prints the credential nowhere and lists the warning with
/// a star in its place.
fn a_calls_warning_shows_each_shape_as_a_star(part: Range<usize>) {
    for (shape, value) in shapes().drain(part) {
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

#[test]
fn a_calls_warning_shows_each_percent_encoded_or_u_escaped_credential_as_a_star() {
    a_calls_warning_shows_each_shape_as_a_star(PARTS[0].clone());
}

#[test]
fn a_calls_warning_shows_each_hex_or_prefixed_credential_as_a_star() {
    a_calls_warning_shows_each_shape_as_a_star(PARTS[1].clone());
}

#[test]
fn a_calls_warning_shows_a_slack_webhook_and_each_base64_or_otherwise_escaped_credential_as_a_star()
{
    a_calls_warning_shows_each_shape_as_a_star(PARTS[2].clone());
}

#[test]
fn a_calls_warning_shows_each_generic_or_hex_tailed_credential_as_a_star() {
    a_calls_warning_shows_each_shape_as_a_star(PARTS[3].clone());
}
