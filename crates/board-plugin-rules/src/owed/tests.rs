//! What `owed` reads as input and answers where nothing is owed.

use serde_json::json;

use super::*;
use crate::check::tests::recording;

#[test]
fn a_board_with_no_obligation_and_no_mount_owes_nothing() {
    let (_scenario, host) = recording(&[]);
    assert_eq!(
        owed(&host, &json!({})).unwrap(),
        json!({"rules": [], "orphans": []})
    );
}

#[test]
fn an_unknown_input_field_is_refused_and_a_path_is_admitted() {
    let (_scenario, host) = recording(&[("docs/a.md", "A.")]);
    let refused = owed(&host, &json!({"paths": "/docs"})).unwrap_err();
    assert!(
        refused.code.ends_with("input_invalid") || refused.code.contains("input"),
        "{}",
        refused.code
    );
    assert_eq!(
        owed(&host, &json!({"path": "/docs"})).unwrap(),
        json!({"rules": [], "orphans": []})
    );
}
