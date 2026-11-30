//! A signing-owner rule's matched paths are the ones that lapse an
//! approval; another rule's are not, and an output Board cannot read
//! refuses rather than reading as no match.

use serde_json::json;

use super::in_output;

#[test]
fn only_the_paths_a_signing_owner_rule_matched_are_named() {
    let output = json!({"rules": [
        {"rule": "/rules/board/signing-owner", "summary": "s",
         "matched": ["/repos/board/crates/board-plugin/src/sign.rs"]},
        {"rule": "/rules/standards/module-lines", "summary": "m",
         "matched": ["/repos/board/crates/board-plugin-changes/src/round.rs"]},
        {"rule": "/controls/board-app/signing-owner", "summary": "s", "matched": ["/repos/app/a"]},
    ]});
    let named = in_output(&output).unwrap();
    assert_eq!(
        named.into_iter().collect::<Vec<_>>(),
        [
            "/repos/app/a",
            "/repos/board/crates/board-plugin/src/sign.rs"
        ]
    );
    assert!(in_output(&json!({"rules": []})).unwrap().is_empty());
}

#[test]
fn an_output_with_no_rules_or_a_signing_rule_with_no_matched_list_refuses() {
    assert!(in_output(&json!({"controls": []})).is_err());
    let unmatched = json!({"rules": [{"rule": "/rules/board/signing-owner", "summary": "s"}]});
    assert!(in_output(&unmatched).is_err());
    let other = json!({"rules": [{"rule": "/rules/board/other", "summary": "s"}]});
    assert!(in_output(&other).unwrap().is_empty());
}
