//! How many host queries and `refs` calls the plans plugin makes. One query
//! reads the work every open question blocks, however many questions name
//! some, and a ref to a folder or a mount resolves without `refs`, which
//! reads the whole board. Reading the mounts a `plans/asked-elsewhere/v1`
//! record lists takes one query too.

use std::rc::Rc;

use super::racing::{counted, ended, holding};
use super::*;

/// A board with `blocked` open questions, each blocking the done change,
/// and a record listing a mount whose questions are asked elsewhere.
fn blocking(blocked: usize) -> Rc<Fixture> {
    let mut records: Vec<(String, Value)> = (0..blocked)
        .map(|n| {
            let words = json!({"question": format!("Which way, number {n}?")});
            (format!("/questions/q{n}"), ended(&words))
        })
        .collect();
    let why = "Its lead asks elsewhere.";
    records.push((
        "/plans/asked-elsewhere".to_owned(),
        json!({"$type": "plans/asked-elsewhere/v1", "mounts": ["/repos/lib"], "why": why}),
    ));
    let records: Vec<(&str, Value)> = (records.iter())
        .map(|(path, body)| (path.as_str(), body.clone()))
        .collect();
    holding(&records)
}

#[test]
fn open_waiting_and_sweep_make_as_many_queries_for_six_blocked_questions_as_for_two() {
    let (few, many) = (blocking(2), blocking(6));
    for target in ["plans.open", "plans.waiting", "plans.sweep"] {
        let (two, by_two, _) = counted(&few, target, &[]);
        let (six, by_six, _) = counted(&many, target, &[]);
        assert_eq!(two["total"], 2, "{target}: {two}");
        assert_eq!(six["total"], 6, "{target}: {six}");
        assert_eq!(
            by_six, by_two,
            "{target} queried once for each blocked question"
        );
    }
}

/// `ask` and `decide` resolve a ref to a folder and one to a mount without
/// asking for references. The twin: a ref that names nothing is still
/// refused with `board::path::not_found`, and nothing is written.
#[test]
fn ask_and_decide_take_a_folder_or_a_mount_ref_without_refs_and_refuse_one_to_nothing() {
    let board = Fixture::enabling(&["plans"]);
    let (library, commit) = repository(&[], &[("docs/a.md", "# A\n".to_owned())]);
    mount(&board, "repos/lib.json", &library, commit);
    board.write("projects/c/notes.md", "# Notes\n");
    for at in ["/projects/c", "/repos/lib"] {
        let words = format!("Where does {at} go?");
        let asking = ["--question", &words, "--refs", at, "--person", "pat"];
        let (asked, _, refs) = counted(&board, "plans.ask", &asking);
        assert_eq!(asked["outcome"], "filed", "{asked}");
        assert_eq!(refs, 0, "plans.ask about {at} asked for references");
        let deciding = [
            "--decision",
            "Do it.",
            "--why",
            "It is needed.",
            "--person",
            "pat",
        ];
        let (decided, _, refs) = counted(
            &board,
            "plans.decide",
            &[&deciding[..], &["--refs", at]].concat(),
        );
        assert!(
            decided["path"].as_str().unwrap().starts_with("/decisions/"),
            "{decided}"
        );
        assert_eq!(refs, 0, "plans.decide about {at} asked for references");
    }
    let asking = [
        "--question",
        "Where?",
        "--refs",
        "/projects/gone",
        "--person",
        "pat",
    ];
    let deciding = [
        "--decision",
        "Do it.",
        "--why",
        "It is needed.",
        "--person",
        "pat",
        "--refs",
        "/projects/gone",
    ];
    for (target, flags) in [("plans.ask", &asking[..]), ("plans.decide", &deciding[..])] {
        let refused = board.refusal(target, flags);
        assert_eq!(refused["code"], "plans::board::refused", "{refused}");
        assert_eq!(
            refused["fields"]["code"], "board::path::not_found",
            "{refused}"
        );
    }
}
