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
