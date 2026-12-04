//! The workflow plugin through the binary: which workflow `for-skill`
//! prints for a skill, from the board's own copy, the default Board ships,
//! or none, the warning for a copy that does not read or sits at the
//! wrong path, and the block's word count against the mod's cap.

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
    assert!(output.get("warnings").is_none(), "{output}");
    let block = output["text"].as_str().unwrap();
    assert!(
        block.starts_with(
            "The handoff skill's workflow, shipped with Board. Do the phase whose agent is your \
             role: `builder` for a worker and `lead` for the lead."
        ),
        "{block}"
    );
    assert!(!block.contains("in order"), "{block}");
    let words = output["words"].as_u64().unwrap();
    assert_eq!(words, block.split_whitespace().count() as u64);
    assert!(
        words <= 680,
        "the shipped block stays below the near-limit warning: {words}"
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
        json!({"skill": "grilling", "source": "none", "workflow": null, "text": null, "words": null})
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
    assert_eq!(output["warnings"][0]["code"], "workflow::flow::unreadable");
    let message = output["warnings"][0]["message"].as_str().unwrap();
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
    assert!(output.get("warnings").is_none(), "{output}");
}

#[test]
fn a_copy_named_for_another_skill_warns_and_one_named_for_its_skill_does_not() {
    let board = board();
    let other = copy("grilling", "Steps.");
    board.write("flows/skills/handoff.json", &other.to_string());
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "shipped");
    assert_eq!(output["warnings"][0]["code"], "workflow::flow::unreadable");
    let message = output["warnings"][0]["message"].as_str().unwrap();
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
    assert_eq!(output["warnings"][0]["code"], "workflow::flow::unreadable");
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
    assert!(output.get("warnings").is_none(), "{output}");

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

#[test]
fn a_copy_put_at_the_json_path_warns_naming_the_right_path_and_one_at_the_right_path_is_read() {
    let board = board();
    let own = copy("handoff", "The owner's steps.");
    let put = board.run_with(&["put", "/flows/skills/handoff.json"], &own.to_string());
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "shipped");
    assert_eq!(output["warnings"][0]["code"], "workflow::flow::unreadable");
    let message = output["warnings"][0]["message"].as_str().unwrap();
    assert!(
        message.starts_with("/flows/skills/handoff.json is not read"),
        "{message}"
    );
    assert!(
        message.contains("`board put /flows/skills/handoff`"),
        "names the right path: {message}"
    );
    let block = output["text"].as_str().unwrap();
    assert!(
        block.starts_with("workflow::flow::unreadable: /flows/skills/handoff.json"),
        "{block}"
    );

    let put = board.run_with(&["put", "/flows/skills/handoff"], &own.to_string());
    assert_eq!(put.code, 0, "{}", text(&put.stderr));
    let removed = board.run(&["rm", "/flows/skills/handoff.json"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    assert!(
        board
            .read("flows/skills/handoff.json")
            .contains("The owner's steps."),
        "the good copy stays"
    );
    let output = board.for_skill("handoff");
    assert_eq!(output["source"], "/flows/skills/handoff");
    assert_eq!(output["workflow"], own);
    assert!(output.get("warnings").is_none(), "{output}");
}

/// A copy of `handoff` whose one instruction holds `words` words.
fn copy_of_words(words: usize) -> Value {
    let instruction = vec!["step"; words].join(" ");
    copy("handoff", &instruction)
}

#[test]
fn a_block_past_85_percent_of_the_cap_warns_near_and_one_below_does_not() {
    let board = board();
    board.write("flows/skills/handoff.json", &copy_of_words(600).to_string());
    let below = board.for_skill("handoff");
    assert_eq!(below["source"], "/flows/skills/handoff");
    let words = below["words"].as_u64().unwrap();
    assert!((600..680).contains(&words), "{words}");
    assert!(below.get("warnings").is_none(), "{below}");

    board.write("flows/skills/handoff.json", &copy_of_words(650).to_string());
    let near = board.for_skill("handoff");
    assert_eq!(near["source"], "/flows/skills/handoff");
    let words = near["words"].as_u64().unwrap();
    assert!((681..=800).contains(&words), "{words}");
    let block = near["text"].as_str().unwrap();
    assert_eq!(words, block.split_whitespace().count() as u64);
    assert_eq!(near["warnings"][0]["code"], "workflow::block::near_limit");
    let message = near["warnings"][0]["message"].as_str().unwrap();
    assert!(message.contains(&format!("{words} words")), "{message}");
    assert!(message.contains("800"), "{message}");
    assert!(
        message.contains("Shorten"),
        "names the next step: {message}"
    );
    let block = near["text"].as_str().unwrap();
    assert!(
        block.starts_with("workflow::block::near_limit: "),
        "{block}"
    );
}

#[test]
fn a_block_past_the_cap_warns_that_the_mod_cuts_it_and_one_at_the_cap_does_not() {
    let board = board();
    board.write("flows/skills/handoff.json", &copy_of_words(900).to_string());
    let over = board.for_skill("handoff");
    assert!(over["words"].as_u64().unwrap() > 800, "{over}");
    assert_eq!(over["warnings"][0]["code"], "workflow::block::over_limit");
    let message = over["warnings"][0]["message"].as_str().unwrap();
    assert!(message.contains("cuts"), "{message}");
    assert!(
        message.contains("Shorten"),
        "names the next step: {message}"
    );

    board.write("flows/skills/handoff.json", &copy_of_words(650).to_string());
    let within = board.for_skill("handoff");
    assert!(within["words"].as_u64().unwrap() <= 800, "{within}");
    assert_eq!(within["warnings"][0]["code"], "workflow::block::near_limit");
}

/// The words of `output`'s block that are not a warning's line.
fn step_words(output: &Value) -> usize {
    (output["text"].as_str().unwrap().lines())
        .filter(|line| !line.starts_with("workflow::"))
        .map(|line| line.split_whitespace().count())
        .sum()
}

#[test]
fn steps_under_the_cap_with_a_warning_line_that_takes_the_block_past_it_warn_over() {
    let board = board();
    board.write("flows/skills/handoff.json", &copy_of_words(733).to_string());
    board.write(
        "flows/skills/handoff.json.json",
        &copy("handoff", "Misplaced.").to_string(),
    );
    let over = board.for_skill("handoff");
    assert_eq!(over["source"], "/flows/skills/handoff");
    let steps = step_words(&over);
    assert!((780..800).contains(&steps), "{steps}");
    let words = over["words"].as_u64().unwrap();
    let block = over["text"].as_str().unwrap();
    assert_eq!(words, block.split_whitespace().count() as u64, "{block}");
    assert!(words > 800, "{words}");
    let codes: Vec<&Value> = (over["warnings"].as_array().unwrap().iter())
        .map(|warning| &warning["code"])
        .collect();
    assert_eq!(
        codes,
        [
            &json!("workflow::flow::unreadable"),
            &json!("workflow::block::over_limit")
        ]
    );
    let message = over["warnings"][1]["message"].as_str().unwrap();
    assert!(message.contains(&format!("{words} words")), "{message}");
}

#[test]
fn steps_near_the_cap_warn_near_alone_and_over_once_a_misplaced_copy_adds_its_line() {
    let board = board();
    board.write("flows/skills/handoff.json", &copy_of_words(680).to_string());
    let near = board.for_skill("handoff");
    let words = near["words"].as_u64().unwrap();
    assert!(words <= 800, "{words}");
    assert_eq!(
        words,
        near["text"].as_str().unwrap().split_whitespace().count() as u64
    );
    assert_eq!(near["warnings"][0]["code"], "workflow::block::near_limit");

    board.write(
        "flows/skills/handoff.json.json",
        &copy("handoff", "Misplaced.").to_string(),
    );
    let over = board.for_skill("handoff");
    assert_eq!(step_words(&over), step_words(&near));
    let words = over["words"].as_u64().unwrap();
    assert!(words > 800, "{words}");
    assert_eq!(
        words,
        over["text"].as_str().unwrap().split_whitespace().count() as u64
    );
    assert_eq!(over["warnings"][1]["code"], "workflow::block::over_limit");
}

#[test]
fn the_shipped_worker_phase_says_where_the_line_goes_with_no_lead() {
    let workflow = shipped_handoff();
    let worker = workflow["phases"][0]["instruction"].as_str().unwrap();
    assert!(
        worker.contains("When no lead exists, such as a session that works alone, give the line to the person who started the session."),
        "{worker}"
    );
}
