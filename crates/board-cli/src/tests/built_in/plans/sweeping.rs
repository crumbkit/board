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

/// A question goes once every asker is an archived session. A person, or
/// an agent with no session, is never archived.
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
