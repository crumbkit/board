//! `plans.answer` and `plans.withdraw`: where an answer is written, what
//! each refuses, and what a repeated or a different answer does.

use super::*;

const Q: &str = "/projects/a/questions/q";

fn options() -> Value {
    json!([{"id": "a", "text": "Go."}, {"id": "b", "text": "Stay."}])
}

fn stored(board: &Fixture, path: &str) -> Value {
    serde_json::from_str(&board.read(&format!("{}.json", &path[1..]))).unwrap()
}

/// A question at the board's own `/questions/` is answered at `/answers/`,
/// and one under a project's folder beside it.
#[test]
fn an_answer_is_written_beside_its_question_with_every_author_it_is_given() {
    let board = board();
    for (question, answer) in [
        ("/questions/q", "/answers/q"),
        (Q, "/projects/a/answers/q"),
        ("/questions/questions/q", "/questions/answers/q"),
    ] {
        board.write(
            &format!("{}.json", &question[1..]),
            &open(&json!({"options": options()})),
        );
        let output = board.call(
            "plans.answer",
            &[
                "--path",
                question,
                "--option",
                "a",
                "--words",
                "Yes, go.",
                "--session",
                "local_0a1b",
                "--person",
                "ana",
                "--program",
                "codex",
                "--agent",
                "lane 1",
            ],
        );
        let record = stored(&board, answer);
        assert_eq!(
            record,
            json!({
                "$type": "plans/answer/v2",
                "question": question,
                "choice": "a",
                "words": "Yes, go.",
                "answered": output["answered"],
                "by": {"session": "local_0a1b", "person": "ana", "program": "codex", "agent": "lane 1"},
            })
        );
        assert_eq!(
            output,
            json!({"answer": answer, "question": question, "choice": "a", "words": "Yes, go.",
                "answered": record["answered"]})
        );
        assert_eq!(board.checked(answer), codes(&[(answer, None)]));
    }
    assert_eq!(listed(&board, &[]).0, Vec::<String>::new());
}

/// `by` is left out when no flag names the author, and a blank agent is
/// refused before anything is stored.
#[test]
fn an_answer_with_no_author_flag_holds_no_by_and_one_with_a_blank_agent_is_refused() {
    let board = board();
    board.write(
        "projects/a/questions/q.json",
        &open(&json!({"options": options()})),
    );
    let refused = json(&board.run(&[
        "--json",
        "call",
        "plans.answer",
        "--path",
        Q,
        "--option",
        "a",
        "--agent",
        " ",
    ]));
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    assert!(
        !(board.board.workdir())
            .join("projects/a/answers/q.json")
            .exists()
    );
    board.call("plans.answer", &["--path", Q, "--option", "a"]);
    assert_eq!(stored(&board, "/projects/a/answers/q").get("by"), None);
}

/// `none` that chooses no option stores no `choice` and needs words, and
/// an option whose id is `none` is chosen as any other.
#[test]
fn none_chooses_no_option_unless_the_question_offers_an_option_named_none() {
    let offered = json!([{"id": "none", "text": "Neither; drop it."}]);
    let answered = |options: &Value, words: &[&str]| {
        let board = board();
        board.write(
            "projects/a/questions/q.json",
            &open(&json!({"options": options})),
        );
        let flags = [&["--path", Q, "--option", "none"][..], words].concat();
        let output = board.run(&[&["--json", "call", "plans.answer"][..], &flags].concat());
        let output = json(&output);
        let held = board
            .board
            .workdir()
            .join("projects/a/answers/q.json")
            .exists();
        (
            output,
            held.then(|| stored(&board, "/projects/a/answers/q")),
        )
    };
    let (refused, record) = answered(&options(), &[]);
    assert_eq!(refused["code"], "plans::answer::words_needed", "{refused}");
    assert_eq!(record, None);
    let (output, record) = answered(&options(), &["--words", "Both."]);
    assert_eq!(output["data"]["output"]["choice"], "none");
    assert_eq!(record.unwrap().get("choice"), None);
    let (output, record) = answered(&offered, &[]);
    assert_eq!(output["data"]["output"]["words"], "Neither; drop it.");
    assert_eq!(record.unwrap()["choice"], "none");
}

#[test]
fn answer_and_withdraw_refuse_what_is_no_open_question_and_write_nothing() {
    let board = board();
    board
        .write(
            "projects/a/questions/q.json",
            &open(&json!({"options": options()})),
        )
        .write("projects/a/notes/q.json", &open(&json!({})))
        .write("projects/a/questions/decision.json", &decision(&json!({})))
        .write("projects/a/questions/text.md", "No record.\n")
        .write(
            "projects/a/questions/gone.json",
            &question("withdrawn", "2026-10-01T09:00:00Z", &json!({})),
        )
        .write("projects/a/questions/elsewhere.json", &open(&json!({})))
        .write(
            "projects/a/answers/other.json",
            &answer("/projects/a/questions/elsewhere", &json!({})),
        );
    board.committing();
    let head = board.head();
    for (path, reason, names) in [
        (
            "/projects/a/notes/q",
            "not_a_question_path",
            "/projects/a/notes/q",
        ),
        ("/projects/a/questions", "not_a_question_path", "questions"),
        (
            "/projects/a/questions/missing",
            "no_question",
            "nothing at /projects/a/questions/missing",
        ),
        (
            "/projects/a/questions/decision",
            "no_question",
            "plans/decision/v1",
        ),
        (
            "/projects/a/questions/text.md",
            "no_question",
            "/projects/a/questions/text.md",
        ),
        ("/projects/a/questions/gone", "not_open", "withdrawn"),
        (
            "/projects/a/questions/elsewhere",
            "already_answered",
            "/projects/a/answers/other",
        ),
    ] {
        for (call, flags) in [
            ("answer", ["--option", "none", "--words", "Both."]),
            ("withdraw", ["--reason", "Stale.", "--path", path]),
        ] {
            let flags: Vec<&str> = match call {
                "answer" => [&["--path", path][..], &flags].concat(),
                _ => flags.to_vec(),
            };
            let refused = board.refusal(&format!("plans.{call}"), &flags);
            assert_eq!(
                refused["code"],
                format!("plans::{call}::{reason}"),
                "{path}: {refused}"
            );
            assert_eq!(refused["fields"]["path"], path, "{refused}");
            assert!(
                refused["message"].as_str().unwrap().contains(names),
                "{refused}"
            );
            assert!(!refused["recovery"].is_null(), "{refused}");
        }
    }
    assert_eq!(board.head(), head, "nothing was written");
    board.call("plans.answer", &["--path", Q, "--option", "a"]);
    assert_ne!(board.head(), head);
}

/// Repeating an answer with an author the stored one lacks records that
/// author in place and nothing else; a repeat that names no new field, and
/// one that names another author for a field it holds, write nothing.
#[test]
fn a_repeated_answer_adds_the_authors_the_stored_one_lacks() {
    let board = board();
    board.write(
        "projects/a/questions/q.json",
        &open(&json!({"options": options()})),
    );
    board.committing();
    let first = ["--path", Q, "--option", "b"];
    board.call("plans.answer", &first);
    board.call(
        "plans.answer",
        &["--path", Q, "--option", "a", "--session", "local_0a1b"],
    );
    let before = stored(&board, "/projects/a/answers/q");
    let repeat = |author: &[&str]| {
        let flags = [&["--path", Q, "--option", "a"][..], author].concat();
        board.call("plans.answer", &flags)
    };
    let added = repeat(&["--person", "ana"]);
    assert_eq!(
        added,
        json!({
            "outcome": "by_added",
            "answer": "/projects/a/answers/q",
            "question": Q,
            "choice": "a",
            "words": "Go.",
            "answered": before["answered"],
            "line": "already answered: /projects/a/questions/q has this answer at \
                     /projects/a/answers/q, whose by now names person ana",
        })
    );
    let mut expected = before;
    expected["by"] = json!({"session": "local_0a1b", "person": "ana"});
    assert_eq!(stored(&board, "/projects/a/answers/q"), expected);
    let head = board.head();
    for author in [&[][..], &["--person", "ana"], &["--person", "ben"]] {
        assert_eq!(repeat(author)["outcome"], "already_answered", "{author:?}");
    }
    assert_eq!(board.head(), head, "nothing more was written");
    assert_eq!(stored(&board, "/projects/a/answers/q"), expected);
}

/// An answer that replaces another keeps it whole in `earlier`, with its
/// time in UTC.
#[test]
fn a_replaced_answer_keeps_its_fields_and_its_time_in_utc() {
    for (written, kept) in [
        ("2026-11-04T20:00:00+01:00", "2026-11-04T19:00:00Z"),
        ("2026-11-04T20:00:00.5Z", "2026-11-04T20:00:00.5Z"),
    ] {
        let board = board();
        let fields = json!({"choice": "b", "words": "Stay.", "answered": written,
            "by": {"person": "ana"}, "written_by": "plans/pane-answer"});
        board
            .write(
                "projects/a/questions/q.json",
                &open(&json!({"options": options()})),
            )
            .write("projects/a/answers/q.json", &answer(Q, &fields));
        board.call("plans.answer", &["--path", Q, "--option", "a"]);
        let record = stored(&board, "/projects/a/answers/q");
        assert_eq!(record["$type"], "plans/answer/v2");
        assert_eq!(
            record["earlier"],
            json!([{"choice": "b", "words": "Stay.", "answered": kept,
                "by": {"person": "ana"}, "written_by": "plans/pane-answer"}])
        );
        assert_eq!(
            board.checked("/projects/a/answers/q"),
            codes(&[("/projects/a/answers/q", None)])
        );
    }
}

/// Two answers that name one question leave no current answer to replace.
#[test]
fn a_question_with_two_answers_is_refused_and_its_twin_with_one_is_answered_again() {
    for (second, refused) in [(true, true), (false, false)] {
        let board = board();
        board
            .write(
                "projects/a/questions/q.json",
                &open(&json!({"options": options()})),
            )
            .write("projects/a/answers/q.json", &answer(Q, &json!({})));
        if second {
            board.write("projects/a/answers/r.json", &answer(Q, &json!({})));
        }
        let output = board.run(&[
            "--json",
            "call",
            "plans.answer",
            "--path",
            Q,
            "--option",
            "a",
        ]);
        assert_eq!(output.code != 0, refused, "{}", text(&output.stdout));
        if refused {
            let refusal = json(&output);
            assert_eq!(refusal["code"], "plans::answer::already_answered");
            for path in ["/projects/a/answers/q", "/projects/a/answers/r"] {
                assert!(
                    refusal["message"].as_str().unwrap().contains(path),
                    "{refusal}"
                );
            }
        }
    }
}

/// An answer in this board that names a mounted question by its path here
/// answers it.
#[test]
fn an_answer_in_this_board_answers_a_mounted_question_and_its_twin_still_waits() {
    let board = board();
    let files = [
        ("questions/done.json", open(&json!({}))),
        ("questions/waiting.json", open(&json!({}))),
    ];
    let (library, commit) = repository(&["plans"], &files);
    mount(&board, "lib.json", &library, commit);
    board.write(
        "answers/done.json",
        &answer("/lib/questions/done", &json!({})),
    );
    assert_eq!(listed(&board, &[]).0, ["/lib/questions/waiting"]);
}
