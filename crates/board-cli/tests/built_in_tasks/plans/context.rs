//! `--context` selects the questions whose refs name a record, and those
//! stored under its folder.

use super::*;

/// A `plans/question/v2` asked by a person, with `refs`.
pub(super) fn about(refs: &[&str]) -> String {
    open(&json!({"$type": "plans/question/v2", "refs": refs}))
}

#[test]
fn open_waiting_and_sweep_take_the_questions_whose_refs_name_the_context() {
    let board = Fixture::enabling(&["plans", "changes"]);
    let (library, commit) = repository(&[], &[("docs/a.md", "# A\n".to_owned())]);
    mount(&board, "repos/board.json", &library, commit);
    let ended = json!({"$type": "changes/change/v1", "title": "c", "mount": "/", "phase": "done"});
    let blocked = |refs: &[&str]| {
        open(&json!({"$type": "plans/question/v2", "refs": refs, "blocks": "/changes/c"}))
    };
    board
        .write("changes/c.json", &ended.to_string())
        .write("projects/a.md", "# A\n")
        .write("projects/a/questions/old.json", &open(&json!({})))
        .write("questions/repo.json", &blocked(&["/repos/board"]))
        .write("questions/a.json", &blocked(&["/projects/a.md"]))
        .write("questions/folder.json", &about(&["/projects/a"]))
        .write(
            "questions/both.json",
            &about(&["/projects/a.md", "/repos/board"]),
        );
    for (context, expected, ends) in [
        (
            "/repos/board",
            &["/questions/both", "/questions/repo"][..],
            "/questions/repo",
        ),
        (
            "/projects/a",
            &[
                "/projects/a/questions/old",
                "/questions/a",
                "/questions/both",
                "/questions/folder",
            ],
            "/questions/a",
        ),
    ] {
        for context in [context.to_owned(), format!("{context}/")] {
            let (mut paths, output) = listed(&board, &["--context", &context]);
            paths.sort();
            assert_eq!(paths, expected, "{context}");
            assert_eq!(output["total"], expected.len());
            let waiting = board.call("plans.waiting", &["--context", &context]);
            assert_eq!(waiting["total"], expected.len(), "{context}");
            let swept = board.call("plans.sweep", &["--context", &context]);
            assert_eq!(swept["total"], 1, "{swept}");
            assert_eq!(swept["withdrawn"][0]["path"], ends);
        }
    }
    let file = listed(&board, &["--context", "/projects/a.md"]).0;
    assert_eq!(file, listed(&board, &["--context", "/projects/a"]).0);
    assert_eq!(listed(&board, &[]).0.len(), 5);
    assert_eq!(listed(&board, &["--context", "/"]).0.len(), 5);
}

/// The questions of a mounted board are found by what their refs name
/// there, and by the folder that holds them.
#[test]
fn a_mounted_questions_refs_are_read_from_its_own_board() {
    let board = board();
    let files = [
        ("projects/a.md", "# A\n".to_owned()),
        ("projects/b.md", "# B\n".to_owned()),
        ("questions/a.json", about(&["/projects/a.md"])),
        ("questions/b.json", about(&["/projects/b.md"])),
    ];
    let (library, commit) = repository(&["plans"], &files);
    mount(&board, "lib.json", &library, commit);
    board
        .write("projects/a.md", "# Another A\n")
        .write("questions/root.json", &about(&["/lib/projects/a.md"]))
        .write("questions/own.json", &about(&["/projects/a.md"]));
    let at = |context: &str| listed(&board, &["--context", context]).0;
    assert_eq!(
        at("/lib/projects/a"),
        ["/lib/questions/a", "/questions/root"]
    );
    assert_eq!(at("/projects/a"), ["/questions/own"]);
    assert_eq!(at("/lib"), ["/lib/questions/a", "/lib/questions/b"]);
}

#[test]
fn a_context_that_names_nothing_is_refused_and_its_twin_with_no_question_lists_none() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    for call in ["plans.open", "plans.waiting", "plans.sweep"] {
        let refused = board.refusal(call, &["--context", "/projects/gone"]);
        assert_eq!(
            refused["fields"]["code"], "board::path::not_found",
            "{refused}"
        );
        let output = board.call(call, &["--context", "/projects/a"]);
        assert_eq!(output["total"], 0, "{output}");
    }
}

/// `path` is gone from the three inputs that `context` replaces.
#[test]
fn an_input_with_a_path_is_refused_and_its_twin_with_a_context_is_admitted() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    for call in ["plans.open", "plans.waiting", "plans.sweep"] {
        let arguments = ["--json", "call", call, "--stdin"];
        let refused = board.run_with(&arguments, r#"{"path": "/projects/a"}"#);
        assert_eq!(json(&refused)["code"], "board::plugin::bad_input");
        let twin = board.run_with(&arguments, r#"{"context": "/projects/a"}"#);
        assert_eq!(twin.code, 0, "{}", text(&twin.stdout));
    }
}
