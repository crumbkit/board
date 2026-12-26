//! Two clones of one board that `board sync` joins, where one withdrew or
//! swept a question that the other answered. The answer leaves the
//! question's file as it was, so the join has no conflict and the withdrawn
//! question holds an answer, which wins over the withdrawal. Nor is there a
//! conflict when one joined an asker to a question that the other answered.

use std::rc::Rc;

use super::racing::{ended, holding, stored};
use super::*;

const Q: &str = "/questions/q";
const A: &str = "/answers/q";
/// Git configuration that runs no hook from outside the repository.
const OWN_HOOKS: Item<'static> = Item::Appended("[core]\n\thooksPath = .git/hooks\n");

const CHOOSE_A: [&str; 4] = ["--path", Q, "--option", "a"];
const WITHDRAW: [&str; 4] = ["--path", Q, "--reason", "Not needed."];
const REPEAT: [&str; 6] = [
    "--question",
    "Which way?",
    "--refs",
    "/projects/a",
    "--session",
    "local_bb",
];

/// A board that holds `records`, and two clones that sync through it. None
/// of the three runs a hook from the git configuration of the person running
/// the tests, as `bin/test` also ensures: each clone runs only the hooks in
/// its own `.git/hooks`, which holds only inactive samples, and the remote
/// finds none.
fn clones(records: &[(&str, Value)]) -> (Rc<Fixture>, [Fixture; 2]) {
    let remote = holding(records);
    remote
        .board
        .accepting_pushes()
        .write(".git/config", OWN_HOOKS);
    let clones = [(), ()].map(|()| {
        let board = Scenario::clone_of(&remote.board);
        board.identified().write(".git/config", OWN_HOOKS);
        Fixture {
            board,
            cache: tempfile::tempdir().unwrap(),
            path: PATH.to_owned(),
            runs_board: false,
        }
    });
    (remote, clones)
}

/// Joins `clones` with `board sync`, which reports no conflict.
fn sync(clones: &[Fixture; 2]) {
    for clone in [&clones[0], &clones[1], &clones[0]] {
        let synced = clone.json(&["sync"]);
        assert_eq!(synced["data"]["conflicts"], json!([]), "{synced}");
    }
    assert_eq!(clones[0].head(), clones[1].head());
}

/// Two clones of a board that holds [`Q`] and `records`, after the first ran
/// `target` with `flags`, the second answered `b` when `answered` says so,
/// and `board sync` joined them.
fn joined(
    records: &[(&str, Value)],
    (target, flags): (&str, &[&str]),
    answered: bool,
) -> [Fixture; 2] {
    let (_remote, clones) = clones(records);
    clones[0].call(target, flags);
    assert_eq!(stored(&clones[0], Q).unwrap()["status"], "withdrawn");
    if answered {
        clones[1].call("plans.answer", &["--path", Q, "--option", "b"]);
        assert_eq!(stored(&clones[1], Q).unwrap()["status"], "open");
    }
    sync(&clones);
    clones
}

/// Asserts that `board`, which holds [`Q`] withdrawn and answered with `b`,
/// treats it as answered: nothing lists, withdraws or sweeps it, a repeat of
/// it gets the answer, and another answer replaces that one.
fn assert_answered(board: &Fixture) {
    let question = stored(board, Q).unwrap();
    assert_eq!(question["status"], "withdrawn");
    let first = stored(board, A).unwrap();
    let head = board.head();

    assert_eq!(listed(board, &[]).0, Vec::<String>::new());
    assert_eq!(board.call("plans.waiting", &[])["total"], 0);
    let refused = board.refusal("plans.withdraw", &WITHDRAW);
    assert_eq!(refused["code"], "plans::withdraw::already_answered");
    assert_eq!(board.call("plans.sweep", &["--apply", "true"])["total"], 0);
    let recalled = |choice: &str| {
        let again = board.call("plans.ask", &REPEAT);
        assert_eq!(again["outcome"], "answered", "{again}");
        assert_eq!(
            (&again["path"], &again["answer"]["path"]),
            (&json!(Q), &json!(A))
        );
        assert_eq!(again["answer"]["choice"], choice);
    };
    recalled("b");
    assert_eq!(board.head(), head, "nothing was written");

    let replaced = board.call("plans.answer", &CHOOSE_A);
    assert_eq!(
        (&replaced["answer"], &replaced["choice"]),
        (&json!(A), &json!("a"))
    );
    let second = stored(board, A).unwrap();
    assert_eq!(
        second["earlier"],
        json!([{"choice": "b", "words": "Stay.", "answered": first["answered"]}])
    );
    recalled("a");
    assert_eq!(stored(board, Q), Some(question));
}

/// Asserts that `board`, which holds [`Q`] withdrawn and without an answer,
/// neither lists it nor takes an answer to it or a second withdrawal.
fn assert_withdrawn(board: &Fixture) {
    let head = board.head();
    assert_eq!(listed(board, &[]).0, Vec::<String>::new());
    assert_eq!(board.call("plans.waiting", &[])["total"], 0);
    for (target, flags) in [("answer", CHOOSE_A), ("withdraw", WITHDRAW)] {
        let refused = board.refusal(&format!("plans.{target}"), &flags);
        assert_eq!(refused["code"], format!("plans::{target}::not_open"));
    }
    assert_eq!(board.call("plans.sweep", &["--apply", "true"])["total"], 0);
    assert_eq!(board.head(), head, "nothing was written");
}

#[test]
fn a_question_withdrawn_in_one_clone_and_answered_in_another_is_answered_and_its_unanswered_twin_is_withdrawn()
 {
    let asked = ended(&json!({"refs": ["/projects/a.md"]}));
    for answered in [true, false] {
        let withdraw = ("plans.withdraw", &WITHDRAW[..]);
        for board in joined(&[(Q, asked.clone())], withdraw, answered) {
            if answered {
                assert_answered(&board);
            } else {
                assert_withdrawn(&board);
                let again = board.call("plans.ask", &REPEAT);
                assert_eq!(again["outcome"], "filed", "{again}");
            }
        }
    }
}

/// Sweeps [`Q`] in one of two clones of a board that holds `records`.
/// Answered in the other it is answered, and unanswered it is withdrawn and
/// `repeated` checks what asking it again returns.
fn assert_swept(records: &[(&str, Value)], repeated: impl Fn(&Value)) {
    for answered in [true, false] {
        let sweep = ("plans.sweep", &["--apply", "true"][..]);
        for board in joined(records, sweep, answered) {
            if answered {
                assert_answered(&board);
            } else {
                assert_withdrawn(&board);
                repeated(&board.call("plans.ask", &REPEAT));
            }
        }
    }
}

#[test]
fn a_question_swept_as_done_in_one_clone_is_answered_when_another_answered_it_and_else_withdrawn() {
    let done = ended(&json!({"refs": ["/projects/a.md"]}));
    assert_swept(&[(Q, done)], |again| {
        assert_eq!(again["outcome"], "filed", "{again}");
    });
}

/// The sweep withdraws the question because an older one asked the same and
/// was answered. The older answer is the first by path and the newer one is
/// returned.
#[test]
fn a_question_swept_as_a_repeat_in_one_clone_is_answered_when_another_answered_it_and_else_withdrawn()
 {
    let mut repeated = ended(&json!({"refs": ["/projects/a.md"]}));
    repeated.as_object_mut().unwrap().remove("blocks");
    let older = json!({"$type": "plans/answer/v2", "question": "/questions/older", "choice": "a",
        "words": "Go.", "answered": "2026-10-02T09:00:00Z"});
    let records = [
        (Q, repeated.clone()),
        ("/questions/older", repeated),
        ("/answers/older", older),
    ];
    assert_swept(&records, |again| {
        assert_eq!(again["answer"]["path"], "/answers/older", "{again}");
    });
}

/// One clone answers a question about project `a`. In the other, an agent
/// that asks about `a` and `b` joins that question. It gains no ref to `b`,
/// which [`Q`] names, or the answer would count for `b` after the join and a
/// sweep would withdraw [`Q`].
#[test]
fn a_question_joined_in_one_clone_and_answered_in_another_leaves_the_one_about_the_rest_open() {
    let about = |project: &str, asked: &str| {
        let mut body = ended(&json!({"refs": [project], "asked": asked}));
        body.as_object_mut().unwrap().remove("blocks");
        body
    };
    let older = "/questions/older";
    let (_remote, clones) = clones(&[
        (older, about("/projects/a.md", "2026-10-01T09:00:00Z")),
        (Q, about("/projects/b.md", "2026-10-02T09:00:00Z")),
    ]);
    let both = [&REPEAT[..], &["--refs", "/projects/b"]].concat();
    let merged = clones[0].call("plans.ask", &both);
    assert_eq!(
        (&merged["outcome"], &merged["path"]),
        (&json!("merged"), &json!(older))
    );
    clones[1].call("plans.answer", &["--path", older, "--option", "b"]);
    sync(&clones);
    for board in &clones {
        let swept = board.call("plans.sweep", &["--apply", "true"]);
        assert_eq!(swept["total"], 0, "{swept}");
        assert_eq!(listed(board, &[]).0, [Q]);
    }
}
