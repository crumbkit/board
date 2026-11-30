//! `changes.plan-amend`, which writes a new plan version that only adds
//! the two test sections to the change's current plan, and an amendment
//! record that names the headings it filled.

use super::*;

const CHANGE: &str = "/changes/t";
const PROVES: &str = "What the tests prove";
const DOES_NOT_PROVE: &str = "What the tests do not prove";

/// A change in build whose plan `changes.plan` wrote with `text`, one used
/// document, one considered record and the fixture paths: the plan's
/// output.
fn planned(board: &Changes, text: &str) -> Value {
    board.change_at("changes/t.json", "build", &json!({}));
    board.write("standards/errors.md", "# Errors\n");
    board.write("notes/there.md", "# There\n");
    board.call_stdin(
        "plan",
        &json!({
            "path": CHANGE, "text": text, "uses": ["/standards/errors.md"], "paths": PATHS,
            "considered": [{"records": ["/notes/there.md"], "why": "Other."}],
            "answers": answers(),
        }),
    )
}

/// The record at a logical `path`, read from the board.
fn at(board: &Changes, path: &Value) -> Value {
    board.read(&format!(
        "{}.json",
        path.as_str().unwrap().trim_start_matches('/')
    ))
}

/// The text of the plan record at `path`.
fn text_of(board: &Changes, plan: &Value) -> String {
    let text = at(board, plan)["text"].as_str().unwrap().to_owned();
    board.text(text.trim_start_matches('/'))
}

/// The amendment records the board holds for /changes/t.
fn amendments(board: &Changes) -> usize {
    std::fs::read_dir(board.root().join("changes/t/amendments")).map_or(0, Iterator::count)
}

#[test]
fn an_amend_appends_each_test_section_and_keeps_every_other_field_and_byte_of_the_plan() {
    let board = Changes::new();
    let first = planned(&board, PLAN);
    let before = at(&board, &first["path"]);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "The suite stops.", "does_not_prove": "Retries."}),
    );
    let plan = &output["path"];
    assert_ne!(plan, &first["path"]);
    assert_eq!(board.read("changes/t.json")["plan"], *plan);
    assert_eq!(
        text_of(&board, plan),
        format!("{PLAN}\n## {PROVES}\n\nThe suite stops.\n\n## {DOES_NOT_PROVE}\n\nRetries.\n")
    );
    let mut expected = before.clone();
    expected["text"] = output["text"].clone();
    assert_eq!(at(&board, plan), expected);
    assert_eq!(
        at(&board, &output["amendment"]),
        json!({
            "$type": "changes/amendment/v1",
            "plan": plan,
            "from": first["path"],
            "sections": [PROVES, DOES_NOT_PROVE],
        })
    );
    assert_eq!(output["sections"], json!([PROVES, DOES_NOT_PROVE]));
    assert!(output.get("paths").is_none(), "{output}");
    assert!(output.get("owed").is_none(), "{output}");
    // The earlier plan is left as it was written.
    assert_eq!(at(&board, &first["path"]), before);
    assert_eq!(board.code(output["amendment"].as_str().unwrap()), None);
}

#[test]
fn an_amend_fills_an_empty_test_heading_in_place_and_refuses_one_that_holds_text() {
    let board = Changes::new();
    let held =
        format!("{PLAN}\n## {PROVES}\n\nIt stops.\n\n## {DOES_NOT_PROVE}\n\n## Notes\n\nN.\n");
    planned(&board, &held);
    let refused = board.refusal(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "More.", "does_not_prove": "Retries."}),
    );
    assert_eq!(refused["code"], "changes::amend::section_held", "{refused}");
    assert_eq!(refused["fields"]["sections"], json!([PROVES]));
    assert_eq!(amendments(&board), 0);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "does_not_prove": "Retries."}),
    );
    assert_eq!(
        text_of(&board, &output["path"]),
        format!(
            "{PLAN}\n## {PROVES}\n\nIt stops.\n\n## {DOES_NOT_PROVE}\n\nRetries.\n\n## Notes\n\nN.\n"
        )
    );
}

/// A Markdown list item given as `--proves '- a line'` is the section's
/// text, hyphen kept, not a flag.
#[test]
fn an_amend_given_a_list_item_as_a_flag_writes_it_with_its_hyphen() {
    let board = Changes::new();
    planned(&board, PLAN);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "- a line", "does_not_prove": "-x"}),
    );
    assert_eq!(
        text_of(&board, &output["path"]),
        format!("{PLAN}\n## {PROVES}\n\n- a line\n\n## {DOES_NOT_PROVE}\n\n-x\n")
    );
}

#[test]
fn an_amend_with_no_test_section_is_refused_and_one_with_a_section_is_written() {
    let board = Changes::new();
    planned(&board, PLAN);
    let refused = board.refusal("plan-amend", &json!({"path": CHANGE}));
    assert_eq!(refused["code"], "changes::amend::nothing", "{refused}");
    assert_eq!(amendments(&board), 0);
    board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "It stops."}),
    );
    assert_eq!(amendments(&board), 1);
}

/// An owed entry still needs the owner's plan resend
/// (/projects/board/answers/20261126T1601Z-004a), so `plan-amend` takes
/// none, and the same call without it is written.
#[test]
fn an_amend_that_adds_an_owed_entry_is_refused_and_one_with_a_section_is_written() {
    let board = Changes::new();
    let first = planned(&board, PLAN);
    let refused = board.refusal(
        "plan-amend",
        &json!({"path": CHANGE, "owed": "/rules/x/owed", "proves": "It stops."}),
    );
    assert_eq!(refused["code"], "board::cli::usage", "{refused}");
    assert_eq!(refused["fields"]["argument"], "--owed", "{refused}");
    assert_eq!(amendments(&board), 0);
    assert_eq!(board.read("changes/t.json")["plan"], first["path"]);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "It stops."}),
    );
    assert_eq!(at(&board, &output["path"])["paths"], json!(PATHS));
    assert!(at(&board, &output["path"]).get("owed").is_none());
    assert_eq!(amendments(&board), 1);
}

/// The owner's answer /projects/board/answers/20261129T0312Z-a922: added
/// test and doc paths keep his approval, with a warning that names them.
/// A path inside the repository is read under the change's mount.
#[test]
fn an_amend_adds_test_and_doc_paths_keeps_every_other_byte_and_warns_that_they_were_added() {
    let board = Changes::new();
    let first = planned(&board, PLAN);
    let before = at(&board, &first["path"]);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "paths": ["/repos/x/tests/a.rs", "docs/b.md", "/repos/x/**"]}),
    );
    let plan = &output["path"];
    assert_ne!(plan, &first["path"]);
    assert_eq!(board.read("changes/t.json")["plan"], *plan);
    assert_eq!(text_of(&board, plan), PLAN);
    let mut expected = before.clone();
    expected["text"] = output["text"].clone();
    expected["paths"] = json!(["/repos/x/**", "/repos/x/tests/a.rs", "/repos/x/docs/b.md"]);
    assert_eq!(at(&board, plan), expected);
    assert_eq!(
        output["paths"],
        json!(["/repos/x/tests/a.rs", "/repos/x/docs/b.md"])
    );
    // No amendment record is written, so `amendment` names the plan.
    assert_eq!(output["amendment"], *plan);
    assert_eq!(output["sections"], json!([]));
    assert_eq!(amendments(&board), 0);
    assert_eq!(
        output["warnings"],
        json!([{
            "code": "changes::amend::paths_added",
            "detail": format!(
                "the plan of {CHANGE} now lists /repos/x/tests/a.rs and /repos/x/docs/b.md; \
                 they are test, doc or CHANGELOG paths, so an owner approval of an earlier \
                 revision still counts"
            ),
        }])
    );
    assert_eq!(at(&board, &first["path"]), before);
}

/// Any other added path lapses an owner approval of an earlier revision,
/// and the warning names it apart from the test path beside it.
#[test]
fn an_amend_that_adds_a_source_path_warns_that_the_owners_approval_lapses() {
    let board = Changes::new();
    planned(&board, PLAN);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "paths": ["src/main.rs", "tests/a.rs"], "proves": "It stops."}),
    );
    assert_eq!(
        output["paths"],
        json!(["/repos/x/src/main.rs", "/repos/x/tests/a.rs"])
    );
    assert_eq!(output["sections"], json!([PROVES]));
    assert_eq!(amendments(&board), 1);
    let warnings = output["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{output}");
    assert_eq!(warnings[0]["code"], "changes::amend::approval_lapsed");
    let detail = warnings[0]["detail"].as_str().unwrap();
    assert!(
        detail.starts_with(&format!(
            "the plan of {CHANGE} now lists /repos/x/src/main.rs and /repos/x/tests/a.rs; \
             /repos/x/src/main.rs is not a test, doc or CHANGELOG path, so an owner approval of \
             an earlier revision no longer counts"
        )),
        "{detail}"
    );
    assert!(
        detail.contains(&format!("board changes ask --path {CHANGE}")),
        "{detail}"
    );
}

/// A path outside the change's mount is refused as `changes plan` refuses
/// it, and paths the plan already lists add nothing; neither writes, and
/// the same call with a new path inside the mount is written.
#[test]
fn an_amend_with_a_path_outside_the_mount_or_only_listed_paths_is_refused_and_a_new_path_is_written()
 {
    let board = Changes::new();
    let first = planned(&board, PLAN);
    let refused = board.refusal(
        "plan-amend",
        &json!({"path": CHANGE, "paths": ["/repos/y/tests/a.rs"]}),
    );
    assert_eq!(refused["code"], "changes::plan::outside_mount", "{refused}");
    assert_eq!(refused["fields"]["paths"], json!(["/repos/y/tests/a.rs"]));
    let refused = board.refusal(
        "plan-amend",
        &json!({"path": CHANGE, "paths": ["/repos/x/**"]}),
    );
    assert_eq!(refused["code"], "changes::amend::nothing", "{refused}");
    assert_eq!(board.read("changes/t.json")["plan"], first["path"]);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "paths": ["/repos/x/tests/a.rs"]}),
    );
    assert_eq!(board.read("changes/t.json")["plan"], output["path"]);
}

/// A paths-only amendment writes no amendment record, and `next` still
/// lists the heading amendment before it; a `changes plan` resend ends the
/// list.
#[test]
fn next_lists_a_heading_amendment_across_a_paths_only_amendment_and_none_after_a_resend() {
    let board = Changes::new();
    let first = planned(&board, PLAN);
    let proved = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "It stops."}),
    );
    std::thread::sleep(std::time::Duration::from_millis(2));
    board.call(
        "plan-amend",
        &json!({"path": CHANGE, "paths": ["tests/a.rs"]}),
    );
    let next = board.call("next", &json!({"path": CHANGE}));
    assert_eq!(
        next["amended"],
        json!([{"path": proved["amendment"], "from": first["path"], "sections": [PROVES]}])
    );
    std::thread::sleep(std::time::Duration::from_millis(2));
    board.call_stdin(
        "plan",
        &json!({"path": CHANGE, "text": PLAN, "paths": PATHS, "answers": answers()}),
    );
    std::thread::sleep(std::time::Duration::from_millis(2));
    board.call(
        "plan-amend",
        &json!({"path": CHANGE, "paths": ["tests/b.rs"]}),
    );
    let next = board.call("next", &json!({"path": CHANGE}));
    assert!(next.get("amended").is_none(), "{next}");
}

/// `plan-amend` reads JSON on stdin, as a call with a list flag such as
/// `--paths` does, and its schema names no `owed`: an `owed` key there is
/// refused as `board::plugin::bad_input` and nothing is written, and the
/// same input without the key is written, with its `paths` added.
#[test]
fn an_amend_on_stdin_with_an_owed_key_is_refused_as_bad_input_and_the_same_input_without_it_is_written()
 {
    let board = Changes::new();
    let first = planned(&board, PLAN);
    let given = json!({"path": CHANGE, "proves": "It stops.", "owed": ["/rules/x/owed"]});
    let refused = board.refusal_stdin("plan-amend", &given);
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    assert_eq!(amendments(&board), 0);
    assert_eq!(board.read("changes/t.json")["plan"], first["path"]);
    let output = board.call_stdin(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "It stops.", "paths": ["tests/a.rs"]}),
    );
    assert_eq!(
        at(&board, &output["path"])["paths"],
        json!(["/repos/x/**", "/repos/x/tests/a.rs"])
    );
    assert_eq!(amendments(&board), 1);
}

#[test]
fn an_amend_of_a_change_with_no_plan_is_refused_and_one_with_a_plan_is_written() {
    let board = Changes::new();
    board.change_at("changes/t.json", "build", &json!({}));
    let given = json!({"path": CHANGE, "proves": "It stops."});
    let refused = board.refusal("plan-amend", &given);
    assert_eq!(refused["code"], "changes::amend::no_plan", "{refused}");
    planned(&board, PLAN);
    board.call("plan-amend", &given);
    assert_eq!(amendments(&board), 1);
}

#[test]
fn an_amend_of_a_done_change_is_refused_and_one_of_a_change_in_build_is_written() {
    let board = Changes::new();
    planned(&board, PLAN);
    let plan = board.read("changes/t.json")["plan"].clone();
    board.change_at("changes/t.json", "done", &json!({"plan": plan}));
    let given = json!({"path": CHANGE, "proves": "It stops."});
    let refused = board.refusal("plan-amend", &given);
    assert_eq!(refused["code"], "changes::phase::final", "{refused}");
    board.change_at("changes/t.json", "build", &json!({"plan": plan}));
    board.call("plan-amend", &given);
    assert_eq!(amendments(&board), 1);
}

#[test]
fn an_amend_that_takes_the_text_over_3000_words_is_refused_and_one_within_it_is_written() {
    let board = Changes::new();
    let long = format!("# Long\n{}\n", " w".repeat(2_990));
    planned(&board, &long);
    let refused = board.refusal(
        "plan-amend",
        &json!({"path": CHANGE, "proves": " w".repeat(10).trim()}),
    );
    assert_eq!(refused["code"], "changes::plan::too_long", "{refused}");
    assert_eq!(amendments(&board), 0);
    board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "It stops."}),
    );
    assert_eq!(amendments(&board), 1);
}

#[test]
fn next_lists_the_amendments_since_the_last_full_plan_and_none_after_a_new_one() {
    let board = Changes::new();
    let first = planned(&board, PLAN);
    let proved = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "It stops."}),
    );
    std::thread::sleep(std::time::Duration::from_millis(2));
    let unproved = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "does_not_prove": "Retries."}),
    );
    let next = board.call("next", &json!({"path": CHANGE}));
    assert_eq!(
        next["amended"],
        json!([
            {"path": proved["amendment"], "from": first["path"], "sections": [PROVES]},
            {"path": unproved["amendment"], "from": proved["path"],
             "sections": [DOES_NOT_PROVE]},
        ])
    );
    std::thread::sleep(std::time::Duration::from_millis(2));
    board.call_stdin(
        "plan",
        &json!({"path": CHANGE, "text": PLAN, "paths": PATHS, "answers": answers()}),
    );
    let next = board.call("next", &json!({"path": CHANGE}));
    assert!(next.get("amended").is_none(), "{next}");
}

#[test]
fn the_pull_request_body_lists_the_headings_each_amendment_filled() {
    let board = Changes::new();
    planned(&board, PLAN);
    let output = board.call(
        "plan-amend",
        &json!({"path": CHANGE, "proves": "It stops.", "does_not_prove": "Retries."}),
    );
    board.call("pr", &json!({"path": CHANGE}));
    let body = board.text("changes/t/pr.md");
    assert!(
        body.contains(&format!(
            "## Plan amendments\n\nThese were added to the plan after it was written, with \
             `board changes plan-amend`:\n\n- `{}` filled the sections {PROVES}, \
             {DOES_NOT_PROVE}\n",
            output["amendment"].as_str().unwrap()
        )),
        "{body}"
    );
}
