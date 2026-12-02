//! The owner's answer 17ba closes the copy route: while the owner's
//! signed-rounds file lists any board, `github merge` reads signed rounds on
//! in every board, so a board the file does not list, such as a copy or
//! clone of a listed one, cannot merge on a labelled approval. With no
//! board listed, merge reads the gate as before.

use super::desk::Desk;
use super::merge::{CHANGE, HEAD, TESTED, change, merging};
use super::*;

/// A change in plan in the desk's personal board whose plan stores data,
/// so its owner-approval check applies, with the owner's labelled decision
/// approving the plan attached: it counts only while signed rounds are off.
fn labelled() -> Desk {
    let desk = Desk::new();
    let enabled = desk.run_in(desk.personal.workdir(), &["plugin", "enable", "plans"], &[]);
    assert_eq!(enabled.code, 0, "{}", text(&enabled.stderr));
    change(&desk, "plan", HEAD, TESTED);
    let mut plan = desk.record("/changes/lever/plans/1").unwrap();
    plan["answers"] = json!({"ux": "none", "data": "stored", "lifecycle": "none"});
    desk.write("changes/lever/plans/1.json", &plan.to_string());
    let approval = json!({
        "$type": "plans/decision/v1",
        "decision": "Approve the plan.",
        "why": "Seen.",
        "decided": "2026-11-01T10:00:00Z",
        "by": {"person": "pat"},
        "refs": [CHANGE],
        "decides": "/changes/lever/plans/1",
    });
    desk.write("decisions/plan.json", &approval.to_string());
    let attach = [
        "call",
        "changes.attach",
        "--path",
        CHANGE,
        "--ref",
        "/decisions/plan",
    ];
    let attached = desk.run_in(desk.personal.workdir(), &attach, &[]);
    assert_eq!(attached.code, 0, "{}", text(&attached.stderr));
    desk
}

/// The owner-approval check `changes next` shows in the
/// personal board.
fn approval(desk: &Desk) -> Value {
    let ran = desk.run_in(
        desk.personal.workdir(),
        &["--json", "call", "changes.next", "--path", CHANGE],
        &[],
    );
    let document = json(&ran);
    assert_eq!(ran.code, 0, "{document}");
    let gate = document["data"]["output"]["gate"]
        .as_array()
        .unwrap()
        .clone();
    (gate.into_iter())
        .find(|each| each["check"] == "owner-approval")
        .unwrap()
        .clone()
}

/// The blocking checks a refused `github merge` of the change names.
fn missing_at_merge(desk: &Desk) -> Value {
    let (ran, document) = desk.call(
        "merge",
        &merging("Add a lever", "Levers lift.", &["--change", CHANGE]),
    );
    assert_eq!(ran.code, 1, "{document}");
    assert_eq!(document["code"], "github::merge::gate", "{document}");
    document["fields"]["missing"].clone()
}

#[test]
fn while_any_board_is_listed_merge_reads_an_unlisted_board_on_and_with_none_listed_it_reads_it_off()
{
    let desk = labelled();
    // The checkout the board mounts is another repository with its own
    // root and git directory, as a listed board beside this one is.
    desk.list_boards(&[&desk.checkout()]);
    assert_eq!(approval(&desk)["status"], "pass", "{}", approval(&desk));
    let missing = missing_at_merge(&desk);
    assert!(
        missing
            .as_array()
            .unwrap()
            .contains(&json!("owner-approval")),
        "{missing}"
    );
    assert_eq!(desk.gh_calls(), 0);
    let twin = labelled();
    twin.list_boards(&[]);
    assert_eq!(approval(&twin)["status"], "pass", "{}", approval(&twin));
    let missing = missing_at_merge(&twin);
    assert!(
        !missing
            .as_array()
            .unwrap()
            .contains(&json!("owner-approval")),
        "{missing}"
    );
}
