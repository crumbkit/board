//! The plans plugin through the binary: what `plans.open` lists, what
//! `plans.answer` and `plans.withdraw` record, and what the shipped schemas
//! admit. Most were the
//! plugin's pytest parity suite.

use super::*;

const INVALID: Option<&str> = Some("board::record::invalid");

fn board() -> Fixture {
    Fixture::enabling(&["plans"])
}

/// A `plans/question/v1` record in `status`, asked at `asked`, with
/// `fields` added or replacing its own.
fn question(status: &str, asked: &str, fields: &Value) -> String {
    record(
        json!({
            "$type": "plans/question/v1",
            "question": "Which way?",
            "by": {"session": "local_0a1b"},
            "asked": asked,
            "status": status,
        }),
        fields,
    )
}

/// An open question asked on 2026-10-01 with `fields`.
fn open(fields: &Value) -> String {
    question("open", "2026-10-01T09:00:00Z", fields)
}

/// A `plans/decision/v1` record with a reason, and `fields`.
fn decision(fields: &Value) -> String {
    record(
        json!({
            "$type": "plans/decision/v1",
            "decision": "Do it.",
            "why": "It is needed.",
            "by": {"session": "local_0a1b"},
            "decided": "2026-10-01T09:00:00Z",
        }),
        fields,
    )
}

/// The paths of the questions `plans.open` lists with `flags`, and its output.
fn listed(board: &Fixture, flags: &[&str]) -> (Vec<String>, Value) {
    let output = board.call("plans.open", flags);
    let paths = (output["questions"].as_array().unwrap().iter())
        .map(|question| question["path"].as_str().unwrap().to_owned())
        .collect();
    (paths, output)
}

#[test]
fn open_lists_open_questions_oldest_first_and_leaves_out_answered_and_withdrawn_ones() {
    let board = board();
    board
        .write(
            "projects/a/questions/late.json",
            &question("open", "2026-10-03T09:00:00Z", &json!({})),
        )
        .write("projects/a/questions/early.json", &open(&json!({})))
        .write(
            "projects/a/questions/done.json",
            &question("open", "2026-10-01T09:00:00Z", &json!({})),
        )
        .write(
            "projects/a/answers/done.json",
            &answer("/projects/a/questions/done", &json!({})),
        )
        .write(
            "projects/a/questions/gone.json",
            &question("withdrawn", "2026-10-01T09:00:00Z", &json!({})),
        );
    let (paths, output) = listed(&board, &[]);
    assert_eq!(
        paths,
        ["/projects/a/questions/early", "/projects/a/questions/late"]
    );
    assert_eq!(
        (
            &output["total"],
            &output["truncated"],
            &output["unreadable"]
        ),
        (&json!(2), &json!(false), &json!(0))
    );
}

#[test]
fn open_shows_what_the_owner_needs_to_answer() {
    let board = board();
    let options = json!([{"id": "a", "text": "Go."}, {"id": "b", "text": "Stay."}]);
    let fields = json!({"options": options, "recommendation": "a", "why": "It ships.", "blocked_work": "step 2"});
    board.write("projects/a/questions/q.json", &open(&fields));
    let (_, output) = listed(&board, &[]);
    assert_eq!(
        output["questions"],
        json!([{
            "path": "/projects/a/questions/q",
            "question": "Which way?",
            "asked": "2026-10-01T09:00:00Z",
            "session": "local_0a1b",
            "also_asked": [],
            "options": options,
            "recommendation": "a",
            "why": "It ships.",
            "blocks": null,
            "blocked_work": "step 2",
            "note": null,
            "mount": null,
            "context_path": null,
            "project": "/projects/a",
            "critical": false,
        }])
    );
}

#[test]
fn answer_records_the_owners_choice_and_open_no_longer_lists_the_question() {
    let board = board();
    let options = json!([{"id": "a", "text": "Go."}, {"id": "b", "text": "Stay."}]);
    board.write(
        "projects/a/questions/q.json",
        &open(&json!({"options": options})),
    );
    let flags = [
        "--path",
        "/projects/a/questions/q",
        "--option",
        "b",
        "--written_by",
        "board-app/phone",
    ];
    let output = board.call("plans.answer", &flags);
    assert_eq!(
        (&output["answer"], &output["choice"], &output["words"]),
        (
            &json!("/projects/a/answers/q"),
            &json!("b"),
            &json!("Stay.")
        )
    );
    let recorded: Value = serde_json::from_str(&board.read("projects/a/answers/q.json")).unwrap();
    assert_eq!(recorded["written_by"], "board-app/phone");
    assert_eq!(recorded["answered"], output["answered"]);
    let asked: Value = serde_json::from_str(&board.read("projects/a/questions/q.json")).unwrap();
    assert_eq!(
        asked["status"], "open",
        "the answer, not the status, says it is answered"
    );
    assert_eq!(listed(&board, &[]).0, Vec::<String>::new());
    assert_eq!(
        board.checked("/projects/a/"),
        codes(&[
            ("/projects/a/answers/q", None),
            ("/projects/a/questions/q", None),
        ])
    );
}

#[test]
fn withdraw_records_the_reason_and_open_no_longer_lists_the_question() {
    let board = board();
    board.write("projects/a/questions/q.json", &open(&json!({})));
    let flags = ["--path", "/projects/a/questions/q", "--reason", "Stale."];
    let output = board.call("plans.withdraw", &flags);
    assert_eq!(
        output,
        json!({"question": "/projects/a/questions/q", "reason": "Stale."})
    );
    let asked: Value = serde_json::from_str(&board.read("projects/a/questions/q.json")).unwrap();
    assert_eq!(
        (&asked["status"], &asked["withdrawn_reason"]),
        (&json!("withdrawn"), &json!("Stale."))
    );
    assert_eq!(listed(&board, &[]).0, Vec::<String>::new());
    assert_eq!(
        board.checked("/projects/a/"),
        codes(&[("/projects/a/questions/q", None)])
    );
    let refused = board.refusal("plans.withdraw", &flags);
    assert_eq!(refused["code"], "plans::withdraw::not_open", "{refused}");
}

#[test]
fn answer_refuses_an_option_the_question_does_not_offer_and_records_one_it_does() {
    let board = board();
    let options = json!([{"id": "a", "text": "Go."}]);
    board.write(
        "projects/a/questions/q.json",
        &open(&json!({"options": options})),
    );
    let flags = |option| ["--path", "/projects/a/questions/q", "--option", option];
    let refused = board.refusal("plans.answer", &flags("c"));
    assert_eq!(
        refused["code"], "plans::answer::unknown_option",
        "{refused}"
    );
    let output = board.call("plans.answer", &flags("a"));
    assert_eq!(output["choice"], "a");
}

#[test]
fn open_lists_only_questions_under_the_path_it_is_given() {
    let board = board();
    board
        .write("projects/a/questions/q.json", &open(&json!({})))
        .write("projects/ab/questions/q.json", &open(&json!({})));
    for path in ["/projects/a", "/projects/a/"] {
        assert_eq!(
            listed(&board, &["--path", path]).0,
            ["/projects/a/questions/q"],
            "{path}"
        );
    }
}

#[test]
fn open_returns_at_most_the_limit_and_says_how_many_it_left_out() {
    let board = board();
    for day in 1..=3 {
        let asked = format!("2026-10-0{day}T09:00:00Z");
        board.write(
            &format!("projects/a/questions/{day}.json"),
            &question("open", &asked, &json!({})),
        );
    }
    let (paths, output) = listed(&board, &["--limit", "2"]);
    assert_eq!(
        paths,
        ["/projects/a/questions/1", "/projects/a/questions/2"]
    );
    assert_eq!(
        (&output["total"], &output["truncated"]),
        (&json!(3), &json!(true))
    );
}

#[test]
fn a_question_whose_only_fault_is_a_dangling_reference_is_listed_and_an_invalid_one_is_not() {
    let board = board();
    board
        .write(
            "projects/a/questions/dangling.json",
            &open(&json!({"context_path": "/projects/a/missing.md"})),
        )
        .write(
            "projects/a/questions/bad.json",
            &open(&json!({"by": {"program": "codex"}})),
        );
    let (paths, output) = listed(&board, &[]);
    assert_eq!(paths, ["/projects/a/questions/dangling"]);
    assert_eq!(output["unreadable"], 1);
}

#[test]
fn a_question_asked_at_a_time_python_cannot_read_is_unreadable_and_one_with_a_lowercase_z_is_listed()
 {
    let board = board();
    board
        .write(
            "projects/a/questions/leap.json",
            &question("open", "2026-12-31T23:59:60Z", &json!({})),
        )
        .write(
            "projects/a/questions/lower.json",
            &question("open", "2026-10-01t09:00:00z", &json!({})),
        );
    let (paths, output) = listed(&board, &[]);
    assert_eq!(paths, ["/projects/a/questions/lower"]);
    assert_eq!(output["unreadable"], 1);
}

#[test]
fn a_mounted_question_of_another_shape_is_unreadable_and_a_mounted_question_of_this_shape_is_listed()
 {
    let board = board();
    let misshapen = [
        (
            "projects/m/questions/naive.json",
            question("open", "2026-10-01T09:00:00", &json!({})),
        ),
        (
            "projects/m/questions/dated.json",
            question("open", "2026-10-01", &json!({})),
        ),
        (
            "projects/m/questions/offset.json",
            question("open", "2026-10-01T09:00:00+0000", &json!({})),
        ),
        (
            "projects/m/questions/strings.json",
            open(&json!({"options": ["a", "b"]})),
        ),
        (
            "projects/m/questions/number.json",
            open(&json!({"question": 5})),
        ),
    ];
    // The mounted board's question schema admits any object.
    let files: Vec<(&str, String)> = [
        (
            ".board/types/plans/question/v1.schema.json",
            r#"{"type": "object"}"#.to_owned(),
        ),
        ("projects/m/questions/fits.json", open(&json!({}))),
    ]
    .into_iter()
    .chain(misshapen.iter().cloned())
    .collect();
    let (library, commit) = repository(&[], &files);
    mount(&board, "lib.json", &library, commit);
    let (paths, output) = listed(&board, &[]);
    assert_eq!(paths, ["/lib/projects/m/questions/fits"]);
    assert_eq!(output["unreadable"], misshapen.len());
}

/// A mounted board's answer names its question by the question's path in
/// that board, so the question is answered: `open` leaves it out and
/// `answer` and `withdraw` refuse it, while its unanswered twin is listed.
#[test]
fn a_mounted_answer_naming_its_question_in_its_own_board_answers_it() {
    let board = board();
    // The mounted board's schemas admit any object.
    let files = [
        (
            ".board/types/plans/question/v1.schema.json",
            r#"{"type": "object"}"#.to_owned(),
        ),
        (
            ".board/types/plans/answer/v1.schema.json",
            r#"{"type": "object"}"#.to_owned(),
        ),
        ("projects/m/questions/done.json", open(&json!({}))),
        (
            "projects/m/answers/done.json",
            answer("/projects/m/questions/done", &json!({})),
        ),
        ("projects/m/questions/waiting.json", open(&json!({}))),
    ];
    let (library, commit) = repository(&[], &files);
    mount(&board, "lib.json", &library, commit);
    // The root board's question at the same path as the mounted one is not
    // the one the mounted answer names.
    board.write("projects/m/questions/done.json", &open(&json!({})));
    let (paths, _) = listed(&board, &[]);
    assert_eq!(
        paths,
        [
            "/lib/projects/m/questions/waiting",
            "/projects/m/questions/done"
        ]
    );
    // A different answer would replace the mounted answer, which a read-only
    // mount refuses to write; withdrawing an answered question is refused.
    let refused = board.refusal(
        "plans.answer",
        &[
            "--path",
            "/lib/projects/m/questions/done",
            "--option",
            "none",
            // The stored answer's words are Neither., so these differ.
            "--words",
            "Both.",
        ],
    );
    assert_eq!(refused["code"], "plans::board::refused", "{refused}");
    assert_eq!(refused["fields"]["code"], "board::put::through_mount");
    let refused = board.refusal(
        "plans.withdraw",
        &[
            "--path",
            "/lib/projects/m/questions/done",
            "--reason",
            "Stale.",
        ],
    );
    assert_eq!(refused["code"], "plans::withdraw::already_answered");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("/lib/projects/m/answers/done"),
        "{refused}"
    );
}

/// `plans.answer` writes through a mount into the question's own board, so
/// the answer names the question by its path there, which is how a
/// reference in that board is read; `open` then leaves the question out.
#[test]
fn an_answer_written_through_a_mount_names_its_question_in_that_board() {
    let board = board();
    // The mounted board commits its puts, its schemas admit any object, and
    // its working tree holds the commit, as a checkout would.
    let config = r#"{"$type": "board/config/v1", "commit_on_put": true}"#.to_owned();
    let any = r#"{"type": "object"}"#.to_owned();
    let files = [
        (".board/board.json", config),
        (".board/types/plans/question/v1.schema.json", any.clone()),
        (".board/types/plans/answer/v1.schema.json", any.clone()),
        (".board/types/plans/question/v2.schema.json", any.clone()),
        (".board/types/plans/answer/v2.schema.json", any),
        ("projects/m/questions/q.json", open(&json!({}))),
        ("projects/m/questions/waiting.json", open(&json!({}))),
    ];
    let library = Scenario::new();
    for (path, text) in &files {
        library.write(path, Item::File(text));
    }
    let tree: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    let commit = library.commit(&tree);
    library.track(commit).identified();
    mount(&board, "lib.json", &library, commit);
    let flags = [
        "--path",
        "/lib/projects/m/questions/q",
        "--option",
        "none",
        "--words",
        "Neither.",
    ];
    let output = board.call("plans.answer", &flags);
    assert_eq!(output["answer"], "/lib/projects/m/answers/q");
    let text = std::fs::read_to_string(library.workdir().join("projects/m/answers/q.json"));
    let recorded: Value = serde_json::from_str(&text.unwrap()).unwrap();
    assert_eq!(recorded["question"], "/projects/m/questions/q");
    let (paths, _) = listed(&board, &[]);
    assert_eq!(paths, ["/lib/projects/m/questions/waiting"]);
    let refused = board.refusal(
        "plans.withdraw",
        &[flags[0], flags[1], "--reason", "Stale."],
    );
    assert_eq!(
        refused["code"], "plans::withdraw::already_answered",
        "{refused}"
    );
}

#[test]
fn board_lists_plans_as_enabled_and_enabling_wrote_the_schemas_it_ships() {
    let board = board();
    let report = board.json(&["plugin", "list"]);
    let plugin = (report["data"].as_array().unwrap().iter())
        .find(|plugin| plugin["name"] == "plans")
        .unwrap();
    assert_eq!(
        (&plugin["status"], &plugin["enabled"]),
        (&json!("ok"), &json!(true))
    );
    let shipped = shipped("plans");
    assert_eq!(
        shipped.len(),
        5,
        "question and answer at v1 and v2, and decision"
    );
    for (path, text) in shipped {
        assert_eq!(unstamped(&board.read(&path)), text, "{path}");
    }
}

#[test]
fn a_decision_needs_a_reason_unless_a_hook_wrote_it_as_a_stub() {
    let board = board();
    let stub = json!({"why": "", "written_by": "runs/pr-create", "review": "wanted"});
    board
        .write("decisions/reasoned.json", &decision(&json!({})))
        .write("decisions/unreasoned.json", &decision(&json!({"why": ""})))
        .write("decisions/stub.json", &decision(&stub));
    assert_eq!(
        board.checked("/decisions/"),
        codes(&[
            ("/decisions/reasoned", None),
            ("/decisions/unreasoned", INVALID),
            ("/decisions/stub", None),
        ])
    );
}

#[test]
fn a_stub_still_carries_why_even_when_it_is_empty() {
    let board = board();
    let mut stub: Value = serde_json::from_str(&decision(
        &json!({"why": "", "written_by": "runs/pr-create"}),
    ))
    .unwrap();
    board.write("decisions/empty.json", &stub.to_string());
    stub.as_object_mut().unwrap().remove("why");
    board.write("decisions/missing.json", &stub.to_string());
    assert_eq!(
        board.checked("/decisions/"),
        codes(&[("/decisions/empty", None), ("/decisions/missing", INVALID)])
    );
}

#[test]
fn written_by_names_a_plugin_and_a_hook_and_nothing_else() {
    let board = board();
    board
        .write(
            "decisions/hooked.json",
            &decision(&json!({"written_by": "runs/pr-create"})),
        )
        .write(
            "decisions/prose.json",
            &decision(&json!({"written_by": "the runs hook"})),
        )
        .write(
            "decisions/empty.json",
            &decision(&json!({"written_by": ""})),
        );
    assert_eq!(
        board.checked("/decisions/"),
        codes(&[
            ("/decisions/hooked", None),
            ("/decisions/prose", INVALID),
            ("/decisions/empty", INVALID),
        ])
    );
}

#[test]
fn a_decision_keeps_the_fields_it_had_and_refuses_others() {
    let board = board();
    let full = json!({"alternatives": ["Wait."], "urls": ["https://example.com/pull/1"], "review": "wanted"});
    board.write("decisions/full.json", &decision(&full)).write(
        "decisions/extra.json",
        &decision(&json!({"owner": "someone"})),
    );
    assert_eq!(
        board.checked("/decisions/"),
        codes(&[("/decisions/full", None), ("/decisions/extra", INVALID)])
    );
}

#[test]
fn a_decision_refers_to_board_entries_in_refs_and_to_web_pages_in_urls() {
    let board = board();
    board
        .write("projects/a/questions/q.json", &open(&json!({})))
        .write(
            "decisions/ref.json",
            &decision(&json!({"refs": ["/projects/a/questions/q"]})),
        )
        .write(
            "decisions/ref-url.json",
            &decision(&json!({"refs": ["https://example.com/pull/1"]})),
        )
        .write(
            "decisions/url.json",
            &decision(&json!({"urls": ["https://example.com/pull/1"]})),
        )
        .write(
            "decisions/url-path.json",
            &decision(&json!({"urls": ["/projects/a/questions/q"]})),
        )
        .write(
            "decisions/url-hostless.json",
            &decision(&json!({"urls": ["https://"]})),
        );
    assert_eq!(
        board.checked("/decisions/"),
        codes(&[
            ("/decisions/ref", None),
            ("/decisions/ref-url", Some("board::ref::malformed")),
            ("/decisions/url", None),
            ("/decisions/url-path", INVALID),
            ("/decisions/url-hostless", INVALID),
        ])
    );
}

#[test]
fn a_question_is_open_or_withdrawn_and_names_an_asking_session_or_person() {
    let board = board();
    let asked = "2026-10-01T09:00:00Z";
    board
        .write("projects/a/questions/open.json", &open(&json!({})))
        .write(
            "projects/a/questions/withdrawn.json",
            &question("withdrawn", asked, &json!({})),
        )
        .write(
            "projects/a/questions/closed.json",
            &question("closed", asked, &json!({})),
        )
        .write(
            "projects/a/questions/answered.json",
            &question("answered", asked, &json!({})),
        )
        .write(
            "projects/a/questions/person.json",
            &open(&json!({"by": {"person": "someone"}})),
        )
        .write(
            "projects/a/questions/nameless.json",
            &open(&json!({"by": {"program": "codex"}})),
        );
    assert_eq!(
        board.checked("/projects/a/questions/"),
        codes(&[
            ("/projects/a/questions/open", None),
            ("/projects/a/questions/withdrawn", None),
            ("/projects/a/questions/closed", INVALID),
            ("/projects/a/questions/answered", INVALID),
            ("/projects/a/questions/person", None),
            ("/projects/a/questions/nameless", INVALID),
        ])
    );
}

/// The input `plans.ask` takes to ask "Ship it?" in project `a` as `by`.
fn asking(by: &Value) -> String {
    json!({"project": "a", "question": {"question": "Ship it?", "by": by}}).to_string()
}

/// `plans.ask` refuses a question whose `by` names only a program, and its
/// text lists the refused line with the field at fault. The twin asked by
/// a person is filed, and `plans.open` lists it with `person` and no
/// `session`.
#[test]
fn ask_lists_the_line_its_schema_refuses_and_files_the_twin_a_person_asked() {
    let board = board();
    let refused = board.run_with(
        &["call", "plans.ask"],
        &asking(&json!({"program": "codex"})),
    );
    let stderr = text(&refused.stderr);
    assert_eq!(refused.code, 1, "{stderr}");
    assert!(
        stderr.contains("line 1: board::record::invalid:"),
        "{stderr}"
    );
    assert!(stderr.contains("\"/by\""), "{stderr}");
    let filed = board.run_with(
        &["--json", "call", "plans.ask"],
        &asking(&json!({"person": "ana"})),
    );
    assert_eq!(filed.code, 0, "{}", text(&filed.stderr));
    let (_, output) = listed(&board, &[]);
    let question = &output["questions"][0];
    assert_eq!(question["person"], json!("ana"), "{output}");
    assert_eq!(question.get("session"), None, "{output}");
}

/// A `plans/answer/v1` record of the question at `question`, with `fields`.
fn answer(question: &str, fields: &Value) -> String {
    record(
        json!({
            "$type": "plans/answer/v1",
            "question": question,
            "words": "Neither.",
            "answered": "2026-10-02T09:00:00Z",
        }),
        fields,
    )
}

#[test]
fn an_answer_references_a_question() {
    let board = board();
    board
        .write("projects/a/questions/q.json", &open(&json!({})))
        .write("projects/a/questions/notes.md", "background")
        .write(
            "projects/a/answers/q.json",
            &answer("/projects/a/questions/q", &json!({})),
        )
        .write(
            "projects/a/answers/n.json",
            &answer("/projects/a/questions/notes.md", &json!({})),
        );
    assert_eq!(
        board.checked("/projects/a/answers/"),
        codes(&[
            ("/projects/a/answers/q", None),
            ("/projects/a/answers/n", Some("board::ref::wrong_type")),
        ])
    );
}

#[test]
fn an_answer_a_hook_wrote_names_the_plugin_and_hook() {
    let board = board();
    let by = |written_by: &str| {
        answer(
            "/projects/a/questions/q",
            &json!({"choice": "a", "words": "Merge", "written_by": written_by}),
        )
    };
    board
        .write("projects/a/questions/q.json", &open(&json!({})))
        .write("projects/a/answers/hooked.json", &by("plans/pane-answer"))
        .write("projects/a/answers/prose.json", &by("the pane"));
    assert_eq!(
        board.checked("/projects/a/answers/"),
        codes(&[
            ("/projects/a/answers/hooked", None),
            ("/projects/a/answers/prose", INVALID),
        ])
    );
}

/// A board with plans and changes enabled that holds the changes
/// `/changes/c` and `/changes/d`.
fn with_changes() -> Fixture {
    let board = Fixture::enabling(&["plans", "changes"]);
    for name in ["c", "d"] {
        let change = json!({
            "$type": "changes/change/v1", "title": name, "mount": "/", "phase": "plan",
        });
        board.write(&format!("changes/{name}.json"), &change.to_string());
    }
    board
}

#[test]
fn a_question_whose_blocks_is_prose_is_invalid_and_its_twin_with_a_change_and_blocked_work_passes()
{
    let board = with_changes();
    board.write(
        "projects/a/questions/prose.json",
        &open(&json!({"blocks": "the release"})),
    );
    board.write(
        "projects/a/questions/typed.json",
        &open(&json!({"blocks": "/changes/c", "blocked_work": "the release"})),
    );
    assert_eq!(
        board.checked("/projects/a/questions"),
        codes(&[
            ("/projects/a/questions/prose", Some("board::ref::malformed")),
            ("/projects/a/questions/typed", None),
        ])
    );
}

#[test]
fn open_returns_the_change_a_question_blocks_and_the_work_in_words() {
    let board = with_changes();
    board.write(
        "projects/a/questions/q.json",
        &open(&json!({"blocks": "/changes/c", "blocked_work": "the release"})),
    );
    let (_, output) = listed(&board, &[]);
    let question = &output["questions"][0];
    assert_eq!(question["blocks"], "/changes/c");
    assert_eq!(question["blocked_work"], "the release");
}

/// The questions the migration tests hold, by name.
fn questions_to_migrate(board: &Fixture) {
    let cases = [
        ("exact", json!({"blocks": "/changes/c"})),
        ("within", json!({"blocks": "the merge of /changes/c."})),
        ("prose", json!({"blocks": "the release"})),
        ("two", json!({"blocks": "/changes/c and /changes/d"})),
        ("none", json!({})),
        ("list", json!({"blocks": ["the release"]})),
        (
            "held",
            json!({"blocks": "the release", "blocked_work": "other words"}),
        ),
    ];
    for (name, fields) in cases {
        board.write(&format!("projects/a/questions/{name}.json"), &open(&fields));
    }
}

fn stored(board: &Fixture, name: &str) -> Value {
    serde_json::from_str(&board.read(&format!("projects/a/questions/{name}.json"))).unwrap()
}

#[test]
fn migrate_lists_what_it_would_do_and_writes_nothing_without_apply() {
    let board = with_changes();
    questions_to_migrate(&board);
    board.committing();
    let before = board.head();
    let dry = board.call("plans.migrate", &[]);
    assert_eq!(dry["applied"], false);
    assert_eq!(
        dry["rewritten"],
        json!([
            "/projects/a/questions/prose",
            "/projects/a/questions/two",
            "/projects/a/questions/within",
        ])
    );
    assert_eq!(
        (&dry["total"], &dry["truncated"], &dry["referenced"]),
        (&json!(3), &json!(false), &json!(1))
    );
    let unread = dry["unread"].as_array().unwrap();
    let named: Vec<(&str, &str)> = (unread.iter())
        .map(|each| {
            (
                each["path"].as_str().unwrap(),
                each["code"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        named,
        [
            ("/projects/a/questions/held", "plans::migrate::unread"),
            ("/projects/a/questions/list", "plans::migrate::unread"),
        ]
    );
    assert_eq!(board.head(), before);
    assert_eq!(stored(&board, "prose")["blocks"], "the release");
}

#[test]
fn migrate_with_apply_writes_one_bulk_commit_and_a_second_apply_writes_nothing() {
    let board = with_changes();
    questions_to_migrate(&board);
    board.committing();
    let before = board.head();
    let applied = board.call("plans.migrate", &["--apply", "true"]);
    assert_eq!(
        (&applied["applied"], &applied["total"]),
        (&json!(true), &json!(3))
    );
    assert_eq!(board.board.head().unwrap().parents, [before]);
    assert!(
        board
            .message()
            .ends_with("\n\nBoard-Bulk: migrate questions"),
        "{}",
        board.message()
    );
    let within = stored(&board, "within");
    assert_eq!(within["blocks"], "/changes/c");
    assert_eq!(within["blocked_work"], "the merge of /changes/c.");
    let prose = stored(&board, "prose");
    assert_eq!(prose.get("blocks"), None);
    assert_eq!(prose["blocked_work"], "the release");
    let two = stored(&board, "two");
    assert_eq!(two.get("blocks"), None);
    assert_eq!(two["blocked_work"], "/changes/c and /changes/d");
    assert_eq!(stored(&board, "exact")["blocks"], "/changes/c");
    assert_eq!(stored(&board, "held")["blocks"], "the release");
    assert_eq!(stored(&board, "list")["blocks"], json!(["the release"]));
    let checked = board.checked("/projects/a/questions");
    for name in ["exact", "within", "prose", "two", "none"] {
        assert_eq!(
            checked[&format!("/projects/a/questions/{name}")],
            None,
            "{name}"
        );
    }
    let head = board.head();
    let again = board.call("plans.migrate", &["--apply", "true"]);
    assert_eq!(again["total"], 0);
    assert_eq!(board.head(), head);
}

#[test]
fn a_decision_whose_ref_names_a_check_after_a_path_that_exists_checks_clean_and_its_twin_dangles() {
    let board = board();
    board.write("changes/x.json", &open(&json!({})));
    let waiver = |change: &str| {
        let by = json!({"person": "pat"});
        decision(&json!({"by": by, "refs": [format!("{change}#design-conformance")]}))
    };
    for (path, change) in [
        ("/projects/a/decisions/waive", "/changes/x"),
        ("/projects/a/decisions/lost", "/changes/gone"),
    ] {
        let put = board.run_with(&["put", path], &waiver(change));
        assert_eq!(put.code, 0, "{}", text(&put.stderr));
    }
    assert_eq!(
        board.checked("/projects/a/decisions"),
        codes(&[
            ("/projects/a/decisions/lost", Some("board::ref::dangling")),
            ("/projects/a/decisions/waive", None),
        ])
    );
    let checked = board.run(&["check", "/projects/a/decisions/waive"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stdout));
    let stored: Value =
        serde_json::from_str(&board.read("projects/a/decisions/waive.json")).unwrap();
    assert_eq!(stored["refs"], json!(["/changes/x#design-conformance"]));
    for fragment in ["#design-conformance", "/#design-conformance"] {
        let by = json!({"person": "pat"});
        let refused = board.run_with(
            &["put", "/projects/a/decisions/bare"],
            &decision(&json!({"by": by, "refs": [fragment]})),
        );
        assert_ne!(refused.code, 0, "{fragment}");
        assert!(
            text(&refused.stderr).contains("board::ref::malformed"),
            "{fragment}: {}",
            text(&refused.stderr)
        );
        assert!(
            !board
                .board
                .workdir()
                .join("projects/a/decisions/bare.json")
                .exists(),
            "{fragment} wrote nothing"
        );
    }
}

/// The data `board --json` with `arguments` and `stdin` prints, after it
/// exits 0.
fn decided(board: &Fixture, arguments: &[&str], stdin: &str) -> Value {
    let arguments: Vec<&str> = std::iter::once("--json")
        .chain(arguments.iter().copied())
        .collect();
    let output = board.run_with(&arguments, stdin);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    json(&output)["data"]["output"].clone()
}

/// `board plans decide` with flags writes one decision under the project,
/// each repeated `--alternatives` an item, `--review` given bare recorded
/// as wanted, and its text output says where.
#[test]
fn plans_decide_records_a_decision_from_its_flags() {
    let board = board();
    board.write("projects/a/questions/q.json", &open(&json!({})));
    let output = decided(
        &board,
        &[
            "plans",
            "decide",
            "--project",
            "a",
            "--decision",
            "Ship it.",
            "--why",
            "It is ready.",
            "--session",
            "local_0a1b",
            "--alternatives",
            "Wait.",
            "--alternatives",
            "Drop it.",
            "--review",
        ],
        "",
    );
    let path = output["path"].as_str().unwrap();
    assert!(path.starts_with("/projects/a/decisions/"), "{output}");
    assert_eq!(output.get("warning"), None, "{output}");
    let stored: Value = serde_json::from_str(&board.read(&format!("{}.json", &path[1..]))).unwrap();
    assert_eq!(
        (
            &stored["$type"],
            &stored["by"],
            &stored["alternatives"],
            &stored["review"]
        ),
        (
            &json!("plans/decision/v1"),
            &json!({"session": "local_0a1b"}),
            &json!(["Wait.", "Drop it."]),
            &json!("wanted")
        )
    );
    assert_eq!(board.checked(path), codes(&[(path, None)]));
    let printed = board.run(&[
        "plans",
        "decide",
        "--project",
        "a",
        "--decision",
        "Ship it.",
        "--why",
        "It is ready.",
        "--person",
        "pat",
    ]);
    assert_eq!(printed.code, 0, "{}", text(&printed.stderr));
    assert!(
        text(&printed.stdout).contains("Recorded /projects/a/decisions/"),
        "{}",
        text(&printed.stdout)
    );
}

/// `board plans decide` reads JSON on stdin when no flag is given, lists
/// and all, and a call that names no author is refused with the decide's
/// code.
#[test]
fn plans_decide_reads_its_input_on_stdin_and_refuses_one_with_no_author() {
    let board = board();
    board.write("projects/a/questions/q.json", &open(&json!({})));
    let input = json!({
        "project": "a",
        "decision": "Ship it.",
        "why": "It is ready.",
        "person": "pat",
        "alternatives": ["Wait."],
        "refs": ["/projects/a/questions/q"],
    });
    let output = decided(&board, &["plans", "decide"], &input.to_string());
    let path = output["path"].as_str().unwrap();
    let stored: Value = serde_json::from_str(&board.read(&format!("{}.json", &path[1..]))).unwrap();
    assert_eq!(
        (&stored["alternatives"], &stored["refs"]),
        (&json!(["Wait."]), &json!(["/projects/a/questions/q"]))
    );
    let refused = board.refusal(
        "plans.decide",
        &[
            "--project",
            "a",
            "--decision",
            "Ship it.",
            "--why",
            "It is ready.",
        ],
    );
    assert_eq!(refused["code"], "plans::decide::no_author", "{refused}");
}

/// What `board plans decide -h` prints, against its golden file.
#[test]
fn plans_decide_help_prints_its_golden_page() {
    let board = board();
    let output = board.run(&["plans", "decide", "-h"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let golden = include_str!("../help/examples/plugins/board-plans-decide-h.txt");
    assert_eq!(text(&output.stdout), golden);
}

/// The session a command-line put fills `by` from.
const SESSION: (&str, &str) = ("BOARD_SESSION", "local_84ccdcef-4c52");

#[test]
fn put_fills_a_questions_by_asked_and_status_from_its_session_and_time() {
    let board = board();
    let question = json!({"$type": "plans/question/v1", "question": "Which way?"});
    let arguments = ["--json", "put", "/projects/a/questions/q"];
    let output = board.run_inheriting(&arguments, &question.to_string(), &[SESSION]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let written: Value = serde_json::from_str(&board.read("projects/a/questions/q.json")).unwrap();
    assert_eq!(written["by"], json!({"session": "local_84ccdcef-4c52"}));
    assert_eq!(written["status"], json!("open"));
    assert!(board_model::moment(written["asked"].as_str().unwrap()).is_some());
    let report = json(&output);
    let filled: Vec<&str> = (report["data"]["filled"].as_array().unwrap().iter())
        .map(|filled| filled["pointer"].as_str().unwrap())
        .collect();
    assert_eq!(filled, ["/by", "/asked", "/status"]);
}

#[test]
fn put_with_no_session_refuses_a_question_with_no_by_as_before() {
    let board = board();
    let question = json!({"$type": "plans/question/v1", "question": "Which way?"});
    let output = board.run_with(&["put", "/projects/a/questions/q"], &question.to_string());
    assert_eq!(output.code, 1, "{}", text(&output.stderr));
    assert!(text(&output.stderr).contains("board::record::invalid"));
    assert!(
        text(&output.stderr).contains("board put could not fill /by: the put has no session"),
        "{}",
        text(&output.stderr)
    );
    let host = ("CLAUDE_CODE_HOST_SESSION_ID", "local_9ba41ad4");
    let output = board.run_inheriting(
        &["put", "/projects/a/questions/q"],
        &question.to_string(),
        &[host],
    );
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
}

#[test]
fn put_drops_a_decisions_summary_with_a_warning_and_strict_refuses_it() {
    let board = board();
    let decision = decision(
        &json!({"summary": "In short.", "alternative": ["Wait."], "alternatives": ["Stop."]}),
    );
    let strict = board.run_with(&["put", "--strict", "/projects/a/decisions/d"], &decision);
    assert_eq!(strict.code, 1, "{}", text(&strict.stderr));
    assert!(text(&strict.stderr).contains("board::record::invalid"));
    let output = board.run_with(&["--json", "put", "/projects/a/decisions/d"], &decision);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let written: Value = serde_json::from_str(&board.read("projects/a/decisions/d.json")).unwrap();
    assert_eq!(written.get("summary"), None);
    assert_eq!(written.get("alternative"), None);
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains(
            "warning: /projects/a/decisions/d: dropped /alternative, which its type does not name; the type has /alternatives"
        ),
        "{stderr}"
    );
    assert!(stderr.contains("dropped /summary"), "{stderr}");
    let dropped = &json(&output)["data"]["dropped"];
    assert_eq!(
        dropped[0],
        json!({"near": "/alternatives", "path": "/projects/a/decisions/d", "pointer": "/alternative"})
    );
}

#[test]
fn put_refuses_a_misspelt_field_whose_right_spelling_the_record_lacks() {
    let board = board();
    let decision = decision(&json!({"alternative": ["Wait."]}));
    let output = board.run_with(&["put", "/projects/a/decisions/d"], &decision);
    assert_eq!(output.code, 1, "{}", text(&output.stderr));
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("board put kept /alternative, which its type does not name, since it is one edit from /alternatives, which the record lacks; rename it"),
        "{stderr}"
    );
}

/// A question `plans.ask` files and `plans.answer` answers is named with
/// its answer on stderr by `board get`, which prints the question's stored
/// bytes, still `open`, on stdout.
#[test]
fn get_of_a_question_that_plans_answer_answered_names_the_answer() {
    let board = board();
    let options = json!([{"id": "ship", "text": "Ship it."}]);
    let asking = json!({
        "project": "a",
        "question": {"question": "Ship it?", "by": {"person": "ana"}, "options": options},
    });
    let filed = board.run_with(&["--json", "call", "plans.ask"], &asking.to_string());
    assert_eq!(filed.code, 0, "{}", text(&filed.stderr));
    let path = json(&filed)["data"]["output"]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let unanswered = board.run(&["get", &path]);
    assert_eq!(
        text(&unanswered.stderr),
        format!(
            "{path}: no answer at {}; run board refs {path} to find an answer at another path\n",
            path.replace("/questions/", "/answers/")
        )
    );
    let answered = board.call(
        "plans.answer",
        &[
            "--path",
            &path,
            "--option",
            "ship",
            "--words",
            "Ship it today.",
        ],
    );
    let shown = board.run(&["get", &path]);
    assert_eq!(shown.code, 0, "{}", text(&shown.stderr));
    let stored: Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert_eq!(stored["status"], "open", "the stored status stays open");
    assert_eq!(
        text(&shown.stderr),
        format!(
            "{path}: answered by {} ({}): ship, \"Ship it today.\"\n",
            answered["answer"].as_str().unwrap(),
            answered["answered"].as_str().unwrap()
        )
    );
}

/// Answering again with the option and words already recorded, as an agent
/// does when it retries after a timeout, succeeds, shows the stored answer
/// and writes nothing. The twins give another option, or the same option
/// with other words, and replace the stored answer, keeping it as history.
#[test]
fn answering_again_with_the_same_option_and_words_succeeds_and_another_answer_replaces_it() {
    let board = board();
    let options = json!([{"id": "a", "text": "Go."}, {"id": "b", "text": "Stay."}]);
    board.write(
        "projects/a/questions/q.json",
        &open(&json!({"options": options})),
    );
    board.committing();
    let question = "/projects/a/questions/q";
    let first = board.call("plans.answer", &["--path", question, "--option", "b"]);
    assert_eq!(first.get("outcome"), None, "{first}");
    let head = board.head();
    // The words left out are the option's text, which is what was stored.
    for flags in [
        &["--path", question, "--option", "b"][..],
        &["--path", question, "--option", "b", "--words", "Stay."],
    ] {
        let again = board.call("plans.answer", flags);
        assert_eq!(
            again,
            json!({
                "outcome": "already_answered",
                "answer": "/projects/a/answers/q",
                "question": question,
                "choice": "b",
                "words": "Stay.",
                "answered": first["answered"],
                "line": "already answered: /projects/a/questions/q has this answer at \
                         /projects/a/answers/q",
            })
        );
        assert_eq!(board.head(), head, "a repeat writes no commit");
    }
    // Another option, or the same option with other words, is a new answer:
    // it becomes the stored answer and the earlier one is kept in `earlier`.
    let second = board.call(
        "plans.answer",
        &["--path", question, "--option", "b", "--words", "Stay put."],
    );
    assert_eq!(second.get("outcome"), None, "{second}");
    assert_eq!(second["words"], "Stay put.");
    let third = board.call("plans.answer", &["--path", question, "--option", "a"]);
    assert_eq!(third["choice"], "a", "{third}");
    let stored = board.read("projects/a/answers/q.json");
    let stored: Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(
        (&stored["choice"], &stored["words"]),
        (&json!("a"), &json!("Go."))
    );
    let earlier: Vec<&Value> = stored["earlier"].as_array().unwrap().iter().collect();
    assert_eq!(earlier.len(), 2);
    assert_eq!(earlier[0]["words"], "Stay.");
    assert_eq!(earlier[1]["words"], "Stay put.");
    // `open` still leaves the question out, and `get` names the newest answer.
    let (paths, _) = listed(&board, &[]);
    assert!(paths.is_empty(), "{paths:?}");
    let shown = board.run(&["get", question]);
    assert!(
        text(&shown.stderr).contains("a, \"Go.\""),
        "{}",
        text(&shown.stderr)
    );
}

#[test]
fn open_and_waiting_read_a_question_alike_when_it_holds_an_id() {
    let board = board();
    board
        .write("projects/a/questions/q.json", &open(&json!({})))
        .write("projects/a/decisions/d.json", &decision(&json!({})));
    let files = ["projects/a/questions/q.json", "projects/a/decisions/d.json"];
    board.reads_alike_with_ids(&files, "plans.open", &[]);
    board.reads_alike_with_ids(&files, "plans.waiting", &[]);
}

/// `board plans ask --project a --stdin` with the question on stdin,
/// nested or flat, files it, and stderr names the stdin fields Board merged
/// with the flag.
#[test]
fn plans_ask_with_a_project_flag_and_the_stdin_flag_reads_the_question_from_stdin_nested_or_flat() {
    let board = board();
    let nested = json!({"question": {"question": "Ship it?", "by": {"session": "local_0a1b"}}});
    let filed = board.run_with(
        &["--json", "plans", "ask", "--project", "a", "--stdin"],
        &nested.to_string(),
    );
    assert_eq!(filed.code, 0, "{}", text(&filed.stderr));
    assert_eq!(json(&filed)["data"]["output"]["outcome"], "filed");
    assert!(
        text(&filed.stderr)
            .contains("note: Board merged stdin's field question with the flag --project\n"),
        "{}",
        text(&filed.stderr)
    );
    let flat = json!({"question": "Ship it now?", "by": {"session": "local_0a1b"}});
    let filed = board.run_with(
        &["--json", "plans", "ask", "--project", "a", "--stdin"],
        &flat.to_string(),
    );
    assert_eq!(filed.code, 0, "{}", text(&filed.stderr));
    let output = json(&filed);
    assert_eq!(output["data"]["output"]["outcome"], "filed", "{output}");
    assert!(
        text(&filed.stderr).contains(
            "plans.ask read the top-level fields by and question as the question's fields"
        ),
        "{}",
        text(&filed.stderr)
    );
    let (paths, _) = listed(&board, &[]);
    assert_eq!(paths.len(), 2, "{paths:?}");
}

/// `plans.ask` and `plans.decide` in a project with no record still write,
/// and warn with `plans::project::no_record`, naming `board projects new`;
/// once /projects/a.md holds the project, neither warns.
#[test]
fn ask_and_decide_warn_when_the_project_has_no_record_and_not_once_it_has_one() {
    let board = Fixture::enabling(&["plans", "projects"]);
    let ask = json!({"project": "a", "question": {"question": "Which way?",
        "by": {"session": "local_0a1b"}}});
    let decide = [
        "--json",
        "plans",
        "decide",
        "--project",
        "a",
        "--decision",
        "Ship it.",
        "--why",
        "It is ready.",
        "--session",
        "local_0a1b",
    ];
    for recorded in [false, true] {
        if recorded {
            board.write(
                "projects/a.md",
                "---\n$type: projects/project/v1\ntitle: A\nstatus: active\n---\n",
            );
        }
        let asked = board.run_with(
            &["--json", "call", "plans.ask", "--stdin"],
            &ask.to_string(),
        );
        let decided = board.run_with(&decide, "");
        for (name, output) in [("ask", &asked), ("decide", &decided)] {
            assert_eq!(output.code, 0, "{name}: {}", text(&output.stdout));
            let stderr = text(&output.stderr);
            let warned = stderr.contains("plans::project::no_record");
            assert_eq!(warned, !recorded, "{name}, recorded {recorded}: {stderr}");
            if warned {
                assert!(stderr.contains("board projects new --name a"), "{stderr}");
            }
        }
    }
}

/// A board that does not enable projects gets no `plans::project::no_record`
/// warning, because its fix, `board projects new`, would be refused there;
/// its twin that enables projects is warned.
#[test]
fn ask_warns_of_a_missing_project_record_only_on_a_board_that_enables_projects() {
    let ask = json!({"project": "a", "question": {"question": "Which way?",
        "by": {"session": "local_0a1b"}}});
    for (plugins, warned) in [(["plans", "tasks"], false), (["plans", "projects"], true)] {
        let board = Fixture::enabling(&plugins);
        let asked = board.run_with(
            &["--json", "call", "plans.ask", "--stdin"],
            &ask.to_string(),
        );
        assert_eq!(asked.code, 0, "{}", text(&asked.stdout));
        let stderr = text(&asked.stderr);
        assert_eq!(
            stderr.contains("plans::project::no_record"),
            warned,
            "{plugins:?}: {stderr}"
        );
    }
}
