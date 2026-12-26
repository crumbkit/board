//! `--by` selects the open questions that one session asked or joined.

use super::*;

const MINE: &str = "local_9ba41ad4";

/// A `plans/question/v2` about `refs`, asked by `by`, joined by `also`.
fn asked(refs: &[&str], by: &Value, also: &Value) -> String {
    open(&json!({"$type": "plans/question/v2", "refs": refs, "by": by, "also_by": also}))
}

/// A board with a question this session asked, one it joined, one another
/// session asked, and one whose agent is named as this session's id.
fn by_board() -> Fixture {
    let board = board();
    let mine = json!({"session": MINE, "program": "claude-code", "agent": "builder"});
    let other = json!({"session": "local_0a1b"});
    board
        .write("projects/a.md", "# A\n")
        .write("projects/b.md", "# B\n")
        .write(
            "questions/own.json",
            &asked(&["/projects/a.md"], &mine, &json!([])),
        )
        .write(
            "questions/joined.json",
            &asked(
                &["/projects/b.md"],
                &other,
                &json!([{"program": "codex", "agent": "x"}, {"session": MINE}]),
            ),
        )
        .write(
            "questions/other.json",
            &asked(
                &["/projects/a.md"],
                &other,
                &json!([{"session": "local_0c2d"}]),
            ),
        )
        .write(
            "questions/named.json",
            &asked(
                &["/projects/a.md"],
                &json!({"program": "codex", "agent": MINE}),
                &json!([{"agent": MINE}]),
            ),
        );
    board
}

#[test]
fn open_by_lists_only_the_questions_whose_by_or_also_by_names_the_session() {
    let board = by_board();
    for (session, expected) in [
        (MINE, &["/questions/joined", "/questions/own"][..]),
        ("local_0c2d", &["/questions/other"]),
        ("local_0a1b", &["/questions/joined", "/questions/other"]),
        ("local_dead", &[]),
    ] {
        let (mut paths, output) = listed(&board, &["--by", session]);
        paths.sort();
        assert_eq!(paths, expected, "{session}");
        assert_eq!(output["total"], expected.len(), "{session}");
        assert_eq!(output["truncated"], false, "{session}");
    }
    let (_, every) = listed(&board, &[]);
    assert_eq!(every["total"], 4);
}

#[test]
fn open_by_combines_with_context_and_limit_and_counts_the_filtered_set() {
    let board = by_board();
    let (paths, output) = listed(&board, &["--by", MINE, "--context", "/projects/a"]);
    assert_eq!(paths, ["/questions/own"]);
    assert_eq!(output["total"], 1);
    let (paths, output) = listed(&board, &["--by", MINE, "--limit", "1"]);
    assert_eq!(paths.len(), 1);
    assert_eq!(
        (&output["total"], &output["truncated"]),
        (&json!(2), &json!(true))
    );
}

#[test]
fn open_by_refuses_what_is_no_local_session_id_and_takes_one_that_is() {
    let board = by_board();
    for bad in ["local_", "ana", "9ba41ad4", "local_9BA41AD4"] {
        let refused = board.refusal("plans.open", &["--by", bad]);
        assert_eq!(
            refused["code"], "board::plugin::bad_input",
            "{bad}: {refused}"
        );
    }
    let (paths, _) = listed(&board, &["--by", "local_9ba41ad4"]);
    assert_eq!(paths.len(), 2);
}

/// Each capability that takes `agent`, with the other inputs it requires.
const AGENT_CAPABILITIES: [(&str, &[&str]); 10] = [
    (
        "plans.ask",
        &["--question", "Which way?", "--refs", "/projects/a.md"],
    ),
    (
        "plans.answer",
        &["--path", "/questions/own", "--option", "a"],
    ),
    (
        "plans.decide",
        &[
            "--decision",
            "Do it.",
            "--why",
            "It is needed.",
            "--refs",
            "/projects/a.md",
        ],
    ),
    (
        "workflow.approve",
        &[
            "--change",
            "/changes/c",
            "--plan",
            "/changes/c/plan.md",
            "--through",
            "build",
            "--words",
            "Yes.",
            "--after",
            "none",
        ],
    ),
    (
        "workflow.withdraw",
        &["--change", "/changes/c", "--why", "No.", "--after", "none"],
    ),
    (
        "workflow.release",
        &["--change", "/changes/c", "--why", "Go.", "--after", "none"],
    ),
    (
        "workflow.reopen-approval",
        &[
            "--change",
            "/changes/c",
            "--reverses",
            "/changes/c/approvals/a",
            "--why",
            "Again.",
            "--after",
            "none",
        ],
    ),
    ("tasks.available", &[]),
    ("tasks.claim", &["--path", "/tasks/t"]),
    ("handoff.write", &["--title", "State", "--body", "Done."]),
];

/// Whether the `--json` output of a call names `/agent` as a fault of its
/// input.
fn names_agent(output: &Value) -> bool {
    let fields = &output["fields"];
    fields["pointer"] == "/agent"
        || (fields["faults"].as_array().into_iter().flatten())
            .any(|fault| fault["pointer"] == "/agent")
}

/// Each capability in `capabilities` refuses an agent's name that holds a
/// right-to-left override, a bell, a zero-width joiner or nothing, or one
/// over 4,096 characters, as bad input at `agent`. The same name without
/// the character, and one of exactly 4,096 characters, pass the input check.
///
/// Each test below takes two entries of [`AGENT_CAPABILITIES`], so that each
/// stays well below the 45 seconds the slow lane allows a test. Each takes
/// the array apart with a pattern that names all ten places, so that a new
/// entry does not compile until every pattern names it.
fn assert_refuses_a_hidden_character_and_admits_its_twin(capabilities: [(&str, &[&str]); 2]) {
    let board = Fixture::enabling(&["plans", "workflow", "tasks", "handoff"]);
    board.write("projects/a.md", "# A\n");
    let (longest, over) = ("a".repeat(4096), "a".repeat(4097));
    let pairs = [
        ("x\u{202e}name", "x name"),
        ("night\u{7}ly", "nightly"),
        ("lead\u{200d}", "lead"),
        ("", "a"),
        (over.as_str(), longest.as_str()),
    ];
    for (capability, flags) in capabilities {
        for (refused, admitted) in pairs {
            let call = |agent: &str| {
                let arguments: Vec<&str> = (["--json", "call", capability].into_iter())
                    .chain(flags.iter().copied())
                    .chain(["--agent", agent])
                    .collect();
                json(&board.run(&arguments))
            };
            let refusal = call(refused);
            assert_eq!(
                refusal["code"], "board::plugin::bad_input",
                "{capability} {refused:?}: {refusal}"
            );
            assert!(names_agent(&refusal), "{capability} {refused:?}: {refusal}");
            let twin = call(admitted);
            assert!(!names_agent(&twin), "{capability} {admitted:?}: {twin}");
        }
    }
}

#[test]
fn asking_and_answering_refuse_an_agent_name_with_a_hidden_character_and_admit_its_twin() {
    let [ask, answer, _, _, _, _, _, _, _, _] = AGENT_CAPABILITIES;
    assert_refuses_a_hidden_character_and_admits_its_twin([ask, answer]);
}

#[test]
fn deciding_and_approving_refuse_an_agent_name_with_a_hidden_character_and_admit_its_twin() {
    let [_, _, decide, approve, _, _, _, _, _, _] = AGENT_CAPABILITIES;
    assert_refuses_a_hidden_character_and_admits_its_twin([decide, approve]);
}

#[test]
fn withdrawing_and_releasing_refuse_an_agent_name_with_a_hidden_character_and_admit_its_twin() {
    let [_, _, _, _, withdraw, release, _, _, _, _] = AGENT_CAPABILITIES;
    assert_refuses_a_hidden_character_and_admits_its_twin([withdraw, release]);
}

#[test]
fn reopening_and_listing_tasks_refuse_an_agent_name_with_a_hidden_character_and_admit_its_twin() {
    let [_, _, _, _, _, _, reopen, available, _, _] = AGENT_CAPABILITIES;
    assert_refuses_a_hidden_character_and_admits_its_twin([reopen, available]);
}

#[test]
fn claiming_and_handing_off_refuse_an_agent_name_with_a_hidden_character_and_admit_its_twin() {
    let [_, _, _, _, _, _, _, _, claim, handoff] = AGENT_CAPABILITIES;
    assert_refuses_a_hidden_character_and_admits_its_twin([claim, handoff]);
}
