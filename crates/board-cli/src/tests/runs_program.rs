//! `board call` runs the program that a plugin's manifest names, `board
//! plugin findings` runs each installed plugin's check and `board plugin
//! run` runs code whose plugin calls may run declared programs, so
//! `commands list` says so, and no other built-in command claims it.

use super::describe::commands;
use super::*;

#[test]
fn commands_list_declares_that_call_plugin_findings_and_plugin_run_run_a_program_and_no_other_built_in_does()
 {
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
    assert_eq!(
        running,
        ["board plugin findings", "board plugin run", "board call"]
    );
    let call = leaves
        .iter()
        .find(|row| row["path"] == "board call")
        .unwrap();
    assert_eq!(call["effects"]["open_world"], true);
    assert_eq!(call["effects"]["destructive"], true);
}
