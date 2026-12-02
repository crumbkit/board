//! The approving option's typed fields and words, and mockup version records.

use serde_json::json;

use super::{options, version_record};

/// The approving option approves the current revision and concerns the
/// records it is given, in typed fields; the revising option approves
/// and concerns nothing.
#[test]
fn the_approving_option_approves_the_revision_and_concerns_its_refs_and_revising_names_none() {
    let records = ["/changes/t/understanding/data".to_owned()];
    let named = ["https://claude.ai/artifact/m1 version v2".to_owned()];
    let refs = [records[0].clone(), "/artifacts/m1/versions/v2".to_owned()];
    let plan = "/changes/t/plans/2";
    let (approve, revise) = options("/changes/t", plan, false, &records, &named, &refs);
    assert_eq!(approve["approves"], json!(plan));
    assert_eq!(approve["refs"], json!(refs));
    assert_eq!(revise.get("approves"), None);
    assert_eq!(revise.get("refs"), None);
    let (bare, _) = options("/changes/t", plan, false, &[], &[], &[]);
    assert_eq!(
        bare["text"],
        json!("Approve /changes/t as planned in /changes/t/plans/2.")
    );
}

/// A mockup's version record is the artifact's id with the named
/// version, or the version path itself; a mockup with no version, or
/// a URL with no id, has none.
#[test]
fn a_mockup_with_a_version_names_its_version_record_and_one_without_names_none() {
    let cases = [
        (
            "https://claude.ai/artifact/m1",
            Some("v2"),
            Some("/artifacts/m1/versions/v2"),
        ),
        (
            "https://claude.ai/artifact/m1?x=1",
            Some("v2"),
            Some("/artifacts/m1/versions/v2"),
        ),
        (
            "/artifacts/m1",
            Some("v2"),
            Some("/artifacts/m1/versions/v2"),
        ),
        (
            "/artifacts/m1/versions/v7",
            None,
            Some("/artifacts/m1/versions/v7"),
        ),
        ("https://claude.ai/artifact/m1", None, None),
        ("https://claude.ai/", Some("v2"), None),
    ];
    for (mockup, version, record) in cases {
        assert_eq!(
            version_record(mockup, version).as_deref(),
            record,
            "{mockup}"
        );
    }
}

/// The approving option of a plan that loosens a gate names its Gate
/// changes section; the twin that loosens none does not.
#[test]
fn the_approving_option_of_a_loosening_names_its_gate_changes_section() {
    let plan = "/changes/t/plans/2";
    let (loosening, _) = options("/changes/t", plan, true, &[], &[], &[]);
    assert_eq!(
        loosening["text"],
        json!(
            "Approve /changes/t as planned in /changes/t/plans/2, including the gate loosening \
             its Gate changes section describes."
        )
    );
    let (unchanged, _) = options("/changes/t", plan, false, &[], &[], &[]);
    assert!(!unchanged["text"].as_str().unwrap().contains("Gate changes"));
}
