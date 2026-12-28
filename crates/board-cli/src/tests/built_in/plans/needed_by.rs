//! `plans.ask --needed_by` writes a `plans/needed-by/v1` record beside its
//! question in the same commit, and `plans.open` and `plans.waiting` list a
//! timed question first, nearest time first, as critical.

use super::*;

const SOON: &str = "2099-01-01T09:00:00Z";
const LATER: &str = "2099-06-01T09:00:00Z";
const PAST: &str = "2020-01-01T09:00:00Z";

/// A board that commits each put and holds the project `a`.
fn timed_board() -> Fixture {
    let board = board();
    board.write("projects/a.md", "# A\n");
    board.committing();
    board
}

/// What `plans.ask` returns for `words` about /projects/a, asked by the
/// session `session` with `flags`.
fn ask(board: &Fixture, words: &str, session: &str, flags: &[&str]) -> Value {
    let asked = [
        "--question",
        words,
        "--refs",
        "/projects/a",
        "--session",
        session,
    ];
    board.call("plans.ask", &[&asked[..], flags].concat())
}

/// The path of the `plans/needed-by/v1` record of the question at `path`.
fn timer(path: &str) -> String {
    path.replace("/questions/", "/needed-by/")
}

/// The record at the logical path `path`, or None when no file is there.
fn stored(board: &Fixture, path: &str) -> Option<Value> {
    let file = format!("{}.json", &path[1..]);
    (board.board.workdir().join(&file).exists())
        .then(|| serde_json::from_str(&board.read(&file)).unwrap())
}

/// A `plans/needed-by/v1` record that gives `question` the time `at`.
fn needed(question: &str, at: &str) -> Value {
    json!({"$type": "plans/needed-by/v1", "question": question, "needed_by": at})
}

/// The files the commit the board stands on changed, sorted, after it
/// checks that the commit's one parent is `before`.
fn committed(board: &Fixture, before: ObjectId) -> Vec<String> {
    let done = std::process::Command::new("git")
        .args(["show", "--name-only", "--format=%P", "HEAD"])
        .current_dir(board.board.workdir())
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
    let shown = String::from_utf8(done.stdout).unwrap();
    let mut lines = shown.lines().filter(|line| !line.is_empty());
    assert_eq!(lines.next(), Some(before.to_string().as_str()));
    let mut files: Vec<String> = lines.map(str::to_owned).collect();
    files.sort();
    files
}

/// The file of the record at the logical path `path`.
fn file(path: &str) -> String {
    format!("{}.json", &path[1..])
}

#[test]
fn ask_with_needed_by_writes_the_question_and_its_time_in_one_commit() {
    let board = timed_board();
    let before = board.head();
    let output = ask(
        &board,
        "Renew the sign-in?",
        "local_0a1b",
        &["--needed_by", SOON],
    );
    assert_eq!(output["outcome"], "filed", "{output}");
    let question = output["path"].as_str().unwrap();
    let time = timer(question);
    assert!(time.starts_with("/needed-by/"), "{time}");
    assert_eq!(stored(&board, &time), Some(needed(question, SOON)));
    assert_eq!(stored(&board, question).unwrap().get("needed_by"), None);
    assert_eq!(committed(&board, before), [file(&time), file(question)]);
    assert_eq!(board.checked(&time), codes(&[(&time, None)]));

    // Without it, the question is written alone.
    let before = board.head();
    let output = ask(&board, "Sort by title?", "local_0a1b", &[]);
    let question = output["path"].as_str().unwrap();
    assert_eq!(committed(&board, before), [file(question)]);
    assert_eq!(stored(&board, &timer(question)), None);
}

#[test]
fn needed_by_outside_utc_or_without_a_time_is_refused() {
    let board = timed_board();
    let before = board.head();
    for given in [
        "2099-01-01T09:00:00+01:00",
        "2099-01-01",
        "2099-01-01T25:00:00Z",
        "tomorrow",
    ] {
        let flags = [
            "--question",
            "Renew?",
            "--refs",
            "/projects/a",
            "--session",
            "local_0a1b",
            "--needed_by",
            given,
        ];
        let refused = board.refusal("plans.ask", &flags);
        assert_eq!(
            refused["code"], "board::plugin::bad_input",
            "{given}: {refused}"
        );
    }
    assert_eq!(board.head(), before);
    assert!(!board.board.workdir().join("questions").exists());
    assert!(!board.board.workdir().join("needed-by").exists());
    let filed = ask(&board, "Renew?", "local_0a1b", &["--needed_by", SOON]);
    assert_eq!(filed["outcome"], "filed", "{filed}");
}

/// Questions under /projects/a: an old plain one, one that blocks a change
/// that is going on, and two with a time each, the later time asked first.
fn ordered_board() -> Fixture {
    let board = Fixture::enabling(&["plans", "changes"]);
    let change =
        json!({"$type": "changes/change/v1", "title": "Work", "mount": "/", "phase": "build"});
    let at =
        |day: u8, fields: &Value| question("open", &format!("2026-10-0{day}T09:00:00Z"), fields);
    board
        .write("changes/going.json", &change.to_string())
        .write("projects/a/questions/plain.json", &at(1, &json!({})))
        .write(
            "projects/a/questions/blocking.json",
            &at(2, &json!({"blocks": "/changes/going"})),
        )
        .write("projects/a/questions/later.json", &at(3, &json!({})))
        .write("projects/a/questions/sooner.json", &at(4, &json!({})));
    for (name, time) in [("later", LATER), ("sooner", SOON)] {
        let record = needed(&format!("/projects/a/questions/{name}"), time);
        board.write(
            &format!("projects/a/needed-by/{name}.json"),
            &record.to_string(),
        );
    }
    board
}

#[test]
fn open_puts_timed_questions_first_nearest_first_and_critical() {
    let board = ordered_board();
    let (paths, output) = listed(&board, &[]);
    assert_eq!(
        paths,
        [
            "/projects/a/questions/sooner",
            "/projects/a/questions/later",
            "/projects/a/questions/blocking",
            "/projects/a/questions/plain",
        ]
    );
    let questions = output["questions"].as_array().unwrap();
    let shown: Vec<_> = (questions.iter())
        .map(|each| (&each["critical"], each.get("needed_by"), each.get("passed")))
        .collect();
    assert_eq!(
        shown,
        [
            (&json!(true), Some(&json!(SOON)), Some(&json!(false))),
            (&json!(true), Some(&json!(LATER)), Some(&json!(false))),
            (&json!(true), None, None),
            (&json!(false), None, None),
        ]
    );
    // The waiting line counts both timed questions as blocking.
    let waiting = board.call("plans.waiting", &[]);
    assert_eq!(
        (&waiting["total"], &waiting["blocking"]),
        (&json!(4), &json!(3))
    );
    assert_eq!(
        waiting["line"],
        "4 questions are waiting for you, 3 of them blocking work. Run /ask to answer them."
    );
}

#[test]
fn a_passed_time_stays_first_and_critical_and_says_passed() {
    let board = ordered_board();
    let record = needed("/projects/a/questions/later", PAST);
    board.write("projects/a/needed-by/later.json", &record.to_string());
    let (paths, output) = listed(&board, &[]);
    assert_eq!(paths[0], "/projects/a/questions/later");
    let first = &output["questions"][0];
    assert_eq!(
        (&first["critical"], &first["needed_by"], &first["passed"]),
        (&json!(true), &json!(PAST), &json!(true))
    );
    assert_eq!(output["questions"][1]["passed"], json!(false));
}

#[test]
fn a_joining_asker_with_a_sooner_time_rewrites_only_the_time_and_a_later_time_leaves_it() {
    let board = timed_board();
    let asked = question(
        "open",
        "2026-10-01T09:00:00Z",
        &json!({
        "$type": "plans/question/v3", "question": "Renew the sign-in?", "refs": ["/projects/a.md"]}),
    );
    let question = "/projects/a/questions/q";
    board.write(&file(question), &asked);
    board.committing();
    let time = timer(question);
    assert_eq!(time, "/projects/a/needed-by/q");

    // The first asker's own time is written beside the question it joins.
    let before = board.head();
    let joined = ask(
        &board,
        "Renew the sign-in?",
        "local_0a1b",
        &["--needed_by", LATER],
    );
    assert_eq!(
        (&joined["outcome"], &joined["path"]),
        (&json!("merged"), &json!(question))
    );
    assert_eq!(committed(&board, before), [file(&time)]);
    assert_eq!(stored(&board, &time), Some(needed(question, LATER)));

    // A later time leaves it, and writes nothing.
    let before = board.head();
    ask(
        &board,
        "Renew the sign-in?",
        "local_0c2d",
        &["--needed_by", "2099-12-01T09:00:00Z"],
    );
    assert_eq!(stored(&board, &time), Some(needed(question, LATER)));
    let after = stored(&board, question).unwrap();
    assert_eq!(after["also_by"], json!([{"session": "local_0c2d"}]));
    assert_ne!(board.head(), before, "joining still adds the asker");
    assert_eq!(committed(&board, before), [file(question)]);

    // A sooner time rewrites only the time.
    let before = board.head();
    ask(
        &board,
        "Renew the sign-in?",
        "local_0c2d",
        &["--needed_by", SOON],
    );
    assert_eq!(committed(&board, before), [file(&time)]);
    assert_eq!(stored(&board, &time), Some(needed(question, SOON)));
    assert_eq!(stored(&board, question).unwrap(), after);
}

#[test]
fn a_time_whose_question_is_answered_withdrawn_or_missing_is_ignored() {
    let board = Fixture::enabling(&["plans"]);
    let answer = json!({"$type": "plans/answer/v3", "question": "/projects/a/questions/answered",
        "words": "Renew it.", "answered": "2026-10-02T09:00:00Z"});
    board
        .write("projects/a/questions/answered.json", &open(&json!({})))
        .write("projects/a/answers/answered.json", &answer.to_string())
        .write(
            "projects/a/questions/withdrawn.json",
            &question("withdrawn", "2026-10-01T09:00:00Z", &json!({})),
        )
        .write("projects/a/questions/plain.json", &open(&json!({})));
    for name in ["answered", "withdrawn", "missing"] {
        let record = needed(&format!("/projects/a/questions/{name}"), SOON);
        board.write(
            &format!("projects/a/needed-by/{name}.json"),
            &record.to_string(),
        );
    }
    let (paths, output) = listed(&board, &[]);
    assert_eq!(paths, ["/projects/a/questions/plain"]);
    assert_eq!(output["questions"][0]["critical"], json!(false));
    assert_eq!(output["questions"][0].get("needed_by"), None);
    assert_eq!(output["unreadable"], json!(0));
    let waiting = board.call("plans.waiting", &[]);
    assert_eq!(
        (&waiting["total"], &waiting["blocking"]),
        (&json!(1), &json!(0))
    );
    // Each record stays beside its question, and only the one whose
    // question is missing names nothing.
    let checked = board.checked("/projects/a/needed-by/");
    assert_eq!(checked["/projects/a/needed-by/answered"], None);
    assert_eq!(checked["/projects/a/needed-by/withdrawn"], None);
    assert_eq!(
        checked["/projects/a/needed-by/missing"].as_deref(),
        Some("board::ref::dangling")
    );
}

#[test]
fn a_timed_question_is_answered_and_its_answer_is_the_source_of_workflow_approve() {
    let mut board = Fixture::enabling(&["tasks", "workflow", "plans"]);
    board.runs_board = true;
    let workflow = json!({"$type": "workflow/workflow/v1", "title": "Development", "steps": [
        {"name": "plan", "actor": "owner", "brief": "Plan {change}."},
        {"name": "build", "actor": "agent", "brief": "Build {change}."}]});
    board
        .write("workflows/development.json", &workflow.to_string())
        .write("projects/a.md", "# A\n")
        .write("tasks/fix-the-sync.md", "---\n$type: \"tasks/task/v3\"\ntitle: \"Fix the sync\"\nstatus: \"open\"\n---\n\nThe task.\n");
    board.call(
        "workflow.start",
        &[
            "--task",
            "/tasks/fix-the-sync.md",
            "--workflow",
            "/workflows/development",
        ],
    );
    board.write("changes/fix-the-sync/plan.md", "# Plan\n\nFix it.\n");
    let asked = ask(
        &board,
        "Build the sync fix?",
        "local_0a1b",
        &["--needed_by", SOON],
    );
    let question = asked["path"].as_str().unwrap();
    assert_eq!(listed(&board, &[]).1["questions"][0]["needed_by"], SOON);
    let answered = board.call(
        "plans.answer",
        &[
            "--path",
            question,
            "--option",
            "none",
            "--words",
            "Build it.",
            "--person",
            "ana",
        ],
    );
    let answer = answered["answer"].as_str().unwrap();
    assert_eq!(listed(&board, &[]).0, Vec::<String>::new());
    let approved = board.call(
        "workflow.approve",
        &[
            "--change",
            "/changes/fix-the-sync",
            "--plan",
            "/changes/fix-the-sync/plan.md",
            "--through",
            "build",
            "--words",
            "Build it.",
            "--after",
            "none",
            "--person",
            "ana",
            "--source",
            answer,
        ],
    );
    let at = approved["path"].as_str().unwrap();
    assert_eq!(stored(&board, at).unwrap()["source"], answer);
    assert_eq!(board.checked(at), codes(&[(at, None)]));
}

/// An asker whose question the owner already answered gets the answer, and
/// no time is written.
#[test]
fn an_answered_outcome_writes_no_time() {
    let board = timed_board();
    let filed = ask(&board, "Renew the sign-in?", "local_0a1b", &[]);
    let question = filed["path"].as_str().unwrap();
    board.call(
        "plans.answer",
        &[
            "--path",
            question,
            "--option",
            "none",
            "--words",
            "Renew it.",
        ],
    );
    let before = board.head();
    let again = ask(
        &board,
        "Renew the sign-in?",
        "local_0c2d",
        &["--needed_by", SOON],
    );
    assert_eq!(again["outcome"], "answered", "{again}");
    assert_eq!(board.head(), before);
    assert_eq!(stored(&board, &timer(question)), None);
}

/// The time of a question in a folder named `needed-by` goes in that
/// folder's own `needed-by/`, and `open` reads it back; a question outside a
/// `questions/` folder gets no time and is left as it was.
#[test]
fn only_the_last_questions_folder_names_the_time_and_a_question_outside_one_gets_none() {
    let board = timed_board();
    let words = |text: &str| {
        question(
            "open",
            "2026-10-01T09:00:00Z",
            &json!({"$type": "plans/question/v3", "question": text, "refs": ["/projects/a.md"]}),
        )
    };
    board
        .write(
            "projects/needed-by/questions/q.json",
            &words("Renew the sign-in?"),
        )
        .write("projects/a/inbox/q.json", &words("Move the backup?"));
    board.committing();
    let joined = ask(
        &board,
        "Renew the sign-in?",
        "local_0a1b",
        &["--needed_by", SOON],
    );
    assert_eq!(
        joined["path"], "/projects/needed-by/questions/q",
        "{joined}"
    );
    let time = "/projects/needed-by/needed-by/q";
    assert_eq!(
        stored(&board, time),
        Some(needed("/projects/needed-by/questions/q", SOON))
    );
    let (paths, output) = listed(&board, &[]);
    assert_eq!(paths[0], "/projects/needed-by/questions/q");
    assert_eq!(output["questions"][0]["needed_by"], SOON);

    let before = board.head();
    let outside = ask(
        &board,
        "Move the backup?",
        "local_0a1b",
        &["--needed_by", SOON],
    );
    assert_eq!(outside["path"], "/projects/a/inbox/q", "{outside}");
    assert_eq!(board.head(), before);
    assert!(!board.board.workdir().join("projects/a/needed-by").exists());
}

/// A time record that does not meet its schema gives its question no time.
#[test]
fn a_time_record_board_marks_invalid_gives_no_time() {
    let board = Fixture::enabling(&["plans"]);
    let record = needed("/projects/a/questions/q", "2099-01-01T09:00:00+01:00");
    board
        .write("projects/a/questions/q.json", &open(&json!({})))
        .write("projects/a/needed-by/q.json", &record.to_string());
    let (_, output) = listed(&board, &[]);
    assert_eq!(output["questions"][0].get("needed_by"), None);
    assert_eq!(output["questions"][0]["critical"], json!(false));
}
