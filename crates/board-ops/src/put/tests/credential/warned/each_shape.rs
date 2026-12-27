//! Each row of the shared table of credential shapes shows as `*` in the
//! warning of a put, a batch line and a declared put, in the strict
//! refusal of the same put and in the entry of the task the put files.

use std::ops::Range;

use board_model::parse_json;
use board_scenario::credentials::shapes;
use board_tree::LOCK_WAIT;
use serde_json::json;

use super::{TASK, holding, masked};
use crate::put::tests::credential::{path, scanned};
use crate::put::{Expect, Vars};

/// The rows of the table of shapes, in parts. One test runs each part, so
/// each stays well under the slow lane's one-minute limit for a test.
const PARTS: [Range<usize>; 8] = [0..3, 3..5, 5..7, 7..11, 11..13, 13..17, 17..19, 19..22];

/// Each row of the table of shapes is in exactly one part, so a new shape
/// is not left out silently.
#[test]
fn every_credential_shape_is_in_exactly_one_part_of_the_put_warning_tests() {
    let rows: Vec<usize> = PARTS.iter().cloned().flatten().collect();
    assert_eq!(rows, (0..shapes().len()).collect::<Vec<_>>());
}

/// For each shape in the rows `part` of the table, every warning and the
/// task entry show it as `*`, and the strict refusal does not show it.
fn every_warning_and_task_entry_shows_each_shape_as_a_star(part: Range<usize>) {
    for (shape, value) in shapes().drain(part) {
        let (scenario, held) = holding(&value);
        let board = scanned(&scenario);
        let mut strict = scanned(&scenario);
        strict.put_strictly();
        let refused = (strict.put(&path("/notes/a"), Expect::Any, held.as_bytes())).unwrap_err();
        let report = (board.put(&path("/notes/a"), Expect::Any, held.as_bytes()))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        let warning = &report.writes[0].warnings[0];
        assert!(masked(&value, warning), "{shape}: {warning:?}");
        assert!(!refused.to_string().contains(&value), "{shape}: {refused}");
        let task = std::fs::read_to_string(scenario.workdir().join(TASK))
            .unwrap_or_else(|error| panic!("{shape}: the task is filed: {error}"));
        assert!(!task.contains(&value), "{shape}: {task}");
        assert!(task.contains("- `/notes/a`: "), "{shape}: {task}");
        let line = json!({"path": "/notes/a", "record": parse_json(held.as_bytes()).unwrap()})
            .to_string()
            + "\n";
        let report = (board.put_batch(&mut line.as_bytes()))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        assert!(
            masked(&value, &report.writes[0].warnings[0]),
            "{shape}: {report:?}"
        );
        let vars: Vars = [(value.clone(), "x".to_owned())].into_iter().collect();
        let report = (board.put_declared_waiting(&vars, br#"{"$type": "lr/count/v1"}"#, LOCK_WAIT))
            .unwrap_or_else(|error| panic!("{shape}: {error}"));
        assert!(
            masked(&value, &report.writes[0].warnings[0]),
            "{shape}: {report:?}"
        );
    }
}

#[test]
fn every_warning_and_task_entry_shows_each_percent_encoded_credential_as_a_star() {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[0].clone());
}

#[test]
fn every_warning_and_task_entry_shows_each_u_escaped_credential_as_a_star() {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[1].clone());
}

#[test]
fn every_warning_and_task_entry_shows_each_hex_encoded_key_as_a_star() {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[2].clone());
}

#[test]
fn every_warning_and_task_entry_shows_each_aws_shaped_key_id_or_github_prefix_after_a_letter_as_a_star()
 {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[3].clone());
}

#[test]
fn every_warning_and_task_entry_shows_each_webhook_or_base64_github_token_as_a_star() {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[4].clone());
}

#[test]
fn every_warning_and_task_entry_shows_each_escaped_github_token_or_base64_key_id_as_a_star() {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[5].clone());
}

#[test]
fn every_warning_and_task_entry_shows_each_generic_key_or_gitlab_trigger_token_as_a_star() {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[6].clone());
}

#[test]
fn every_warning_and_task_entry_shows_each_shippo_intra_or_slack_hex_tailed_token_as_a_star() {
    every_warning_and_task_entry_shows_each_shape_as_a_star(PARTS[7].clone());
}
