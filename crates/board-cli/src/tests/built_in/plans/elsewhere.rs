//! A `plans/asked-elsewhere/v1` record of this board lists mounts whose
//! questions that board's own lead puts to the owner elsewhere, so
//! `plans.open` and `plans.waiting` leave them out and count them in
//! `elsewhere`.

use super::*;

const ROOT: &str = "/questions/root";
const MOUNTED: &str = "/repos/lib/questions/q";
const NESTED: &str = "/repos/lib/repos/inner/questions/q";

/// A board with one open question, a board mounted at /repos/lib with one,
/// and a board mounted inside that at /repos/lib/repos/inner with one. The
/// mounted board also holds `inside`, its own records by path. The
/// mounted repositories come with it, to outlive the calls that read them.
fn three_boards(inside: &[(&str, String)]) -> (Fixture, [Scenario; 2]) {
    let board = board();
    let (inner, commit) = repository(&["plans"], &[("questions/q.json", open(&json!({})))]);
    let mut files = vec![
        ("questions/q.json", open(&json!({}))),
        ("repos/inner.json", mount_of(&inner.path(), commit)),
    ];
    files.extend(inside.iter().cloned());
    let (library, commit) = repository(&["plans"], &files);
    mount(&board, "repos/lib.json", &library, commit);
    board.write("questions/root.json", &open(&json!({})));
    (board, [inner, library])
}

/// A `plans/asked-elsewhere/v1` record listing `path`.
fn listing(path: &str) -> String {
    json!({
        "$type": "plans/asked-elsewhere/v1",
        "mounts": [path],
        "why": "Its lead asks the owner on another machine.",
    })
    .to_string()
}

/// The sorted paths `plans.open` lists with `flags`, its `elsewhere`, and
/// `plans.waiting`'s `total` and `elsewhere` with the same flags.
fn counts(board: &Fixture, flags: &[&str]) -> (Vec<String>, Value, Value, Value) {
    let (mut paths, open) = listed(board, flags);
    paths.sort();
    let waiting = board.call("plans.waiting", flags);
    assert_eq!(open["total"], waiting["total"], "{open} {waiting}");
    (
        paths,
        open["elsewhere"].clone(),
        waiting["total"].clone(),
        waiting["elsewhere"].clone(),
    )
}

#[test]
fn a_record_listing_a_mount_leaves_out_its_questions_and_those_of_a_board_mounted_inside_it() {
    let (board, _mounted) = three_boards(&[]);
    assert_eq!(
        counts(&board, &[]),
        (
            vec![ROOT.to_owned(), MOUNTED.to_owned(), NESTED.to_owned()],
            json!(0),
            json!(3),
            json!(0)
        )
    );
    board.write("plans/asked-elsewhere.json", &listing("/repos/lib"));
    assert_eq!(
        counts(&board, &[]),
        (vec![ROOT.to_owned()], json!(2), json!(1), json!(2))
    );
    let waiting = board.call("plans.waiting", &[]);
    assert!(
        (waiting["line"].as_str().unwrap()).starts_with("1 question is waiting for you."),
        "{waiting}"
    );
}

#[test]
fn a_context_inside_a_listed_mount_lists_that_mounts_questions() {
    let (board, _mounted) = three_boards(&[]);
    board.write("plans/asked-elsewhere.json", &listing("/repos/lib"));
    assert_eq!(
        counts(&board, &["--context", "/repos/lib"]),
        (
            vec![MOUNTED.to_owned(), NESTED.to_owned()],
            json!(0),
            json!(2),
            json!(0)
        )
    );
    for (context, question) in [
        ("/repos/lib/questions", MOUNTED),
        ("/repos/lib/repos/inner", NESTED),
    ] {
        assert_eq!(
            counts(&board, &["--context", context]),
            (vec![question.to_owned()], json!(0), json!(1), json!(0)),
            "{context}"
        );
    }
}

#[test]
fn a_record_stored_in_a_mounted_board_leaves_nothing_out_of_this_boards_count() {
    let (board, _mounted) =
        three_boards(&[("plans/asked-elsewhere.json", listing("/repos/inner"))]);
    assert_eq!(
        counts(&board, &[]),
        (
            vec![ROOT.to_owned(), MOUNTED.to_owned(), NESTED.to_owned()],
            json!(0),
            json!(3),
            json!(0)
        )
    );
}

/// A record Board faults lists nothing: one whose body is no object of
/// its type, and one naming a path that is no mount, such as the board's
/// root or the folder above a mount.
#[test]
fn a_record_that_board_faults_leaves_nothing_out() {
    let (board, _mounted) = three_boards(&[]);
    let kind = "plans/asked-elsewhere/v1";
    board
        .write("plans/list.json", r#"["/repos/lib"]"#)
        .write(
            "plans/text.json",
            &json!({"$type": kind, "mounts": "/repos/lib"}).to_string(),
        )
        .write(
            "plans/paths.json",
            &json!({"$type": kind, "mounts": [{"path": "/repos/lib"}], "why": "Moved."})
                .to_string(),
        )
        .write(
            "plans/root.json",
            &json!({"$type": kind, "mounts": ["/"], "why": "All."}).to_string(),
        )
        .write("plans/folder.json", &listing("/repos"));
    assert_eq!(
        counts(&board, &[]),
        (
            vec![ROOT.to_owned(), MOUNTED.to_owned(), NESTED.to_owned()],
            json!(0),
            json!(3),
            json!(0)
        )
    );
}
