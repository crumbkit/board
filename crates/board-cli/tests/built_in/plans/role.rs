//! `plans.ask --role` stores the asker's role and `plans.answer --given_as`
//! stores whether the owner picked an offered option or wrote their own
//! words, in `plans/question/v3` and `plans/answer/v3`. Both are optional.

use super::*;

const Q: &str = "/projects/a/questions/q";

/// A board that commits each put and holds the projects `a` and `b`.
fn role_board() -> Fixture {
    let board = board();
    board
        .write("projects/a.md", "# A\n")
        .write("projects/b.md", "# B\n");
    board.committing();
    board
}

/// The record stored at the logical path `path`.
fn stored(board: &Fixture, path: &str) -> Value {
    serde_json::from_str(&board.read(&format!("{}.json", &path[1..]))).unwrap()
}

/// What `plans.ask` returns for a question about `/projects/a` with `flags`.
fn ask(board: &Fixture, flags: &[&str]) -> Value {
    let all = [
        &["--question", "Ship it?", "--refs", "/projects/a"][..],
        &["--session", "local_0a1b"],
        flags,
    ]
    .concat();
    board.call("plans.ask", &all)
}

/// An open `plans/question/v3` that a lead asked, with two options.
fn v3() -> String {
    let options = json!([{"id": "a", "text": "Go."}, {"id": "b", "text": "Stay."}]);
    open(&json!({"$type": "plans/question/v3", "options": options, "role": "lead"}))
}

#[test]
fn ask_with_a_role_files_a_v3_question_that_holds_it_and_without_one_holds_none() {
    let board = role_board();
    let with = ask(&board, &["--role", "lead"]);
    assert_eq!(with["outcome"], "filed", "{with}");
    let at = with["path"].as_str().unwrap();
    let record = stored(&board, at);
    assert_eq!(
        (&record["$type"], &record["role"]),
        (&json!("plans/question/v3"), &json!("lead"))
    );
    assert_eq!(board.checked(at), codes(&[(at, None)]));
    let board = role_board();
    let without = ask(&board, &[]);
    let at = without["path"].as_str().unwrap();
    let record = stored(&board, at);
    assert_eq!(record["$type"], "plans/question/v3");
    assert_eq!(record.get("role"), None, "{record}");
}

#[test]
fn a_role_that_is_no_slug_is_refused_and_nothing_is_written() {
    let board = role_board();
    let head = board.head();
    let all = [
        "--question",
        "Ship it?",
        "--refs",
        "/projects/a",
        "--session",
        "local_0a1b",
        "--role",
        "Lead 2",
    ];
    let refused = board.refusal("plans.ask", &all);
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    assert_eq!(board.head(), head, "nothing was written");
    assert_eq!(listed(&board, &[]).0, Vec::<String>::new());
}

#[test]
fn an_answer_stores_how_it_was_given_and_a_replacing_answer_keeps_it_in_earlier() {
    let board = role_board();
    board.write("projects/a/questions/q.json", &v3());
    let answers = "/projects/a/answers/q";
    let words = [
        "--path",
        Q,
        "--option",
        "none",
        "--words",
        "Wait for Monday.",
    ];
    board.call(
        "plans.answer",
        &[&words[..], &["--given_as", "words"]].concat(),
    );
    let record = stored(&board, answers);
    assert_eq!(
        (&record["$type"], &record["given_as"], record.get("choice")),
        (&json!("plans/answer/v3"), &json!("words"), None)
    );
    let option = ["--path", Q, "--option", "a", "--given_as", "option"];
    board.call("plans.answer", &option);
    let record = stored(&board, answers);
    assert_eq!(
        (&record["choice"], &record["given_as"]),
        (&json!("a"), &json!("option"))
    );
    assert_eq!(record["earlier"][0]["given_as"], "words", "{record}");
    assert_eq!(board.checked(answers), codes(&[(answers, None)]));
    let refused = board.refusal(
        "plans.answer",
        &["--path", Q, "--option", "b", "--given_as", "typed"],
    );
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    // Without the flag, the answer holds no `given_as`.
    board.call("plans.answer", &["--path", Q, "--option", "b"]);
    assert_eq!(stored(&board, answers).get("given_as"), None);
}

/// `plans.open` reads a v3 question, and a v3 answer to it answers it.
#[test]
fn open_lists_a_v3_question_until_a_v3_answer_names_it() {
    let board = board();
    board.write("projects/a/questions/q.json", &v3());
    assert_eq!(listed(&board, &[]).0, [Q]);
    board.write(
        "projects/a/answers/q.json",
        &answer(Q, &json!({"$type": "plans/answer/v3", "given_as": "words"})),
    );
    assert_eq!(listed(&board, &[]).0, Vec::<String>::new());
    assert_eq!(board.call("plans.waiting", &[])["total"], 0);
}

/// A merge that adds refs makes a v1 a v2, and leaves a v2 a v2 and a v3,
/// with its role, a v3.
#[test]
fn a_merge_that_adds_refs_keeps_a_v2_question_v2_and_a_v3_question_v3() {
    for (kind, role) in [
        ("plans/question/v2", None),
        ("plans/question/v3", Some("lead")),
    ] {
        let board = role_board();
        let mut fields = json!({"$type": kind, "refs": ["/projects/a"]});
        if let Some(role) = role {
            fields["role"] = json!(role);
        }
        board.write("projects/a/questions/q.json", &open(&fields));
        let flags = ["--refs", "/projects/b", "--session", "local_0c2d"];
        let all = [
            &["--question", "Which way?", "--refs", "/projects/a"][..],
            &flags,
        ]
        .concat();
        let again = board.call("plans.ask", &all);
        assert_eq!(again["path"], Q, "{again}");
        let record = stored(&board, Q);
        assert_eq!(record["$type"], kind, "{record}");
        assert_eq!(record["refs"], json!(["/projects/a", "/projects/b.md"]));
        assert_eq!(record.get("role").and_then(Value::as_str), role);
        assert_eq!(board.checked(Q), codes(&[(Q, None)]));
    }
}
