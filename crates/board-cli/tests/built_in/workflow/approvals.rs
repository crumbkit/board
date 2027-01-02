//! Approvals through the binary: `workflow.approve`, `withdraw`, `release`
//! and `reopen-approval` write `changes/approval/v2` records, and
//! `workflow.approved` derives each approved change's state from them on
//! every read. The clock is real, so a record meant to be old is written by
//! hand with a time in 2020, and one meant to be recent is written by a
//! capability.

use super::*;

const CHANGE: &str = "/changes/fix-the-sync";
const PLAN: &str = "/changes/fix-the-sync/plan.md";
const DECISION: &str = "/decisions/land-it";
const OLD: &str = "2020-01-01T00:00:00Z";

/// The development workflow with an approval policy: a 24-hour window,
/// and only the person `ana` may release.
fn policed() -> String {
    let mut workflow: Value = serde_json::from_str(WORKFLOW).unwrap();
    workflow["approval"] = json!({"window_hours": 24, "releasers": [{"person": "ana"}]});
    workflow.to_string()
}

/// A board with the tasks, workflow and plans plugins, the policed
/// workflow, a change on /tasks/fix-the-sync.md, its plan and a decision
/// that holds the owner's words.
fn approving() -> Fixture {
    let board = Fixture::enabling(&["tasks", "workflow", "plans"]);
    board
        .write("workflows/development.json", &policed())
        .write("tasks/fix-the-sync.md", &task("Fix the sync", ""))
        .write("changes/fix-the-sync/plan.md", "# Plan\n\nFix it.\n")
        .write(
            "decisions/land-it.json",
            &json!({"$type": "plans/decision/v1", "decision": "Land the sync fix.",
                "why": "The owner asked.", "by": {"person": "ana"},
                "decided": "2026-12-21T21:25:00Z"})
            .to_string(),
        );
    start(&board, &[]);
    board
}

/// `workflow.approve` of the change through `through`, with `after` and
/// `flags` added.
fn approve(board: &Fixture, through: &str, after: &str, flags: &[&str]) -> Value {
    board.call("workflow.approve", &approve_flags(through, after, flags))
}

fn approve_flags<'a>(through: &'a str, after: &'a str, flags: &[&'a str]) -> Vec<&'a str> {
    let mut arguments = vec![
        "--change",
        CHANGE,
        "--through",
        through,
        "--words",
        "Make sure it lands.",
        "--after",
        after,
        "--person",
        "ana",
    ];
    if !flags.contains(&"--plan") {
        arguments.extend(["--plan", PLAN]);
    }
    if !flags.contains(&"--relayed_by") && !flags.contains(&"--source") {
        arguments.extend(["--source", DECISION]);
    }
    arguments.extend(flags);
    arguments
}

/// `workflow.<capability>` of the change with `why`, `after` and `flags`.
fn record_kind(board: &Fixture, capability: &str, after: &str, flags: &[&str]) -> Value {
    let mut arguments = vec!["--change", CHANGE, "--why", "Because.", "--after", after];
    arguments.extend(flags);
    board.call(&format!("workflow.{capability}"), &arguments)
}

/// Each approved change as `(change, state, cause)`.
fn states(board: &Fixture, flags: &[&str]) -> Vec<(String, String, Value)> {
    let output = board.call("workflow.approved", flags);
    (output["changes"].as_array().unwrap().iter())
        .map(|row| {
            (
                row["change"].as_str().unwrap().to_owned(),
                row["state"].as_str().unwrap().to_owned(),
                row["cause"].clone(),
            )
        })
        .collect()
}

/// The one state of the change, or None when it is not approved.
fn state(board: &Fixture) -> Option<(String, Value)> {
    let found = states(board, &[]);
    assert!(found.len() <= 1, "{found:?}");
    found
        .into_iter()
        .next()
        .map(|(_, state, cause)| (state, cause))
}

fn path(output: &Value) -> String {
    output["path"].as_str().unwrap().to_owned()
}

/// A hand-written approval record of `kind` at `at` with `fields` added.
fn written(kind: &str, at: &str, fields: &Value) -> String {
    record(
        json!({"$type": "changes/approval/v1", "kind": kind, "at": at, "by": {"person": "ana"}}),
        fields,
    )
}

/// An approve record at `at` through `through`, naming the plan's blob
/// as `blob`.
fn approval_at(at: &str, through: &str, blob: &str) -> String {
    written(
        "approve",
        at,
        &json!({"plan": PLAN, "plan_blob": blob, "through": through,
            "words": "Make sure it lands.", "source": DECISION}),
    )
}

/// The git blob of the plan as `workflow.approve` records it.
fn plan_blob(board: &Fixture) -> String {
    let output = approve(board, "build", "none", &[]);
    let record: Value =
        serde_json::from_str(&board.read(&format!("{}.json", &path(&output)[1..]))).unwrap();
    board.delete(&format!("{}.json", &path(&output)[1..]));
    record["plan_blob"].as_str().unwrap().to_owned()
}

/// Rewrites the change as started in 2020 with no notes, at `step`.
fn aged(board: &Fixture, step: &str) {
    let mut record = change(board, "fix-the-sync");
    record.as_object_mut().unwrap().remove("notes");
    record["started"] = json!(OLD);
    record["step"] = json!(step);
    board.write("changes/fix-the-sync.json", &record.to_string());
}

#[test]
fn an_approval_writes_its_record_and_the_change_is_moving_until_its_step_reaches_through() {
    let board = approving();
    assert_eq!(state(&board), None);
    let output = approve(&board, "build", "none", &[]);
    assert_eq!(
        (&output["change"], &output["kind"]),
        (&json!(CHANGE), &json!("approve"))
    );
    let written = path(&output);
    assert!(
        written.starts_with("/changes/fix-the-sync/approvals/"),
        "{written}"
    );
    let record: Value =
        serde_json::from_str(&board.read(&format!("{}.json", &written[1..]))).unwrap();
    assert_eq!(record["kind"], "approve");
    assert_eq!(record["by"], json!({"person": "ana"}));
    assert_eq!(record["plan"], PLAN);
    assert_eq!(record["through"], "build");
    assert_eq!(record["source"], DECISION);
    assert_eq!(record["words"], "Make sure it lands.");
    assert_eq!(record["plan_blob"].as_str().unwrap().len(), 40, "{record}");
    assert_eq!(
        board
            .checked("/changes/fix-the-sync/approvals/")
            .values()
            .collect::<Vec<_>>(),
        [&None]
    );
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
    board.call("workflow.next", &["--change", CHANGE]);
    assert_eq!(state(&board), Some(("reached".to_owned(), Value::Null)));
    let listed = board.call("workflow.approved", &[]);
    assert_eq!(listed["changes"][0]["approval"], json!(written));
    assert_eq!(listed["changes"][0]["through"], "build");
    assert_eq!(listed["stalled"], 0);
}

#[test]
fn an_approval_through_done_keeps_the_change_moving_until_it_is_done() {
    let board = approving();
    approve(&board, "done", "none", &[]);
    board.call("workflow.next", &["--change", CHANGE, "--to", "review"]);
    assert_eq!(state(&board).unwrap().0, "moving");
    board.call("workflow.next", &["--change", CHANGE, "--to", "done"]);
    assert_eq!(state(&board), None);
}

#[test]
fn the_window_keeps_an_approved_change_moving_and_past_it_the_change_is_stalled_until_a_note() {
    let board = approving();
    let blob = plan_blob(&board);
    aged(&board, "plan");
    board.write(
        "changes/fix-the-sync/approvals/20200101T000000Z-0001.json",
        &approval_at(OLD, "review", &blob),
    );
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("no_activity")))
    );
    board.call(
        "workflow.next",
        &["--change", CHANGE, "--stay", "--note", "Still on it."],
    );
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
    // A workflow with no window lets no change stall for lack of activity.
    aged(&board, "plan");
    board.write("workflows/development.json", WORKFLOW);
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
}

#[test]
fn an_open_question_that_names_a_stalled_change_keeps_it_moving_and_an_answered_one_does_not() {
    let board = approving();
    let blob = plan_blob(&board);
    aged(&board, "plan");
    board.write(
        "changes/fix-the-sync/approvals/20200101T000000Z-0001.json",
        &approval_at(OLD, "review", &blob),
    );
    let question = |fields: Value| {
        record(
            json!({"$type": "plans/question/v2", "question": "Which way?", "by": {"person": "ana"},
                "asked": OLD, "status": "open", "refs": ["/projects/a"]}),
            &fields,
        )
    };
    board.write("projects/a.md", "# A\n");
    board.write("questions/other.json", &question(json!({})));
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("no_activity")))
    );
    board.write("questions/refs.json", &question(json!({"refs": [CHANGE]})));
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
    board.delete("questions/refs.json");
    board.write(
        "questions/blocks.json",
        &question(json!({"blocks": CHANGE})),
    );
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
    board.write(
        "answers/blocks.json",
        &json!({"$type": "plans/answer/v1", "question": "/questions/blocks",
            "words": "This way.", "by": {"person": "ana"}, "answered": OLD})
        .to_string(),
    );
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("no_activity")))
    );
}

#[test]
fn a_release_its_reopen_and_a_second_release_each_decide_the_approval() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    let released = path(&record_kind(
        &board,
        "release",
        &approved,
        &["--person", "ana"],
    ));
    assert_eq!(state(&board), None);
    let reopened = path(&record_kind(
        &board,
        "reopen-approval",
        &released,
        &["--reverses", &released, "--person", "ana"],
    ));
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
    let listed = board.call("workflow.approved", &[]);
    assert_eq!(listed["changes"][0]["approval"], json!(approved));
    record_kind(&board, "release", &reopened, &["--person", "ana"]);
    assert_eq!(state(&board), None);
}

#[test]
fn a_record_that_reverses_a_reopen_voids_it_so_the_release_it_undid_counts_again() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    let released = path(&record_kind(
        &board,
        "release",
        &approved,
        &["--person", "ana"],
    ));
    let reopened = path(&record_kind(
        &board,
        "reopen-approval",
        &released,
        &["--reverses", &released, "--person", "ana"],
    ));
    assert_eq!(state(&board).unwrap().0, "moving");
    record_kind(
        &board,
        "reopen-approval",
        &reopened,
        &["--reverses", &reopened, "--person", "ana"],
    );
    assert_eq!(state(&board), None);
}

#[test]
fn a_withdraw_ends_the_approval_and_a_later_approval_starts_it_again() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    let withdrawn = path(&record_kind(
        &board,
        "withdraw",
        &approved,
        &["--person", "ana"],
    ));
    assert_eq!(state(&board), None);
    approve(&board, "review", &withdrawn, &[]);
    assert_eq!(state(&board).unwrap().0, "moving");
}

/// A change whose approval is a v1 record, from before approvals had a
/// second version, reads it and the v2 records written after it as one
/// history: a v2 withdrawal ends the v1 approval, and a v2 reopen that
/// reverses the withdrawal puts the v1 approval back in force.
#[test]
fn v1_and_v2_approval_records_of_one_change_read_as_one_history() {
    let board = approving();
    let blob = plan_blob(&board);
    let first = "/changes/fix-the-sync/approvals/20261221T212500Z-0001";
    board.write(
        &format!("{}.json", &first[1..]),
        &approval_at("2026-12-21T21:25:00Z", "review", &blob),
    );
    assert_eq!(state(&board).unwrap().0, "moving");
    let withdrawn = path(&record_kind(
        &board,
        "withdraw",
        first,
        &["--person", "ana"],
    ));
    let record: Value =
        serde_json::from_str(&board.read(&format!("{}.json", &withdrawn[1..]))).unwrap();
    assert_eq!(record["$type"], "changes/approval/v2");
    assert_eq!(state(&board), None);
    record_kind(
        &board,
        "reopen-approval",
        &withdrawn,
        &["--reverses", &withdrawn, "--person", "ana"],
    );
    assert_eq!(state(&board).unwrap().0, "moving");
    let checked = board.checked("/changes/fix-the-sync/approvals/");
    assert_eq!(checked.len(), 3, "{checked:?}");
    assert!(checked.values().all(Option::is_none), "{checked:?}");
}

#[test]
fn records_at_one_time_are_flagged_simultaneous_until_a_later_record_settles_them() {
    let board = approving();
    let blob = plan_blob(&board);
    let at = "2026-12-21T21:25:00Z";
    board
        .write(
            "changes/fix-the-sync/approvals/a.json",
            &approval_at(at, "review", &blob),
        )
        .write(
            "changes/fix-the-sync/approvals/b.json",
            &written("withdraw", at, &json!({"why": "Not now."})),
        );
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("simultaneous")))
    );
    approve(&board, "review", "/changes/fix-the-sync/approvals/b", &[]);
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
    // Records written in turn never share a time, however fast.
    let records: Vec<Value> = board
        .checked("/changes/fix-the-sync/approvals/")
        .keys()
        .map(|path| serde_json::from_str(&board.read(&format!("{}.json", &path[1..]))).unwrap())
        .collect();
    let mut times: Vec<&str> = records.iter().map(|r| r["at"].as_str().unwrap()).collect();
    times.sort_unstable();
    assert_eq!(times, [at, at, times[2]]);
    assert_ne!(times[2], at);
}

#[test]
fn a_write_whose_after_is_not_the_newest_record_is_refused_and_one_naming_it_admitted() {
    let board = approving();
    let first = path(&approve(&board, "review", "none", &[]));
    for stale in ["none", "/changes/fix-the-sync/approvals/gone"] {
        let refused = board.refusal(
            "workflow.withdraw",
            &[
                "--change", CHANGE, "--why", "Not now.", "--after", stale, "--person", "ana",
            ],
        );
        assert_eq!(refused["code"], "workflow::approval::moved", "{refused}");
        assert_eq!(board.checked("/changes/fix-the-sync/approvals/").len(), 1);
    }
    record_kind(&board, "withdraw", &first, &["--person", "ana"]);
    assert_eq!(board.checked("/changes/fix-the-sync/approvals/").len(), 2);
}

#[test]
fn a_release_by_someone_the_policy_does_not_list_is_stalled_and_one_by_a_releaser_is_not() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    let unlisted = path(&record_kind(
        &board,
        "release",
        &approved,
        &["--person", "bo"],
    ));
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("release_unlisted")))
    );
    record_kind(&board, "release", &unlisted, &["--person", "ana"]);
    assert_eq!(state(&board), None);
}

#[test]
fn an_approved_change_whose_plan_changed_is_stalled_and_its_unchanged_twin_is_not() {
    let board = approving();
    approve(&board, "review", "none", &[]);
    assert_eq!(state(&board).unwrap().0, "moving");
    board.write(
        "changes/fix-the-sync/plan.md",
        "# Plan\n\nFix it another way.\n",
    );
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("plan_changed")))
    );
}

#[test]
fn an_approved_change_is_listed_until_it_is_dropped_or_done() {
    let board = approving();
    approve(&board, "review", "none", &[]);
    assert_eq!(state(&board).unwrap().0, "moving");
    board.call("workflow.next", &["--change", CHANGE, "--to", "dropped"]);
    assert_eq!(state(&board), None);
    let mut record = change(&board, "fix-the-sync");
    record["step"] = json!("done");
    board.write("changes/fix-the-sync.json", &record.to_string());
    assert_eq!(state(&board), None);
}

#[test]
fn a_release_by_someone_the_policy_does_not_list_stops_counting_once_the_change_is_done() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    record_kind(&board, "release", &approved, &["--person", "bo"]);
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("release_unlisted")))
    );
    let mut record = change(&board, "fix-the-sync");
    record["step"] = json!("done");
    board.write("changes/fix-the-sync.json", &record.to_string());
    assert_eq!(state(&board), None);
    assert_eq!(
        board.call("workflow.approved", &["--stalled"])["stalled"],
        0
    );
}

#[test]
fn approved_lists_the_oldest_approval_first_and_stalled_keeps_only_the_stalled() {
    let board = approving();
    let blob = plan_blob(&board);
    board.write("tasks/second.md", &task("Second", ""));
    board.call(
        "workflow.start",
        &[
            "--task",
            "/tasks/second.md",
            "--workflow",
            "/workflows/development",
        ],
    );
    aged(&board, "plan");
    // The change named first was approved last.
    board
        .write(
            "changes/fix-the-sync/approvals/x.json",
            &approval_at("2020-02-01T00:00:00Z", "review", &blob),
        )
        .write(
            "changes/second/approvals/x.json",
            &approval_at("2020-01-01T00:00:00Z", "review", &blob),
        );
    let listed: Vec<(String, String)> = states(&board, &[])
        .into_iter()
        .map(|(change, state, _)| (change, state))
        .collect();
    assert_eq!(
        listed,
        [
            ("/changes/second".to_owned(), "moving".to_owned()),
            (CHANGE.to_owned(), "stalled".to_owned())
        ]
    );
    assert_eq!(states(&board, &["--stalled"]).len(), 1);
    let output = board.call("workflow.approved", &["--format", "markdown"]);
    assert_eq!(output["stalled"], 1);
    let markdown = output["markdown"].as_str().unwrap();
    assert!(markdown.starts_with("# Approved changes\n"), "{markdown}");
    let second = markdown.find("- /changes/second, Second: at plan").unwrap();
    let first = markdown
        .find("- /changes/fix-the-sync, Fix the sync: at plan, approved through review on 2020-02-01. Stalled: nothing has happened on it within its workflow's window.")
        .unwrap();
    assert!(second < first, "{markdown}");
    assert_eq!(
        board.call("workflow.approved", &[])["markdown"],
        Value::Null
    );
}

/// `plans decide` writes `/decisions/<id>.md`, and an approval takes it by
/// that path or without `.md`, as plans `--refs` does. A decision written
/// as JSON still passes by its own path.
#[test]
fn an_approve_takes_a_markdown_decision_by_its_md_path_or_without_md_and_a_json_one_by_its_path() {
    for spelling in ["md", "bare", "json"] {
        let board = approving();
        let decided = board.call(
            "plans.decide",
            &[
                "--decision",
                "Land the sync change.",
                "--why",
                "The owner asked.",
                "--person",
                "ana",
                "--refs",
                PLAN,
            ],
        );
        let markdown = decided["path"].as_str().unwrap();
        assert!(is_markdown(markdown), "{decided}");
        let (source, held) = match spelling {
            "md" => (markdown, markdown),
            "bare" => (markdown.trim_end_matches(".md"), markdown),
            _ => (DECISION, DECISION),
        };
        let output = approve(&board, "build", "none", &["--source", source]);
        let record: Value =
            serde_json::from_str(&board.read(&format!("{}.json", &path(&output)[1..]))).unwrap();
        assert_eq!(record["source"], held, "{spelling}");
        assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
        board.call("workflow.next", &["--change", CHANGE]);
        assert_eq!(state(&board), Some(("reached".to_owned(), Value::Null)));
    }
}

/// An answer of each version the plans plugin writes holds the owner's
/// words, so each is a source an approval may name.
#[test]
fn an_answer_of_each_plans_version_is_a_source_an_approval_names() {
    for version in ["v1", "v2", "v3"] {
        let board = approving();
        board
            .write(
                "questions/land.json",
                &json!({"$type": "plans/question/v2", "question": "Land it?", "by": {"person": "ana"},
                    "asked": OLD, "status": "open"})
                .to_string(),
            )
            .write(
                "answers/land.json",
                &json!({"$type": format!("plans/answer/{version}"), "question": "/questions/land",
                    "words": "Land it.", "by": {"person": "ana"}, "answered": OLD})
                .to_string(),
            );
        let output = approve(&board, "build", "none", &["--source", "/answers/land"]);
        let at = path(&output);
        let record: Value =
            serde_json::from_str(&board.read(&format!("{}.json", &at[1..]))).unwrap();
        assert_eq!(record["source"], "/answers/land", "{version}");
        // The approval's schema accepts an answer of this version as its source.
        assert_eq!(board.checked(&at), codes(&[(&at, None)]), "{version}");
    }
}

#[test]
fn an_approve_with_a_bad_step_plan_or_source_is_refused_writing_nothing_and_a_good_one_admitted() {
    let board = approving();
    for (through, flags, code) in [
        ("ship", vec![], "workflow::approve::no_step"),
        (
            "review",
            vec!["--plan", "/changes/fix-the-sync/gone.md"],
            "workflow::approve::no_plan",
        ),
        (
            "review",
            vec!["--source", "/tasks/fix-the-sync.md"],
            "workflow::approve::bad_source",
        ),
        (
            "review",
            vec!["--source", DECISION, "--relayed_by", "local_84ccdcef"],
            "workflow::approve::no_source",
        ),
    ] {
        let refused = board.refusal("workflow.approve", &approve_flags(through, "none", &flags));
        assert_eq!(refused["code"], code, "{refused}");
        assert!(
            board.checked("/changes/fix-the-sync/approvals/").is_empty(),
            "{code}"
        );
    }
    let output = approve(
        &board,
        "review",
        "none",
        &["--relayed_by", "local_84ccdcef"],
    );
    let record: Value =
        serde_json::from_str(&board.read(&format!("{}.json", &path(&output)[1..]))).unwrap();
    assert_eq!(record["relayed_by"], json!({"session": "local_84ccdcef"}));
    assert_eq!(record.get("source"), None);
    assert_eq!(
        board
            .checked("/changes/fix-the-sync/approvals/")
            .values()
            .collect::<Vec<_>>(),
        [&None]
    );
}

#[test]
fn a_record_with_no_one_who_acted_is_refused_and_one_by_the_calling_session_admitted() {
    let board = approving();
    let arguments = ["--change", CHANGE, "--why", "Not now.", "--after", "none"];
    let refused = board.refusal("workflow.withdraw", &arguments);
    assert_eq!(
        refused["code"], "workflow::withdraw::no_author",
        "{refused}"
    );
    let called: Vec<&str> = ["--json", "call", "workflow.withdraw"]
        .into_iter()
        .chain(arguments)
        .collect();
    let output = board.run_inheriting(&called, "", &[SESSION]);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let written = json(&output)["data"]["output"]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let record: Value =
        serde_json::from_str(&board.read(&format!("{}.json", &written[1..]))).unwrap();
    assert_eq!(record["by"], json!({"session": SESSION.1}));
}

#[test]
fn a_reopen_that_names_no_record_of_the_change_is_refused_and_one_naming_its_release_admitted() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    let released = path(&record_kind(
        &board,
        "release",
        &approved,
        &["--person", "ana"],
    ));
    let refused = board.refusal(
        "workflow.reopen-approval",
        &[
            "--change",
            CHANGE,
            "--why",
            "Oops.",
            "--after",
            &released,
            "--reverses",
            "/changes/other/approvals/x",
            "--person",
            "ana",
        ],
    );
    assert_eq!(
        refused["code"], "workflow::reopen_approval::no_record",
        "{refused}"
    );
    record_kind(
        &board,
        "reopen-approval",
        &released,
        &["--reverses", &released, "--person", "ana"],
    );
    assert_eq!(state(&board).unwrap().0, "moving");
}

#[test]
fn the_waiting_line_counts_stalled_approved_changes_and_drops_the_clause_when_none_are() {
    let board = approving();
    let line = |board: &Fixture| board.call("plans.waiting", &[]);
    assert_eq!(
        line(&board),
        json!({"total": 0, "blocking": 0, "unreadable": 0, "stalled": 0,
            "approvals_unreadable": false, "elsewhere": 0, "line": "No questions are waiting for you."})
    );
    let blob = plan_blob(&board);
    aged(&board, "plan");
    board.write(
        "changes/fix-the-sync/approvals/20200101T000000Z-0001.json",
        &approval_at(OLD, "review", &blob),
    );
    let waiting = line(&board);
    assert_eq!(waiting["stalled"], 1);
    assert_eq!(
        waiting["line"],
        "No questions are waiting for you, and 1 approved change is stalled."
    );
    board.write(
        "questions/q.json",
        &json!({"$type": "plans/question/v1", "question": "Which way?", "by": {"person": "ana"},
            "asked": OLD, "status": "open"})
        .to_string(),
    );
    assert_eq!(
        line(&board)["line"],
        "1 question is waiting for you, and 1 approved change is stalled. Run /ask to answer it."
    );
}

#[test]
fn the_waiting_line_of_a_board_without_the_workflow_plugin_counts_no_stalled_change() {
    let board = Fixture::enabling(&["plans"]);
    assert_eq!(
        board.call("plans.waiting", &[]),
        json!({"total": 0, "blocking": 0, "unreadable": 0, "stalled": 0,
            "approvals_unreadable": false, "elsewhere": 0, "line": "No questions are waiting for you."})
    );
}

#[test]
fn a_withdraw_by_someone_the_policy_does_not_list_is_stalled_and_one_by_a_releaser_is_not() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    let unlisted = path(&record_kind(
        &board,
        "withdraw",
        &approved,
        &["--agent", "rogue"],
    ));
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("release_unlisted")))
    );
    record_kind(&board, "withdraw", &unlisted, &["--person", "ana"]);
    assert_eq!(state(&board), None);
}

#[test]
fn a_reopen_that_reverses_the_approval_by_someone_the_policy_does_not_list_is_stalled() {
    let board = approving();
    let approved = path(&approve(&board, "review", "none", &[]));
    let reopened = path(&record_kind(
        &board,
        "reopen-approval",
        &approved,
        &["--reverses", &approved, "--agent", "rogue"],
    ));
    assert_eq!(
        state(&board),
        Some(("stalled".to_owned(), json!("release_unlisted")))
    );
    let withdrawn = path(&record_kind(
        &board,
        "withdraw",
        &reopened,
        &["--person", "ana"],
    ));
    assert_eq!(state(&board), None);
    let listed = path(&approve(&board, "review", &withdrawn, &[]));
    record_kind(
        &board,
        "reopen-approval",
        &listed,
        &["--reverses", &listed, "--person", "ana"],
    );
    assert_eq!(state(&board), None);
}

#[test]
fn a_record_by_an_agent_or_a_person_also_names_the_calling_session() {
    let board = approving();
    let mut after = "none".to_owned();
    for (flag, name) in [("--agent", "lead"), ("--person", "ana")] {
        let called = [
            "--json",
            "call",
            "workflow.withdraw",
            "--change",
            CHANGE,
            "--why",
            "Not now.",
            "--after",
            &after,
            flag,
            name,
        ];
        let output = board.run_inheriting(&called, "", &[SESSION]);
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        let written = json(&output)["data"]["output"]["path"]
            .as_str()
            .unwrap()
            .to_owned();
        let record: Value =
            serde_json::from_str(&board.read(&format!("{}.json", &written[1..]))).unwrap();
        assert_eq!(
            record["by"],
            json!({&flag[2..]: name, "session": SESSION.1}),
            "{record}"
        );
        after = written;
    }
}

#[test]
fn approved_given_the_paths_open_questions_name_reads_no_question_itself() {
    let board = approving();
    let blob = plan_blob(&board);
    aged(&board, "plan");
    board.write(
        "changes/fix-the-sync/approvals/20200101T000000Z-0001.json",
        &approval_at(OLD, "review", &blob),
    );
    board.write(
        "questions/refs.json",
        &json!({"$type": "plans/question/v2", "question": "Which way?", "by": {"person": "ana"},
            "asked": OLD, "status": "open", "refs": [CHANGE]})
        .to_string(),
    );
    assert_eq!(state(&board), Some(("moving".to_owned(), Value::Null)));
    let given = |asked: &[&str]| {
        let mut flags = vec![];
        for each in asked {
            flags.extend(["--asked", each]);
        }
        states(&board, &flags)
            .into_iter()
            .map(|(_, state, cause)| (state, cause))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        given(&["/projects/a"]),
        [("stalled".to_owned(), json!("no_activity"))]
    );
    assert_eq!(given(&[CHANGE]), [("moving".to_owned(), Value::Null)]);
    assert_eq!(board.call("plans.waiting", &[])["stalled"], 0);
}

/// Approves the change through review, approves it again through done, and
/// has `reverser` write a reopen that reverses the second approval. The
/// first approval is then in force again, so the change reads approved
/// through review, by the first approval, and moving.
fn reversing_a_later_approval_leaves_the_earlier_one_in_force(reverser: &[&str]) {
    let board = approving();
    let first = path(&approve(&board, "review", "none", &[]));
    let second = path(&approve(&board, "done", &first, &[]));
    let mut flags = vec!["--reverses", second.as_str()];
    flags.extend(reverser);
    record_kind(&board, "reopen-approval", &second, &flags);
    let listed = board.call("workflow.approved", &[]);
    assert_eq!(listed["changes"].as_array().unwrap().len(), 1, "{listed}");
    let row = &listed["changes"][0];
    assert_eq!(row["approval"], json!(first), "{listed}");
    assert_eq!(row["through"], json!("review"), "{listed}");
    assert_eq!(row["state"], json!("moving"), "{listed}");
    assert_eq!(row["cause"], Value::Null, "{listed}");
}

#[test]
fn a_reopen_that_reverses_a_later_approval_by_a_releaser_leaves_the_earlier_one_in_force() {
    reversing_a_later_approval_leaves_the_earlier_one_in_force(&["--person", "ana"]);
}

#[test]
fn a_reopen_that_reverses_a_later_approval_by_someone_unlisted_leaves_the_earlier_one_in_force() {
    reversing_a_later_approval_leaves_the_earlier_one_in_force(&["--agent", "rogue"]);
}
