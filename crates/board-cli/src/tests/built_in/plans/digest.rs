//! The order `plans.open` lists questions in, which of them block active
//! work, which it cannot read, and what `plans.waiting` says of them.

use super::context::about;
use super::*;

/// A change in `phase`.
fn change(phase: &str) -> String {
    json!({"$type": "changes/change/v1", "title": "Work", "mount": "/", "phase": phase}).to_string()
}

/// The questions that `plans.open` marks critical.
fn critical(board: &Fixture) -> Vec<String> {
    let (_, output) = listed(board, &[]);
    (output["questions"].as_array().unwrap().iter())
        .filter(|question| question["critical"] == json!(true))
        .map(|question| question["path"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn projects_with_critical_questions_come_first_and_each_contexts_questions_stay_together() {
    let board = Fixture::enabling(&["plans", "changes"]);
    let at =
        |day: u8, fields: &Value| question("open", &format!("2026-10-0{day}T09:00:00Z"), fields);
    board
        .write("changes/going.json", &change("build"))
        .write("projects/a.md", "# A\n")
        .write("projects/b.md", "# B\n")
        .write("projects/a/questions/1.json", &at(1, &json!({})))
        .write(
            "projects/b/questions/3.json",
            &at(3, &json!({"blocks": "/changes/going"})),
        )
        .write("projects/b/questions/2.json", &at(2, &json!({})))
        .write(
            "questions/4.json",
            &at(
                4,
                &json!({"$type": "plans/question/v2", "refs": ["/projects/a.md"]}),
            ),
        )
        .write(
            "questions/5.json",
            &at(
                5,
                &json!({"$type": "plans/question/v2", "refs": ["/projects/b.md"]}),
            ),
        );
    let (paths, output) = listed(&board, &[]);
    assert_eq!(
        paths,
        [
            "/projects/b/questions/3",
            "/projects/b/questions/2",
            "/questions/5",
            "/projects/a/questions/1",
            "/questions/4",
        ]
    );
    let questions = output["questions"].as_array().unwrap();
    let projects: Vec<&Value> = questions.iter().map(|each| &each["project"]).collect();
    assert_eq!(
        projects,
        [
            "/projects/b",
            "/projects/b",
            "/projects/b",
            "/projects/a",
            "/projects/a"
        ]
    );
    assert_eq!(questions[2]["refs"], json!(["/projects/b.md"]));
    assert_eq!(
        listed(&board, &["--limit", "2"]).0,
        ["/projects/b/questions/3", "/projects/b/questions/2"]
    );
}

#[test]
fn the_same_instant_in_other_offsets_is_ordered_by_path() {
    let board = board();
    for (name, asked) in [
        ("c", "2026-10-01T09:00:00Z"),
        ("a", "2026-10-01T11:00:00+02:00"),
        ("b", "2026-10-01T08:59:59Z"),
    ] {
        board.write(
            &format!("projects/a/questions/{name}.json"),
            &question("open", asked, &json!({})),
        );
    }
    assert_eq!(
        listed(&board, &[]).0,
        [
            "/projects/a/questions/b",
            "/projects/a/questions/a",
            "/projects/a/questions/c"
        ]
    );
}

/// A question is critical while the change or task it blocks is going, in
/// every version of each, and not once the work ended, names nothing, has
/// no state, or is another record.
#[test]
fn a_question_is_critical_while_the_change_or_task_it_blocks_is_going() {
    let board = Fixture::enabling(&["plans", "changes", "tasks"]);
    let v3 = |step: &str| json!({"$type": "changes/change/v3", "step": step}).to_string();
    let task = |version: u8, status: &str| {
        format!("---\n$type: tasks/task/v{version}\ntitle: Work\nstatus: {status}\n---\nBody.\n")
    };
    board
        .write("changes/going.json", &change("build"))
        .write("changes/done.json", &change("done"))
        .write("changes/dropped.json", &change("dropped"))
        .write("changes/v3-going.json", &v3("write-it"))
        .write("changes/v3-done.json", &v3("done"))
        .write(
            "changes/stateless.json",
            r#"{"$type": "changes/change/v3", "phase": "build"}"#,
        )
        .write("tasks/v2-open.md", &task(2, "open"))
        .write("tasks/v2-done.md", &task(2, "done"))
        .write("tasks/v3-open.md", &task(3, "open"))
        .write("tasks/v3-dropped.md", &task(3, "dropped"))
        .write("notes/other.md", "# A note\n");
    for work in [
        "/changes/going",
        "/changes/done",
        "/changes/dropped",
        "/changes/v3-going",
        "/changes/v3-done",
        "/changes/stateless",
        "/changes/missing",
        "/tasks/v2-open.md",
        "/tasks/v2-done.md",
        "/tasks/v3-open.md",
        "/tasks/v3-dropped.md",
        "/notes/other.md",
        "/orders/guarded",
    ] {
        let name = work.rsplit('/').next().unwrap().trim_end_matches(".md");
        board.write(
            &format!("projects/a/questions/{name}.json"),
            &open(&json!({"$type": "plans/question/v2", "blocks": work})),
        );
    }
    let mut found = critical(&board);
    found.sort();
    assert_eq!(
        found,
        ["going", "v2-open", "v3-going", "v3-open"]
            .map(|name| format!("/projects/a/questions/{name}"))
    );
    let mut swept = board.call("plans.sweep", &[])["withdrawn"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| each["path"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    swept.sort();
    assert_eq!(
        swept,
        ["done", "dropped", "v2-done", "v3-done", "v3-dropped"]
            .map(|name| format!("/projects/a/questions/{name}"))
    );
}

/// A question may block any record, such as a later version of a change.
#[test]
fn a_v2_question_blocks_any_record_and_its_v1_twin_only_a_change_or_a_task() {
    let board = board();
    board
        .write("projects/a/questions/other.json", &open(&json!({})))
        .write(
            "questions/v2.json",
            &open(&json!({"$type": "plans/question/v2", "blocks": "/projects/a/questions/other"})),
        )
        .write(
            "questions/v1.json",
            &open(&json!({"blocks": "/projects/a/questions/other"})),
        );
    assert_eq!(
        board.checked("/questions/"),
        codes(&[
            ("/questions/v1", Some("board::ref::wrong_type")),
            ("/questions/v2", None),
        ])
    );
}

/// A mounted question's `blocks` is read from its own board's root, where
/// the twin in this board finds no change.
#[test]
fn a_mounted_questions_blocks_is_read_from_its_own_boards_root() {
    let board = board();
    let blocking = open(&json!({"blocks": "/changes/w"}));
    let files = [
        ("changes/w.json", change("build")),
        ("projects/a/questions/q.json", blocking.clone()),
    ];
    let (library, commit) = repository(&["plans", "workflow"], &files);
    mount(&board, "lib.json", &library, commit);
    board.write("projects/a/questions/root.json", &blocking);
    assert_eq!(critical(&board), ["/lib/projects/a/questions/q"]);
}

/// A question of a mounted board whose schema admits any object is read
/// only in the shape `open` returns, and its twin is read.
#[test]
fn a_misshapen_question_is_unreadable_and_its_well_formed_twin_is_read() {
    let option = |fields: Value| json!({"options": [fields]});
    let twins = [
        (
            json!({"asked": "2026-02-30T09:00:00Z"}),
            json!({"asked": "2026-02-28T09:00:00Z"}),
        ),
        (
            json!({"asked": 20_261_001}),
            json!({"asked": "2026-10-01T09:00:00.123456789Z"}),
        ),
        (json!({"question": 1}), json!({"question": ""})),
        (json!({"by": {}}), json!({"by": {"program": "codex"}})),
        (
            json!({"by": {"person": 1}}),
            json!({"by": {"person": "Ana B"}}),
        ),
        (
            json!({"also_by": "ana"}),
            json!({"also_by": [{"person": "ana"}]}),
        ),
        (
            json!({"recommendation": 1}),
            json!({"recommendation": null}),
        ),
        (
            json!({"blocks": ["release"]}),
            json!({"blocks": "the release"}),
        ),
        (
            json!({"refs": "/projects/a"}),
            json!({"refs": ["/projects/a"]}),
        ),
        (json!({"options": null}), json!({"options": []})),
        (
            option(json!({"id": "a", "text": "A", "why": "w"})),
            option(json!({"id": "a", "text": "A"})),
        ),
        (
            option(json!({"id": "", "text": "A"})),
            option(json!({"id": "a", "text": "A", "refs": [], "clears": []})),
        ),
        (
            option(json!(["a", "A"])),
            option(json!({"id": "a", "text": "A"})),
        ),
        (
            option(json!({"id": "a", "text": "A", "approves": 1})),
            option(json!({"id": "a", "text": "A", "approves": "/p/1"})),
        ),
        (
            option(json!({"id": "a", "text": "A", "clears": [{"conformance": "/c/1"}]})),
            option(
                json!({"id": "a", "text": "A", "clears": [{"conformance": "/c/1", "difference": "d"}]}),
            ),
        ),
        (
            option(json!({"id": "a", "text": "A", "refs": "/e/1"})),
            option(json!({"id": "a", "text": "A", "refs": ["/e/1"]})),
        ),
    ];
    let any = r#"{"type": "object"}"#.to_owned();
    let mut files = vec![
        (
            ".board/types/plans/question/v1.schema.json".to_owned(),
            any.clone(),
        ),
        ("questions/list.json".to_owned(), "[]".to_owned()),
    ];
    let mut whole = Vec::new();
    for (at, (misshapen, twin)) in twins.iter().enumerate() {
        files.push((format!("questions/bad-{at:02}.json"), open(misshapen)));
        files.push((format!("questions/good-{at:02}.json"), open(twin)));
        whole.push(format!("/lib/questions/good-{at:02}"));
    }
    let files: Vec<(&str, String)> = (files.iter())
        .map(|(path, text)| (path.as_str(), text.clone()))
        .collect();
    let board = board();
    let (library, commit) = repository(&[], &files);
    mount(&board, "lib.json", &library, commit);
    let (mut paths, output) = listed(&board, &[]);
    paths.sort();
    assert_eq!(paths, whole);
    assert_eq!(output["unreadable"], twins.len());
}

/// What an option means in typed fields is listed with it.
#[test]
fn an_option_with_typed_fields_is_listed_with_them_and_a_plain_option_without() {
    let board = board();
    let typed = json!({"id": "a", "text": "A", "approves": "/changes/t/plans/1",
        "clears": [{"conformance": "/changes/t/ux/1", "difference": "d"}], "refs": ["/evals/e"]});
    let options = json!([typed, {"id": "b", "text": "B", "refs": []}]);
    board.write(
        "questions/q.json",
        &open(&json!({"$type": "plans/question/v2", "options": options})),
    );
    let (_, output) = listed(&board, &[]);
    assert_eq!(
        output["questions"][0]["options"],
        json!([typed, {"id": "b", "text": "B"}])
    );
}

#[test]
fn waiting_says_how_many_wait_how_many_block_work_and_how_many_cannot_be_read() {
    let invalid = || open(&json!({"asked": "never"}));
    let blocking = || open(&json!({"blocks": "/changes/going"}));
    let plain = || open(&json!({}));
    let cases: [(&[String], [u8; 3], &str); 7] = [
        (&[], [0, 0, 0], "No questions are waiting for you."),
        (
            &[plain()],
            [1, 0, 0],
            "1 question is waiting for you. Run /ask to answer it.",
        ),
        (
            &[plain(), plain()],
            [2, 0, 0],
            "2 questions are waiting for you. Run /ask to answer them.",
        ),
        (
            &[blocking()],
            [1, 1, 0],
            "1 question is waiting for you and blocks work. Run /ask to answer it.",
        ),
        (
            &[blocking(), plain(), blocking()],
            [3, 2, 0],
            "3 questions are waiting for you, 2 of them blocking work. Run /ask to answer them.",
        ),
        (
            &[invalid()],
            [0, 0, 1],
            "1 question is waiting for you but cannot be read. Run `board check` on it.",
        ),
        (
            &[blocking(), invalid()],
            [1, 1, 1],
            "1 question is waiting for you and blocks work, and 1 more cannot be read. Run /ask to answer it.",
        ),
    ];
    for (questions, [total, blocking, unreadable], line) in cases {
        let board = Fixture::enabling(&["plans", "changes"]);
        board.write("changes/going.json", &change("build"));
        for (at, question) in questions.iter().enumerate() {
            board.write(&format!("projects/a/questions/{at}.json"), question);
        }
        assert_eq!(
            board.call("plans.waiting", &[]),
            json!({"total": total, "blocking": blocking, "unreadable": unreadable, "stalled": 0,
                "approvals_unreadable": false, "elsewhere": 0, "line": line})
        );
        let (_, output) = listed(&board, &[]);
        assert_eq!(output["total"], total, "waiting counts what open lists");
        assert_eq!(output["unreadable"], unreadable);
    }
}

/// `question` names its repository or project in `refs`, its context first.
#[test]
fn a_v2_question_holds_refs_and_any_author_and_its_v1_twin_holds_neither() {
    let board = board();
    board
        .write("projects/a.md", "# A\n")
        .write("questions/refs.json", &about(&["/projects/a.md"]))
        .write(
            "questions/v1-refs.json",
            &open(&json!({"refs": ["/projects/a.md"]})),
        )
        .write(
            "questions/agent.json",
            &open(&json!({"$type": "plans/question/v2", "by": {"agent": "lane 1"}})),
        )
        .write(
            "questions/v1-agent.json",
            &open(&json!({"by": {"agent": "lane 1"}})),
        )
        .write(
            "questions/nobody.json",
            &open(&json!({"$type": "plans/question/v2", "by": {}})),
        );
    assert_eq!(
        board.checked("/questions/"),
        codes(&[
            ("/questions/agent", None),
            ("/questions/nobody", INVALID),
            ("/questions/refs", None),
            ("/questions/v1-agent", INVALID),
            ("/questions/v1-refs", INVALID),
        ])
    );
}
