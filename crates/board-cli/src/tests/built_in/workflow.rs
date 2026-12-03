//! The workflow plugin through the binary: which workflow `for-skill`
//! prints for a skill, from the board's own copy, the default Board ships,
//! or none, and the warning for a copy that does not read.

use super::*;

/// A board that enables changes, whose type a skill workflow has, and
/// workflow.
fn board() -> Fixture {
    Fixture::enabling(&["changes", "workflow"])
}

/// A `changes/flow/v1` for the skill `name` with one phase whose
/// instruction is `instruction`.
fn copy(name: &str, instruction: &str) -> Value {
    json!({
        "$type": "changes/flow/v1",
        "name": name,
        "summary": format!("The board's own steps for {name}."),
        "stop": {"through": "only"},
        "phases": [{
            "name": "only",
            "agent": "lead",
            "instruction": instruction,
            "checks": [],
        }],
    })
}

/// The default `handoff` workflow Board ships.
fn shipped_handoff() -> Value {
    let text = include_str!("../../../../../plugins/handoff/skills/handoff/workflow.json");
    serde_json::from_str(text).unwrap()
}

impl Fixture {
    /// `workflow.for-skill` for `skill`.
    fn for_skill(&self, skill: &str) -> Value {
        self.call("workflow.for-skill", &["--skill", skill])
    }
}

#[test]
fn for_skill_without_a_board_copy_prints_the_shipped_handoff_workflow() {
    let board = board();
    let output = board.for_skill("handoff");
    assert_eq!(output["skill"], "handoff");
    assert_eq!(output["source"], "shipped");
    assert_eq!(output["workflow"], shipped_handoff());
    assert!(output.get("warning").is_none(), "{output}");
    let block = output["text"].as_str().unwrap();
    assert!(
        block.starts_with("The handoff skill's workflow, shipped with Board."),
        "{block}"
    );
    assert!(
        block.contains("1. worker-hands-off (builder): Hand off now"),
        "{block}"
    );
    assert!(
        block.contains("2. lead-collects (lead): Keep one lead handoff record"),
        "{block}"
    );
    assert!(
        block.contains("`board workflow for-skill --skill handoff`"),
        "{block}"
    );
}

#[test]
fn for_skill_with_a_board_copy_prints_the_copy_and_its_path() {
    let board = board();
    let own = copy("handoff", "Write the owner's own handoff steps.");
    board.write("flows/skills/handoff.json", &own.to_string());
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "/flows/skills/handoff");
    assert_eq!(output["workflow"], own);
    let block = output["text"].as_str().unwrap();
    assert!(
        block.starts_with("The handoff skill's workflow, from /flows/skills/handoff."),
        "{block}"
    );
    assert!(
        block.contains("1. only (lead): Write the owner's own handoff steps."),
        "{block}"
    );
    assert!(
        !block.contains("worker-hands-off"),
        "the copy replaces the default whole"
    );
}

#[test]
fn for_skill_prints_a_copy_for_a_skill_board_does_not_ship_and_none_without_one() {
    let board = board();
    let none = board.for_skill("grilling");
    assert_eq!(
        none,
        json!({"skill": "grilling", "source": "none", "workflow": null, "text": null})
    );
    let own = copy("grilling", "Ask one question at a time.");
    board.write("flows/skills/grilling.json", &own.to_string());
    let output = board.for_skill("grilling");
    assert_eq!(output["source"], "/flows/skills/grilling");
    assert_eq!(output["workflow"], own);
}

#[test]
fn a_copy_that_is_not_a_flow_warns_and_prints_the_default_and_one_that_is_does_not_warn() {
    let board = board();
    let mut broken = copy("handoff", "Steps.");
    broken["phases"] = json!([]);
    board.write("flows/skills/handoff.json", &broken.to_string());
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "shipped");
    assert_eq!(output["workflow"], shipped_handoff());
    assert_eq!(output["warning"]["code"], "workflow::flow::unreadable");
    let message = output["warning"]["message"].as_str().unwrap();
    assert!(message.contains("/flows/skills/handoff"), "{message}");
    let block = output["text"].as_str().unwrap();
    assert!(
        block.starts_with("workflow::flow::unreadable: "),
        "the block names the warning first: {block}"
    );

    let whole = copy("handoff", "Steps.");
    board.write("flows/skills/handoff.json", &whole.to_string());
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "/flows/skills/handoff");
    assert!(output.get("warning").is_none(), "{output}");
}

#[test]
fn a_copy_named_for_another_skill_warns_and_one_named_for_its_skill_does_not() {
    let board = board();
    let other = copy("grilling", "Steps.");
    board.write("flows/skills/handoff.json", &other.to_string());
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "shipped");
    assert_eq!(output["warning"]["code"], "workflow::flow::unreadable");
    let message = output["warning"]["message"].as_str().unwrap();
    assert!(message.contains("grilling"), "{message}");

    let named = copy("handoff", "Steps.");
    board.write("flows/skills/handoff.json", &named.to_string());
    assert_eq!(
        board.for_skill("handoff")["source"],
        "/flows/skills/handoff"
    );
}

#[test]
fn a_skill_with_no_shipped_default_and_a_broken_copy_warns_and_prints_none() {
    let board = board();
    board.write("flows/skills/grilling.json", "{\"not\": \"a flow\"}");
    let output = board.for_skill("grilling");
    assert_eq!(output["source"], "none");
    assert_eq!(output["workflow"], Value::Null);
    assert_eq!(output["warning"]["code"], "workflow::flow::unreadable");
    let block = output["text"].as_str().unwrap();
    assert!(block.starts_with("workflow::flow::unreadable: "), "{block}");
}

#[test]
fn a_copy_in_a_mounted_repository_is_ignored_and_the_same_copy_in_the_board_applies() {
    let board = board();
    let own = copy("handoff", "A mounted repository's steps.");
    let (repository, commit) = repository(
        &["changes"],
        &[("flows/skills/handoff.json", own.to_string())],
    );
    mount(&board, "repos/other.json", &repository, commit);
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "shipped");
    assert!(output.get("warning").is_none(), "{output}");

    board.write("flows/skills/handoff.json", &own.to_string());
    assert_eq!(
        board.for_skill("handoff")["source"],
        "/flows/skills/handoff"
    );
}

#[test]
fn the_json_output_put_back_as_the_board_copy_reads_back_as_that_copy() {
    // `board put` takes the logical path, which leaves out `.json`.
    let board = board();
    let mut workflow = board.for_skill("handoff")["workflow"].clone();
    workflow["phases"][0]["instruction"] = json!("Push, record state and send one line.");
    let put = board.run_with(&["put", "/flows/skills/handoff"], &workflow.to_string());
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "/flows/skills/handoff");
    assert_eq!(output["workflow"], workflow);
}

#[test]
fn for_skill_answers_from_a_warm_index_as_from_a_cold_one_after_a_copy_lands() {
    let board = board();
    let before = board.answer("workflow.for-skill", &["--skill", "handoff"], false);
    board.write(
        "flows/skills/handoff.json",
        &copy("handoff", "Steps.").to_string(),
    );
    let warm = board.answer("workflow.for-skill", &["--skill", "handoff"], false);
    assert_ne!(warm, before, "the copy is seen");
    let cold = board.answer("workflow.for-skill", &["--skill", "handoff"], true);
    assert_eq!(warm, cold);
}
