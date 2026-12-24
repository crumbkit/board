//! `plans.sweep` withdraws each open question of this board that no longer
//! needs the owner, with a reason, and keeps its twin that still does.

use super::*;

/// A board that enables plans and changes and holds a change that is done,
/// one that is dropped and one that is going.
fn swept_board() -> Fixture {
    let board = Fixture::enabling(&["plans", "changes"]);
    for phase in ["done", "dropped", "build"] {
        let change =
            json!({"$type": "changes/change/v1", "title": "c", "mount": "/", "phase": phase});
        board.write(&format!("changes/{phase}.json"), &change.to_string());
    }
    board
}

/// Writes a question named `name` with `fields` to project `a`.
fn ask(board: &Fixture, name: &str, fields: &Value) {
    // Each question asks its own words unless its fields say otherwise.
    let mut asked = json!({"question": format!("Which way for {name}?")});
    for (field, value) in fields.as_object().unwrap() {
        asked[field] = value.clone();
    }
    board.write(&format!("projects/a/questions/{name}.json"), &open(&asked));
}

/// The name and kind of each question `output` withdraws.
fn withdrawn(output: &Value) -> Vec<(String, String)> {
    (output["withdrawn"].as_array().unwrap().iter())
        .map(|each| {
            let name = each["path"].as_str().unwrap().rsplit('/').next().unwrap();
            (name.to_owned(), each["kind"].as_str().unwrap().to_owned())
        })
        .collect()
}

fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    (expected.iter())
        .map(|(name, kind)| ((*name).to_owned(), (*kind).to_owned()))
        .collect()
}

#[test]
fn without_apply_nothing_is_written_and_with_it_each_ended_question_is_withdrawn_in_one_commit() {
    let board = swept_board();
    ask(&board, "done", &json!({"blocks": "/changes/done"}));
    ask(&board, "dropped", &json!({"blocks": "/changes/dropped"}));
    ask(&board, "going", &json!({"blocks": "/changes/build"}));
    board.committing();
    let head = board.head();
    let listed_only = board.call("plans.sweep", &[]);
    assert_eq!(
        listed_only,
        json!({
            "applied": false,
            "withdrawn": [
                {"path": "/projects/a/questions/done", "kind": "done",
                 "reason": "plans.sweep: the work it blocks, /changes/done, is done."},
                {"path": "/projects/a/questions/dropped", "kind": "dropped",
                 "reason": "plans.sweep: the work it blocks, /changes/dropped, is dropped."},
            ],
            "total": 2,
            "truncated": false,
            "counts": {"done": 1, "dropped": 1, "archived": 0, "answered": 0},
            "remaining": 1,
        })
    );
    assert_eq!(board.head(), head);
    let applied = board.call("plans.sweep", &["--apply", "true"]);
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["withdrawn"], listed_only["withdrawn"]);
    assert_eq!(board.board.head().unwrap().parents, [head], "one commit");
    assert!(
        board.message().contains("Board-Plugin: plans@"),
        "{}",
        board.message()
    );
    let question: Value =
        serde_json::from_str(&board.read("projects/a/questions/done.json")).unwrap();
    assert_eq!(
        (&question["status"], &question["withdrawn_reason"]),
        (&json!("withdrawn"), &listed_only["withdrawn"][0]["reason"])
    );
    assert_eq!(listed(&board, &[]).0, ["/projects/a/questions/going"]);
    assert_eq!(board.call("plans.sweep", &["--apply", "true"])["total"], 0);
}

/// A question goes once every asker is an archived session. A person, a
/// program or an agent is never archived, even beside a session.
#[test]
fn a_question_is_withdrawn_as_archived_only_when_every_asker_is_an_archived_session() {
    let board = swept_board();
    let by = |session: &str, also: Value| json!({"by": {"session": session}, "also_by": also});
    ask(&board, "alone", &by("local_a", json!([])));
    ask(
        &board,
        "both",
        &by("local_a", json!([{"session": "local_b"}])),
    );
    ask(&board, "live", &by("local_c", json!([])));
    ask(
        &board,
        "live-also",
        &by("local_a", json!([{"session": "local_c"}])),
    );
    ask(
        &board,
        "person-also",
        &by("local_a", json!([{"person": "ana"}])),
    );
    ask(
        &board,
        "agent-also",
        &by("local_a", json!([{"agent": "lane 1"}])),
    );
    ask(&board, "person", &json!({"by": {"person": "ana"}}));
    // An asker that names a program or an agent stays, though `ask` records
    // the session it was filed from beside them.
    ask(
        &board,
        "agent-session",
        &json!({"by": {"session": "local_a", "program": "codex", "agent": "orchestrator"}}),
    );
    ask(
        &board,
        "agent-session-also",
        &by(
            "local_a",
            json!([{"session": "local_b", "agent": "lane 2"}]),
        ),
    );
    let flags = ["--archived", "local_a", "--archived", "local_b"];
    let output = board.call("plans.sweep", &flags);
    assert_eq!(
        withdrawn(&output),
        pairs(&[("alone", "archived"), ("both", "archived")])
    );
    assert_eq!(
        output["withdrawn"][0]["reason"],
        "plans.sweep: the session that asked it, local_a, is archived."
    );
    assert_eq!(
        output["withdrawn"][1]["reason"],
        "plans.sweep: the sessions that asked it, local_a and local_b, are archived."
    );
    let refused = board.refusal("plans.sweep", &["--archived", "a"]);
    assert_eq!(refused["code"], "board::plugin::bad_input");
}

/// A question whose blocked change or task is still open needs the owner
/// whoever asked it, so it stays though every asker is an archived session,
/// alone or merged, and `remaining` counts it.
#[test]
fn a_question_blocking_live_work_stays_though_every_asker_is_an_archived_session() {
    let board = Fixture::enabling(&["plans", "changes", "tasks"]);
    let change =
        json!({"$type": "changes/change/v1", "title": "c", "mount": "/", "phase": "build"});
    board
        .write("changes/build.json", &change.to_string())
        .write(
            "tasks/open.md",
            "---\n$type: tasks/task/v3\ntitle: Work\nstatus: open\n---\nBody.\n",
        );
    let by = |blocks: &str, also: Value| json!({"blocks": blocks, "by": {"session": "local_a"}, "also_by": also});
    ask(&board, "alone", &by("/changes/build", json!([])));
    ask(
        &board,
        "merged",
        &by("/changes/build", json!([{"session": "local_b"}])),
    );
    ask(&board, "task", &by("/tasks/open.md", json!([])));
    let flags = [
        "--archived",
        "local_a",
        "--archived",
        "local_b",
        "--apply",
        "true",
    ];
    let output = board.call("plans.sweep", &flags);
    assert_eq!(withdrawn(&output), pairs(&[]));
    assert_eq!(
        (&output["total"], &output["remaining"]),
        (&json!(0), &json!(3))
    );
    assert_eq!(listed(&board, &[]).0.len(), 3);
}

/// The twin of the test above: with no `blocks`, or a `blocks` that names no
/// change or task with a state, a question whose askers are all archived
/// sessions still goes, with the same reason.
#[test]
fn a_question_whose_askers_are_archived_goes_when_it_blocks_nothing_or_unknown_work() {
    let board = swept_board();
    board.write("notes/other.md", "# A note\n").write(
        "changes/stateless.json",
        r#"{"$type": "changes/change/v3", "phase": "build"}"#,
    );
    let by = |fields: Value| {
        let mut asked = json!({"by": {"session": "local_a"}});
        for (field, value) in fields.as_object().unwrap() {
            asked[field] = value.clone();
        }
        asked
    };
    ask(&board, "nothing", &by(json!({})));
    ask(&board, "note", &by(json!({"blocks": "/notes/other.md"})));
    ask(
        &board,
        "missing",
        &by(json!({"blocks": "/changes/missing"})),
    );
    ask(
        &board,
        "stateless",
        &by(json!({"blocks": "/changes/stateless"})),
    );
    let output = board.call("plans.sweep", &["--archived", "local_a"]);
    assert_eq!(
        withdrawn(&output),
        pairs(&[
            ("missing", "archived"),
            ("note", "archived"),
            ("nothing", "archived"),
            ("stateless", "archived"),
        ])
    );
    for each in output["withdrawn"].as_array().unwrap() {
        assert_eq!(
            each["reason"],
            "plans.sweep: the session that asked it, local_a, is archived."
        );
    }
    assert_eq!(output["remaining"], 0);
}

/// A merged question waits on its later askers' work too.
#[test]
fn a_question_blocking_done_work_stays_while_another_asker_is_merged_into_it() {
    let board = swept_board();
    let merged = |also: Value| json!({"blocks": "/changes/done", "also_by": also});
    ask(&board, "alone", &merged(json!([])));
    ask(&board, "session", &merged(json!([{"session": "local_b"}])));
    ask(&board, "person", &merged(json!([{"person": "ana"}])));
    ask(&board, "agent", &merged(json!([{"agent": "lane 1"}])));
    let output = board.call("plans.sweep", &[]);
    assert_eq!(withdrawn(&output), pairs(&[("alone", "done")]));
}

/// The same words answered about the same project or ref end a question,
/// and about another leave it open, as a repeat of an open question does.
#[test]
fn a_question_whose_words_were_answered_about_the_same_ref_is_withdrawn() {
    let board = board();
    let about = |refs: &str| open(&json!({"$type": "plans/question/v2", "refs": [refs]}));
    board
        .write("projects/a.md", "# A\n")
        .write("projects/b.md", "# B\n")
        .write("projects/a/questions/asked.json", &open(&json!({})))
        .write(
            "projects/a/answers/asked.json",
            &answer("/projects/a/questions/asked", &json!({})),
        )
        .write(
            "projects/a/questions/again.json",
            &open(&json!({"question": "which WAY"})),
        )
        .write("questions/same.json", &about("/projects/a.md"))
        .write("questions/other.json", &about("/projects/b.md"))
        .write("questions/repeat.json", &about("/projects/b.md"));
    let output = board.call("plans.sweep", &[]);
    assert_eq!(
        withdrawn(&output),
        pairs(&[("again", "answered"), ("same", "answered")])
    );
    assert_eq!(
        output["withdrawn"][0]["reason"],
        "plans.sweep: /projects/a/questions/asked asked the same and was answered at /projects/a/answers/asked."
    );
    assert_eq!(output["remaining"], 2);
}

const Q: &str = "questions/q.json";
const IN_A: &str = "projects/a/questions/q.json";

/// A board with projects `a`, `b` and `c`, the question `asked` at the file
/// `at`, and the same words answered about each of `answered`, from `/questions/0`
/// on, the later ones answered later. Those questions have `status`.
fn beside_answers(at: &str, asked: &str, answered: &[&[&str]], status: &str) -> Fixture {
    let board = board();
    for name in ["a", "b", "c"] {
        board.write(&format!("projects/{name}.md"), "# P\n");
    }
    board.write(at, asked);
    for (at, refs) in answered.iter().enumerate() {
        let asked = json!({"$type": "plans/question/v2", "refs": refs});
        let given = json!({"answered": format!("2026-10-03T09:0{at}:00Z")});
        board
            .write(
                &format!("questions/{at}.json"),
                &question(status, "2026-10-02T09:00:00Z", &asked),
            )
            .write(
                &format!("answers/{at}.json"),
                &answer(&format!("/questions/{at}"), &given),
            );
    }
    board
}

/// The reason a sweep of `board` gives for withdrawing `/questions/q`, or
/// None when it stays open.
fn reason(board: &Fixture) -> Option<String> {
    let swept = board.call("plans.sweep", &["--apply", "true"]);
    let open = listed(board, &[]).0;
    let Some(each) = swept["withdrawn"].get(0) else {
        assert_eq!(open, ["/questions/q"], "{swept}");
        return None;
    };
    assert_eq!(
        (&each["path"], &each["kind"], open.len()),
        (&json!("/questions/q"), &json!("answered"), 0)
    );
    Some(each["reason"].as_str().unwrap().to_owned())
}

/// An answer about one thing is none about another, so a question stays open
/// until the answers in its words cover everything it concerns. It makes no
/// difference whether the answered questions were withdrawn.
#[test]
fn a_question_is_withdrawn_as_answered_only_once_everything_it_concerns_is() {
    let [a, b, c] = ["/projects/a.md", "/projects/b.md", "/projects/c.md"];
    let by =
        |at: usize| format!("/questions/{at} asked the same and was answered at /answers/{at}");
    for status in ["open", "withdrawn"] {
        for (answered, used) in [
            (&[&[b][..]][..], None),
            (&[&[a]], None),
            (&[&[b], &[b, c]], None),
            (&[&[a, b]], Some(by(0))),
            (&[&[c, b, a]], Some(by(0))),
            (&[&[a], &[b]], Some(format!("{}, and {}", by(1), by(0)))),
            (&[&[b], &[a, b]], Some(by(1))),
            (
                &[&[a], &[c], &["/projects/b"]],
                Some(format!("{}, and {}", by(2), by(0))),
            ),
        ] {
            assert_eq!(
                reason(&beside_answers(
                    Q,
                    &context::about(&[a, b]),
                    answered,
                    status
                )),
                used.map(|used| format!("plans.sweep: {used}.")),
                "{answered:?} {status}"
            );
        }
    }
}

/// An answer about a part of a record leaves the rest of it open, and one
/// about the whole record covers each part.
#[test]
fn an_answer_about_a_part_settles_that_part_alone_and_one_about_the_whole_settles_each_part() {
    let whole = "/projects/b.md";
    let [one, two] = ["/projects/b.md#one", "/projects/b.md#two"];
    for (asked, answered, withdrawn) in [
        (&[whole][..], &[&[one][..]][..], false),
        (&[whole], &[&[one], &[two]], false),
        (&[whole, one], &[&[one]], false),
        (&[one], &[&[two]], false),
        (&[one, two], &[&[one]], false),
        (&[one], &[&[one]], true),
        (&[one], &[&["/projects/b#one"]], true),
        (&[one, two], &[&[one], &[two]], true),
        (&[one, two], &[&[whole]], true),
        (&[whole, one], &[&[whole]], true),
    ] {
        let board = beside_answers(Q, &context::about(asked), answered, "open");
        assert_eq!(
            reason(&board).is_some(),
            withdrawn,
            "{asked:?} {answered:?}"
        );
    }
}

/// A question in a project's folder concerns the project and what its refs
/// name. One that concerns nothing shares its words alone with an answered
/// one, and stays open.
#[test]
fn a_question_in_a_projects_folder_needs_an_answer_about_the_project_and_one_about_each_ref() {
    let [a, b] = ["/projects/a.md", "/projects/b.md"];
    let v2 = |refs: &[&str]| json!({"$type": "plans/question/v2", "refs": refs});
    for (at, fields, answered, withdrawn) in [
        (IN_A, json!({}), &[&[a][..]][..], true),
        (IN_A, json!({}), &[&[b]], false),
        (IN_A, v2(&[b]), &[&[a]], false),
        (IN_A, v2(&[b]), &[&[b]], false),
        (IN_A, v2(&[b]), &[&[a], &[b]], true),
        (Q, json!({}), &[&[a]], false),
        (Q, v2(&[]), &[&[a]], false),
    ] {
        let board = beside_answers(at, &open(&fields), answered, "open");
        let swept = board.call("plans.sweep", &[]);
        assert_eq!(
            swept["total"],
            u8::from(withdrawn),
            "{at} {fields} {answered:?}"
        );
    }
}

/// `sweep` withdraws in one commit, and one commit is one board's, so a
/// mounted board's questions are left to a sweep of that board.
#[test]
fn a_mounted_boards_questions_are_left_to_its_own_sweep() {
    let board = swept_board();
    let blocking = open(&json!({"blocks": "/changes/done"}));
    let done = board.read("changes/done.json");
    let files = [
        ("changes/done.json", done),
        ("questions/mounted.json", blocking.clone()),
    ];
    let (library, commit) = repository(&["plans", "workflow"], &files);
    mount(&board, "lib.json", &library, commit);
    board.write("questions/own.json", &blocking);
    let output = board.call("plans.sweep", &["--apply", "true"]);
    assert_eq!(withdrawn(&output), pairs(&[("own", "done")]));
    assert_eq!(output["remaining"], 0);
    assert_eq!(listed(&board, &[]).0, ["/lib/questions/mounted"]);
}

#[test]
fn the_output_lists_at_most_100_withdrawn_questions_and_counts_them_all() {
    let board = swept_board();
    for at in 0..101 {
        ask(
            &board,
            &format!("{at:03}"),
            &json!({"blocks": "/changes/done"}),
        );
    }
    let output = board.call("plans.sweep", &["--apply", "true"]);
    assert_eq!(output["withdrawn"].as_array().unwrap().len(), 100);
    assert_eq!(
        (&output["total"], &output["truncated"], &output["remaining"]),
        (&json!(101), &json!(true), &json!(0))
    );
    assert_eq!(listed(&board, &[]).0.len(), 0);
}

/// Starlark code frees no memory during a call, and putting a text in its
/// `words` takes many times the text's size. A sweep beside 60 long answered
/// questions therefore compares only those that may ask the words of an open
/// one, and withdraws what it does without them: the question that two
/// answers cover together, whatever its case and punctuation, and neither the
/// one they half cover nor the one that concerns nothing.
#[test]
fn a_sweep_beside_many_long_answered_questions_withdraws_what_the_answers_cover_and_nothing_else() {
    let [a, b, c] = ["/projects/a.md", "/projects/b.md", "/projects/c.md"];
    let asks = |words: &str, refs: &[&str]| {
        open(&json!({"$type": "plans/question/v2", "question": words, "refs": refs}))
    };
    for long in [0, 60] {
        let board = board();
        for name in ["a", "b", "c"] {
            board.write(&format!("projects/{name}.md"), "# P\n");
        }
        let given = [
            ("in-a", asks("\u{c4}ndern wir ES, jetzt?", &[a])),
            ("in-b", asks("\u{e4}ndern: wir es jetzt", &[b])),
        ];
        let text = "Is this one of the long ones? ".repeat(4_000);
        let others = (0..long).map(|at| (format!("long-{at}"), asks(&format!("{text}{at}"), &[a])));
        for (id, asked) in
            (given.into_iter().map(|(id, asked)| (id.to_owned(), asked))).chain(others)
        {
            board.write(&format!("questions/{id}.json"), &asked).write(
                &format!("answers/{id}.json"),
                &answer(&format!("/questions/{id}"), &json!({})),
            );
        }
        for (id, refs) in [("both", &[a, b][..]), ("half", &[b, c]), ("nothing", &[])] {
            let asked = asks("\u{e4}NDERN wir es - jetzt!", refs);
            board.write(&format!("questions/{id}.json"), &asked);
        }
        let output = board.call("plans.sweep", &["--apply", "true"]);
        assert_eq!(withdrawn(&output), pairs(&[("both", "answered")]), "{long}");
        assert_eq!(
            output["withdrawn"][0]["reason"],
            "plans.sweep: /questions/in-a asked the same and was answered at /answers/in-a, \
             and /questions/in-b asked the same and was answered at /answers/in-b."
        );
        assert_eq!(
            listed(&board, &[]).0,
            ["/questions/half", "/questions/nothing"]
        );
    }
}

/// A long open question that no answered one may repeat is not put in its
/// words either.
#[test]
fn a_sweep_of_many_long_open_questions_withdraws_the_one_that_repeats_an_answered_one() {
    let board = board();
    let asks = |words: &str| {
        open(&json!({"$type": "plans/question/v2", "question": words, "refs": ["/projects/a.md"]}))
    };
    let text = "Is this one of the long ones? ".repeat(4_000);
    board
        .write("projects/a.md", "# A\n")
        .write("questions/first.json", &asks("Ship 12?"))
        .write(
            "answers/first.json",
            &answer("/questions/first", &json!({})),
        )
        .write("questions/again.json", &asks("SHIP 12"))
        .write("questions/other.json", &asks("Ship 21?"));
    for at in 0..60 {
        let long = asks(&format!("{text}{at}"));
        board.write(&format!("questions/long-{at}.json"), &long);
    }
    let output = board.call("plans.sweep", &["--apply", "true"]);
    assert_eq!(withdrawn(&output), pairs(&[("again", "answered")]));
    assert_eq!(output["remaining"], 61);
}
