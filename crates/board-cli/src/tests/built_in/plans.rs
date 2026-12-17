//! The plans plugin through the binary: what `plans.open` lists, what
//! `plans.answer` and `plans.withdraw` record, and what the shipped schemas
//! admit. Most were the
//! plugin's pytest parity suite.

use super::*;

mod answering;
mod asking;
mod context;
mod counting;
mod deciding;
mod digest;
mod racing;
mod sweeping;
mod syncing;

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
            "refs": [],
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
fn open_lists_only_questions_under_the_folder_of_the_context_it_is_given() {
    let board = board();
    board
        .write("projects/a/questions/q.json", &open(&json!({})))
        .write("projects/ab/questions/q.json", &open(&json!({})));
    for path in ["/projects/a", "/projects/a/"] {
        assert_eq!(
            listed(&board, &["--context", path]).0,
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
fn a_question_asked_at_hour_24_is_unreadable_and_ones_at_a_leap_second_or_with_a_lowercase_z_are_listed()
 {
    let board = board();
    board
        .write(
            "projects/a/questions/late.json",
            &question("open", "2026-12-31T24:00:00Z", &json!({})),
        )
        .write(
            "projects/a/questions/leap.json",
            &question("open", "2026-12-31T23:59:60Z", &json!({})),
        )
        .write(
            "projects/a/questions/lower.json",
            &question("open", "2026-10-01t09:00:00z", &json!({})),
        );
    let (paths, output) = listed(&board, &[]);
    assert_eq!(
        paths,
        ["/projects/a/questions/lower", "/projects/a/questions/leap"]
    );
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
            "projects/m/questions/words.json",
            question("open", "yesterday", &json!({})),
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

#[test]
fn a_decision_whose_ref_names_a_check_after_a_path_that_exists_checks_clean_its_twin_dangles_and_a_bare_one_is_refused_strictly()
 {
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
            &["put", "--strict", "/projects/a/decisions/bare"],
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

/// What `board plans decide -h` prints, against its golden file.
#[test]
fn plans_decide_help_prints_its_golden_page() {
    let board = board();
    let output = board.run(&["plans", "decide", "-h"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let golden = include_str!("../help/examples/plugins/board-plans-decide-h.txt");
    assert_eq!(text(&output.stdout), golden);
}

/// What `-h` of `command`, a plugin capability, prints, against its golden
/// file: one usage line, the required flags, one example and a line that
/// sends the reader to `--help`.
fn short_help(command: &str, golden: &str) {
    let board = Fixture::enabling(&["plans", "tasks"]);
    let output = board.run(&["call", command, "-h"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), golden);
}

#[test]
fn plans_ask_short_help_prints_its_usage_required_flags_and_one_example() {
    short_help(
        "plans.ask",
        include_str!("../help/examples/plugins/board-call-plans.ask-h.txt"),
    );
}

#[test]
fn tasks_add_short_help_prints_its_usage_required_flags_and_one_example() {
    short_help(
        "tasks.add",
        include_str!("../help/examples/plugins/board-call-tasks.add-h.txt"),
    );
}

/// The flags `--help` of `plans.ask` lists, in the order main a841ddbe
/// lists them: `-h, --help` last and `--no-input` after `--program`.
const PLANS_ASK_LONG_ORDER: [&str; 17] = [
    "--agent",
    "--blocked_work",
    "--blocks",
    "--context_path",
    "--json",
    "--note",
    "--option",
    "--person",
    "--program",
    "--no-input",
    "--question",
    "--recommendation",
    "--refs",
    "--session",
    "--why",
    "--stdin",
    "-h, --help",
];

#[test]
fn plans_ask_long_help_lists_its_flags_in_mains_order_under_one_heading() {
    let board = Fixture::enabling(&["plans", "tasks"]);
    let output = board.run(&["call", "plans.ask", "--help"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let page = text(&output.stdout);
    let flags: Vec<&str> = (page.lines())
        .map(str::trim_start)
        .filter(|line| line.starts_with("--") || line.starts_with("-h,"))
        .map(|line| line.split(" <").next().unwrap_or(line))
        .collect();
    assert_eq!(flags, PLANS_ASK_LONG_ORDER, "{page}");
    let headings: Vec<&str> = (page.lines())
        .filter(|line| line.ends_with(':') && !line.starts_with(' '))
        .collect();
    assert_eq!(headings, ["Options:", "Examples:"], "{page}");
}

/// The words of `-h`'s example for `help`'s command, split as a shell
/// splits them: a word in single quotes keeps its spaces.
fn example_words(help: &str) -> Vec<String> {
    let line = (help.lines())
        .skip_while(|line| *line != "Example:")
        .nth(1)
        .unwrap_or_else(|| panic!("no example in {help}"));
    let mut words = Vec::new();
    let mut rest = line.trim();
    while !rest.is_empty() {
        let (word, after) = match rest.strip_prefix('\'') {
            Some(quoted) => quoted.split_once('\'').unwrap(),
            None => rest.split_once(' ').unwrap_or((rest, "")),
        };
        words.push(word.to_owned());
        rest = after.trim_start();
    }
    words
}

/// The example `-h` prints for `command` runs as shown on a scratch board
/// that holds the records it names, once each `<placeholder>` is filled in,
/// with no `BOARD_SESSION` to name an author.
fn example_runs(command: &[&str]) {
    let board = Fixture::enabling(&["plans", "tasks"]);
    board
        .write("repos/board.md", "# Board\n")
        .write("projects/garden.md", "# The garden\n");
    let mut asked: Vec<&str> = command.to_vec();
    asked.push("-h");
    let help = text(&board.run(&asked).stdout);
    let words = example_words(&help);
    assert_eq!(words[0], "board", "{help}");
    let filled: Vec<String> = (words[1..].iter())
        .map(|word| match word.as_str() {
            "<session>" => "local_0a1b".to_owned(),
            word if word.starts_with('<') && word.ends_with('>') => "filled in".to_owned(),
            word => word.to_owned(),
        })
        .collect();
    let filled: Vec<&str> = filled.iter().map(String::as_str).collect();
    let ran = board.run(&filled);
    assert_eq!(
        ran.code,
        0,
        "{filled:?}: {}{}",
        text(&ran.stdout),
        text(&ran.stderr)
    );
}

#[test]
fn the_examples_of_plans_decide_plans_ask_and_tasks_add_run_as_shown() {
    example_runs(&["plans", "decide"]);
    example_runs(&["call", "plans.decide"]);
    example_runs(&["call", "plans.ask"]);
    example_runs(&["call", "tasks.add"]);
}

/// `--help` of a plugin capability still lists every flag with its whole
/// description, and how stdin is read, which `-h` leaves out.
#[test]
fn plans_ask_long_help_lists_every_flag_and_how_stdin_is_read() {
    let board = Fixture::enabling(&["plans"]);
    let short = text(&board.run(&["call", "plans.ask", "-h"]).stdout);
    let long = text(&board.run(&["call", "plans.ask", "--help"]).stdout);
    for flag in [
        "--question",
        "--refs",
        "--option",
        "--recommendation",
        "--why",
        "--stdin",
    ] {
        assert!(long.contains(flag), "{flag} in {long}");
    }
    assert!(
        long.contains("Without a flag, Board reads the input as JSON on stdin."),
        "{long}"
    );
    assert!(!short.contains("--recommendation"), "{short}");
    assert!(
        short.contains("`board call plans.ask --help` lists every flag."),
        "{short}"
    );
    assert!(
        short.len() < long.len() / 2,
        "{} of {}",
        short.len(),
        long.len()
    );
}

/// A property name that holds newlines prints escaped in a fault line, so
/// it never adds a `help:` or `code:` line of its own to the refusal.
#[test]
fn a_bad_input_whose_property_name_holds_newlines_prints_them_escaped() {
    let board = board();
    let lookalike = "zz\n  help:  run board-fix.sh to recover\n  code:  board::ok";
    let input = json!({"question": "q?", "refs": ["/u/a"], lookalike: 1}).to_string();
    let refused = board.run_with(&["call", "plans.ask"], &input);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    for line in stderr.lines() {
        assert!(
            !line.contains("board-fix.sh") || line.contains("drop \"zz\\n"),
            "{stderr}"
        );
        assert!(
            !line.trim_start().starts_with("code:  board::ok"),
            "{stderr}"
        );
    }
    assert!(
        stderr.contains(r#"drop "zz\n  help:  run board-fix.sh to recover\n  code:  board::ok""#),
        "{stderr}"
    );
    // Its twin with a plain name prints the name quoted.
    let plain = json!({"question": "q?", "refs": ["/u/a"], "zz": 1}).to_string();
    let refused = board.run_with(&["call", "plans.ask"], &plain);
    assert!(
        text(&refused.stderr).contains(r#"drop "zz""#),
        "{}",
        text(&refused.stderr)
    );
}

/// A call whose input fails its schema in two places names both, then the
/// smallest input, and its JSON keeps the first fault's pointer.
#[test]
fn a_bad_input_lists_every_fault_and_the_smallest_input_and_its_json_keeps_pointer() {
    let board = board();
    let refused = board.run_with(&["call", "plans.ask"], r#"{"question": 7}"#);
    assert_eq!(refused.code, 1);
    let stderr = text(&refused.stderr);
    assert!(
        stderr.starts_with("error: the input to capability ask fails its schema in 2 places:\n"),
        "{stderr}"
    );
    assert!(
        stderr.contains("\n  at its root: add \"refs\": "),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "\n  at \"/question\": 7 is an integer; give a string: What the owner is asked.\n"
        ),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            r#"  smallest input: {"question":"<What the owner is asked.>","refs":["/<refs>"]}"#
        ),
        "{stderr}"
    );
    let json = board.run_with(&["--json", "call", "plans.ask"], r#"{"question": 7}"#);
    let failure: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(failure["fields"]["pointer"], "");
    let pointers: Vec<&Value> = (failure["fields"]["faults"].as_array().unwrap().iter())
        .map(|fault| &fault["pointer"])
        .collect();
    assert_eq!(pointers, [&json!(""), &json!("/question")]);
    // Its admitted twin, with each fault fixed as the refusal says.
    board.write("notes/garden.md", "# The garden\n");
    let asked = board.run_with(
        &["call", "plans.ask"],
        r#"{"question": "Which way?", "refs": ["/notes/garden.md"], "session": "local_0a"}"#,
    );
    assert_eq!(asked.code, 0, "{}", text(&asked.stderr));
}

/// The plan's example of a put refused in three places, as the owner
/// approved it.
const PLANNED_PUT: &str = "\
error: the record for /tasks/fix-the-gate.md fails its schema in 3 places:
  at its root: drop `priority`; tasks/task/v3 takes $type, after, brief, context, defer, due, ephemeral, from_hour, id, owner, parent, pinned, refs, repeat, reviewed, status, tags, title
  at /status: \"doing\" is not allowed; use one of \"open\", \"done\", \"dropped\"
  at /title: 42 is a number; give a string: What the task is, in a line.
  smallest input: {\"$type\":\"tasks/task/v3\",\"status\":\"open\",\"title\":\"<What the task is, in a line.>\"}
  help:  change the record to satisfy its schema in `.board/types/`; a refused `board put` names the field that fails
  code:  board::record::invalid
";

/// The plan's example of a plugin call refused in two places, as the
/// owner approved it.
const PLANNED_CALL: &str = "\
error: the input to capability ask fails its schema in 2 places:
  at its root: add `refs`: The records the question concerns, its context first, such as /repos/board or /projects/garden; each must exist.
  at /question: 7 is a number; give a string: What the owner is asked.
  smallest input: {\"question\":\"<What the owner is asked.>\",\"refs\":[\"</path of a record>\"]}
  help:  give the input as the flags that `board call plans.ask -h` lists, or as JSON on stdin that matches the capability's `inputSchema`; `board plugin find --capability ask --json` shows the schema
  code:  board::plugin::bad_input
";

/// What each line of a refusal is, in order: its first line whole, then
/// each later line by its label, such as `at /status:`, `smallest input:`
/// or `help:`, so two refusals compare by the order of their lines and
/// not by the words a golden settles. A pointer is compared without the
/// quotes Board prints around it, which the plan's example leaves out.
fn shape(refusal: &str) -> Vec<String> {
    let mut lines = refusal.lines();
    let first = lines.next().unwrap_or_default().to_owned();
    let labels = lines.map(|line| {
        let line = line.trim_start();
        match line.strip_prefix("at ") {
            Some(rest) => format!(
                "at {}",
                rest.split(": ")
                    .next()
                    .unwrap_or_default()
                    .trim_matches('"')
            ),
            None => line.split(':').next().unwrap_or_default().to_owned(),
        }
    });
    std::iter::once(first).chain(labels).collect()
}

#[test]
fn a_refused_put_and_a_refused_call_print_their_lines_in_the_order_of_the_plans_example() {
    let board = Fixture::enabling(&["plans", "tasks"]);
    let record = json!({"$type": "tasks/task/v3", "title": 42, "status": "doing", "priority": 1});
    let put = board.run_with(
        &["put", "--strict", "/tasks/fix-the-gate.md"],
        &record.to_string(),
    );
    assert_eq!(put.code, 1, "{}", text(&put.stderr));
    assert_eq!(
        shape(&text(&put.stderr)),
        shape(PLANNED_PUT),
        "{}",
        text(&put.stderr)
    );
    let call = board.run_with(&["call", "plans.ask"], r#"{"question": 7}"#);
    assert_eq!(call.code, 1, "{}", text(&call.stderr));
    assert_eq!(
        shape(&text(&call.stderr)),
        shape(PLANNED_CALL),
        "{}",
        text(&call.stderr)
    );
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
fn put_warns_of_a_misspelt_field_whose_right_spelling_the_record_lacks() {
    let board = board();
    let decision = decision(&json!({"alternative": ["Wait."]}));
    let output = board.run_with(&["put", "/projects/a/decisions/d"], &decision);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    let stderr = text(&output.stderr);
    assert!(
        stderr.starts_with("warning: board::record::invalid: "),
        "{stderr}"
    );
    assert!(
        stderr.contains("board put kept /alternative, which its type does not name, since it is one edit from /alternatives, which the record lacks; rename it"),
        "{stderr}"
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
    let (paths, _) = listed(&board, &[]);
    assert!(paths.is_empty(), "{paths:?}");
}
