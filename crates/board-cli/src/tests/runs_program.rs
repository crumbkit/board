//! `board call` runs the program that a plugin's manifest names, so
//! `commands list` says so, and no other built-in command claims it.

use super::describe::commands;
use super::*;

#[test]
fn commands_list_declares_that_call_runs_a_program_and_no_other_built_in_does() {
    let rows = commands();
    let leaves: Vec<&Value> = (rows.iter())
        .filter(|row| row["effects"].is_object())
        .collect();
    assert!(leaves.len() > 1, "{rows:#?}");
    for row in &leaves {
        let declared = &row["effects"]["runs_program"];
        assert!(declared.is_boolean(), "{} says nothing", row["path"]);
    }
    let running: Vec<&Value> = (leaves.iter())
        .filter(|row| row["effects"]["runs_program"] == true)
        .map(|row| &row["path"])
        .collect();
    assert_eq!(running, ["board call"]);
    let call = leaves
        .iter()
        .find(|row| row["path"] == "board call")
        .unwrap();
    assert_eq!(call["effects"]["open_world"], true);
    assert_eq!(call["effects"]["destructive"], true);
}
