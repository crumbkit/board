//! A record whose task's path would hold a credential from its type is
//! refused in a batch as Board 0.2.0 refused it, and that refusal takes
//! the place of the scan's finding in that record alone.

use board_model::parse_json;
use serde_json::{Value, json};

use super::super::{scanned, secret};
use super::{gitlab_trigger, typed_after};

#[test]
fn a_batch_line_whose_new_task_path_would_hold_a_credential_from_its_type_is_refused_as_board_0_2_0_refuses_it()
 {
    let token = gitlab_trigger();
    let (scenario, held) = typed_after(&token, false);
    let record: Value = parse_json(held.as_bytes()).unwrap();
    let lines = format!(
        "{}\n{}\n",
        json!({"path": "/notes/b", "record": {"$type": "lr/other/v1"}}),
        json!({"path": "/notes/a", "record": record}),
    );
    let refused = (scanned(&scenario).put_batch(&mut lines.as_bytes())).unwrap_err();
    let shown = format!("{refused} {:?}", refused.fields());
    assert!(!shown.contains(&token), "{shown}");
    let refusals = refused.fields().refusals;
    assert_eq!(refusals.len(), 1, "{shown}");
    assert_eq!(refusals[0].line, 2, "{shown}");
    assert_eq!(
        refusals[0].code,
        board_model::Code::RecordUnknownType,
        "{shown}"
    );
    assert!(
        !scenario.workdir().join("tasks").exists(),
        "nothing is written"
    );
}

/// A batch with one line whose task's path holds a credential from its
/// type, and one whose record holds a credential: each line gets its own
/// refusal.
#[test]
fn a_batch_line_refused_for_its_task_path_leaves_another_lines_credential_refused() {
    let token = gitlab_trigger();
    let (scenario, held) = typed_after(&token, false);
    let record: Value = parse_json(held.as_bytes()).unwrap();
    let key = secret();
    let lines = format!(
        "{}\n{}\n",
        json!({"path": "/notes/b", "record": {"$type": "lr/other/v1", "token": key}}),
        json!({"path": "/notes/a", "record": record}),
    );
    let refused = (scanned(&scenario).put_batch(&mut lines.as_bytes())).unwrap_err();
    let shown = format!("{refused} {:?}", refused.fields());
    assert!(!shown.contains(&token) && !shown.contains(&key), "{shown}");
    let refusals: Vec<(usize, board_model::Code)> = (refused.fields().refusals.iter())
        .map(|refusal| (refusal.line, refusal.code))
        .collect();
    assert_eq!(
        refusals,
        [
            (1, board_model::Code::PutCredential),
            (2, board_model::Code::RecordUnknownType)
        ],
        "{shown}"
    );
}
