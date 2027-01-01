//! `runs.record`: recording `runs/run/v1` (and auto-creating missing
//! `runs/suite/v1` records) from the CLI and from another Starlark plugin.

use super::*;

fn record_stdin(board: &Fixture, input: &Value) -> Value {
    let out = board.run_with(
        &["--json", "call", "runs.record", "--stdin"],
        &input.to_string(),
    );
    assert_eq!(out.code, 0, "{}\n{}", text(&out.stdout), text(&out.stderr));
    json(&out)["data"]["output"].clone()
}

#[test]
fn record_auto_creates_missing_suite_then_records_into_existing_and_latest_and_trend_read_both() {
    let board = board();
    let first = record_stdin(
        &board,
        &json!({
            "suite": "/suites/board-compliance",
            "kind": "compliance",
            "method": "Run compliance checks.",
            "subjects": ["crumbkit/board"],
            "started": "2026-10-01T09:00:00Z",
            "measures": {"score": 95, "checks": 20},
            "results": [{"case": "no-secrets", "outcome": "pass"}],
            "versions": {"board": "e08d0012"},
            "summary": "First compliance check.",
        }),
    );
    assert_eq!(first["suite"], "/suites/board-compliance");
    assert_eq!(first["created_suite"], true);
    assert_eq!(first["outcome"], "pass");
    assert_eq!(first["passed"], 1);
    assert_eq!(first["failed"], 0);
    assert_eq!(first["skipped"], 0);
    let first_path = first["path"].as_str().unwrap();
    assert!(
        first_path.starts_with("/suites/board-compliance/runs/20261001T0900Z-"),
        "{first_path}"
    );

    let stored_suite: Value =
        serde_json::from_str(&board.read("suites/board-compliance.json")).unwrap();
    assert_eq!(stored_suite["$type"], "runs/suite/v1");
    assert_eq!(stored_suite["kind"], "compliance");
    assert_eq!(stored_suite["method"], "Run compliance checks.");
    assert_eq!(stored_suite["subjects"], json!(["crumbkit/board"]));

    // Second run into the existing suite does not recreate or overwrite it.
    let second = record_stdin(
        &board,
        &json!({
            "suite": "/suites/board-compliance",
            "method": "Ignored because suite exists.",
            "started": "2026-10-02T10:30:00Z",
            "finished": "2026-10-02T10:31:00Z",
            "measures": {"score": 98, "checks": 20},
            "results": [{"case": "no-secrets", "outcome": "pass"}],
        }),
    );
    assert_eq!(second["created_suite"], false);
    assert_eq!(second["outcome"], "pass");
    let second_path = second["path"].as_str().unwrap();
    assert_ne!(first_path, second_path);
    let suite_after: Value =
        serde_json::from_str(&board.read("suites/board-compliance.json")).unwrap();
    assert_eq!(suite_after["method"], "Run compliance checks.");

    // `runs.latest` and `runs.trend` immediately read both runs.
    let latest_out = latest(&board, "/suites/board-compliance");
    assert_eq!(latest_out["run"]["path"], second_path);
    assert_eq!(latest_out["run"]["outcome"], "pass");
    assert_eq!(latest_out["run"]["measures"]["score"], 98);
    assert_eq!(latest_out["not_counted"], 0);
    assert_eq!(latest_out["unreadable"], 0);

    let (values, trend_out) = trend(&board, "/suites/board-compliance", &["--measure", "score"]);
    assert_eq!(values, [json!(98.0), json!(95.0)]);
    assert_eq!(trend_out["total"], 2);

    // `board check` reports zero schema or reference errors.
    let checked = board.run(&["check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stdout));
}

#[test]
fn record_refuses_missing_suite_when_create_suite_is_false_and_refuses_non_suite_record() {
    let board = board();
    let refused = board.refusal(
        "runs.record",
        &["--suite", "/suites/missing", "--create_suite", "false"],
    );
    assert_eq!(refused["code"], "runs::suite::not_found", "{refused}");
    assert!(!board.board.workdir().join("suites/missing.json").exists());

    board.write("suites/other.json", r#"{"$type": "other/note/v1"}"#);
    let wrong = board.refusal("runs.record", &["--suite", "/suites/other"]);
    assert_eq!(wrong["code"], "runs::record::not_a_suite", "{wrong}");
}

#[test]
fn record_counts_passing_failing_erred_and_skipped_results_and_enforces_schema_notes() {
    let board = board();
    let out = record_stdin(
        &board,
        &json!({
            "suite": "/suites/mixed",
            "results": [
                {"case": "a", "outcome": "pass"},
                {"case": "b", "outcome": "fail", "note": "expected 1, got 2"},
                {"case": "c", "outcome": "error", "note": "timed out"},
                {"case": "d", "outcome": "skipped", "note": "no network"},
                {"case": "e", "measures": {"ms": 12.5}},
            ],
            "measures": {"total": 5},
        }),
    );
    assert_eq!(out["outcome"], "fail");
    assert_eq!(out["passed"], 1);
    assert_eq!(out["failed"], 2);
    assert_eq!(out["skipped"], 1);

    let latest_out = latest(&board, "/suites/mixed");
    assert_eq!(latest_out["run"]["outcome"], "fail");
    assert_eq!(latest_out["run"]["failed"], json!(["b", "c"]));

    // A failing result without a note is refused by schema validation on put.
    let bad = board.run_with(
        &["--json", "call", "runs.record", "--stdin"],
        &json!({
            "suite": "/suites/mixed",
            "results": [{"case": "x", "outcome": "fail"}],
        })
        .to_string(),
    );
    assert_eq!(bad.code, 1, "{}", text(&bad.stdout));
    let refused = json(&bad);
    assert_eq!(refused["code"], "runs::board::refused", "{refused}");
    assert_eq!(
        refused["fields"]["code"], "board::put::invalid",
        "{refused}"
    );
    assert_eq!(
        refused["fields"]["refusals"][0]["code"], "board::record::invalid",
        "{refused}"
    );
}

#[test]
fn record_captures_actor_from_flags_and_session_env_and_omits_by_when_absent() {
    let board = board();
    let bare = board.call("runs.record", &["--suite", "/suites/actors"]);
    let bare_path = bare["path"].as_str().unwrap().trim_start_matches('/');
    let bare_rec: Value = serde_json::from_str(&board.read(&format!("{bare_path}.json"))).unwrap();
    assert_eq!(bare_rec.get("by"), None, "{bare_rec}");

    let flagged = board.call(
        "runs.record",
        &[
            "--suite",
            "/suites/actors",
            "--program",
            "claude-code",
            "--agent",
            "compliance bot",
            "--written_by",
            "xray/compliance",
        ],
    );
    let flagged_path = flagged["path"].as_str().unwrap().trim_start_matches('/');
    let flagged_rec: Value =
        serde_json::from_str(&board.read(&format!("{flagged_path}.json"))).unwrap();
    assert_eq!(
        flagged_rec["by"],
        json!({"program": "claude-code", "agent": "compliance bot"})
    );
    assert_eq!(flagged_rec["written_by"], "xray/compliance");

    let env_out = board.run_inheriting(
        &[
            "--json",
            "call",
            "runs.record",
            "--suite",
            "/suites/actors",
            "--program",
            "codex",
        ],
        "",
        &[("BOARD_SESSION", "local_ab12")],
    );
    assert_eq!(env_out.code, 0, "{}", text(&env_out.stdout));
    let env_path = json(&env_out)["data"]["output"]["path"]
        .as_str()
        .unwrap()
        .trim_start_matches('/')
        .to_owned();
    let env_rec: Value = serde_json::from_str(&board.read(&format!("{env_path}.json"))).unwrap();
    assert_eq!(
        env_rec["by"],
        json!({"program": "codex", "session": "local_ab12"})
    );
}

#[test]
fn another_starlark_plugin_can_invoke_runs_record_via_board_call() {
    let board = board();
    let manifest = json!({
        "$type": "board/plugin/v1",
        "summary": "Compliance runner calling runs.record.",
        "capabilities": [{
            "name": "compliance",
            "description": "Record a compliance run via runs.record.",
            "input": {"type": "object", "additionalProperties": false},
            "output": {"type": "object", "required": ["run", "created_suite", "outcome"]},
            "read_only": false,
        }],
        "writes": [],
    });
    let source = "\
def compliance(input):
    out, err = board.call('runs.record', {
        'suite': '/suites/xray-compliance',
        'kind': 'compliance',
        'method': 'Recorded by xray compliance.',
        'subjects': ['crumbkit/board'],
        'measures': {'violations': 0},
        'results': [{'case': 'clean-tree', 'outcome': 'pass'}],
        'written_by': 'xray/compliance',
    })
    if err != None:
        refuse('xray::compliance::failed', err['message'])
    return {'run': out['path'], 'created_suite': out['created_suite'], 'outcome': out['outcome']}
";
    board
        .write("plugins/xray/plugin.json", &manifest.to_string())
        .write("plugins/xray/main.star", source);

    let ran = board.run(&[
        "--json",
        "plugin",
        "run",
        "--name",
        "xray",
        "--capability",
        "compliance",
    ]);
    assert_eq!(ran.code, 0, "{}\n{}", text(&ran.stdout), text(&ran.stderr));
    let output = &json(&ran)["data"]["output"];
    assert_eq!(output["created_suite"], true);
    assert_eq!(output["outcome"], "pass");
    let run_path = output["run"].as_str().unwrap();

    let latest_out = latest(&board, "/suites/xray-compliance");
    assert_eq!(latest_out["run"]["path"], run_path);
    assert_eq!(latest_out["run"]["measures"]["violations"], 0);

    let checked = board.run(&["check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stdout));
}

#[test]
fn record_writes_mounted_boards_inner_suite_ref_and_passes_check_and_latest() {
    let mounted = board();
    let sym = std::process::Command::new("git")
        .args(["symbolic-ref", "HEAD", "refs/heads/main"])
        .current_dir(mounted.board.workdir())
        .output()
        .unwrap();
    assert!(sym.status.success(), "{sym:?}");
    mounted.write("suites/ci.json", &suite(&json!({})));
    mounted.committing();

    let parent = board();
    mount(&parent, "boards/ci.json", &mounted.board, mounted.head());

    // Mount root itself cannot hold a suite record.
    let at_root = parent.refusal("runs.record", &["--suite", "/boards/ci"]);
    assert_eq!(at_root["code"], "runs::record::bad_suite", "{at_root}");

    // Record into an existing suite in the writable mounted board.
    let recorded = record_stdin(
        &parent,
        &json!({
            "suite": "/boards/ci/suites/ci",
            "started": "2026-10-03T12:00:00Z",
            "measures": {"tests": 10},
            "results": [{"case": "unit", "outcome": "pass"}],
        }),
    );
    assert_eq!(recorded["suite"], "/boards/ci/suites/ci");
    assert_eq!(recorded["created_suite"], false);
    let run_path = recorded["path"].as_str().unwrap();
    assert!(
        run_path.starts_with("/boards/ci/suites/ci/runs/20261003T1200Z-"),
        "{run_path}"
    );
    let rel = run_path.strip_prefix("/boards/ci/").unwrap();
    let stored: Value = serde_json::from_str(&mounted.read(&format!("{rel}.json"))).unwrap();
    assert_eq!(stored["suite"], "/suites/ci");

    // Also auto-create a new suite inside the writable mounted board.
    let auto = record_stdin(
        &parent,
        &json!({
            "suite": "/boards/ci/suites/nightly",
            "kind": "test",
            "method": "   ",
            "started": "2026-10-04T08:00:00Z",
            "results": [{"case": "smoke", "outcome": "pass"}],
        }),
    );
    assert_eq!(auto["created_suite"], true);
    let nightly_suite: Value = serde_json::from_str(&mounted.read("suites/nightly.json")).unwrap();
    assert_eq!(nightly_suite["method"], "recorded with board runs record");
    let nightly_rel = auto["path"]
        .as_str()
        .unwrap()
        .strip_prefix("/boards/ci/")
        .unwrap();
    let nightly_run: Value =
        serde_json::from_str(&mounted.read(&format!("{nightly_rel}.json"))).unwrap();
    assert_eq!(nightly_run["suite"], "/suites/nightly");

    assert_eq!(
        latest(&parent, "/boards/ci/suites/ci")["run"]["path"],
        run_path
    );
    assert_eq!(
        latest(&parent, "/boards/ci/suites/nightly")["run"]["path"],
        auto["path"]
    );

    let checked = parent.run(&["check"]);
    assert_eq!(checked.code, 0, "{}", text(&checked.stdout));
    let mounted_checked = mounted.run(&["check"]);
    assert_eq!(mounted_checked.code, 0, "{}", text(&mounted_checked.stdout));
}

#[test]
fn record_leaves_no_orphan_suite_when_run_fails_strict_validation() {
    let board = board();
    let bad = board.run_with(
        &["--json", "call", "runs.record", "--stdin"],
        &json!({
            "suite": "/suites/atomic-missing",
            "create_suite": true,
            "method": "Should not be left behind.",
            "results": [{"case": "broken", "outcome": "fail"}],
        })
        .to_string(),
    );
    assert_eq!(bad.code, 1, "{}", text(&bad.stdout));
    let refused = json(&bad);
    assert_eq!(refused["code"], "runs::board::refused", "{refused}");
    assert_eq!(
        refused["fields"]["code"], "board::put::invalid",
        "{refused}"
    );
    assert!(
        !board
            .board
            .workdir()
            .join("suites/atomic-missing.json")
            .exists(),
        "auto-created suite must not be left behind when the run put fails"
    );
}

#[test]
fn record_refuses_bad_suite_paths_via_stdin_and_trims_whitespace_method() {
    let board = board();
    for bad in ["/suites/foo.json", "/suites/foo.md", "/", "/suites/foo/"] {
        let out = board.run_with(
            &["--json", "call", "runs.record", "--stdin"],
            &json!({"suite": bad}).to_string(),
        );
        assert_eq!(out.code, 1, "{bad}: {}", text(&out.stdout));
        let refused = json(&out);
        assert_eq!(
            refused["code"], "runs::record::bad_suite",
            "{bad}: {refused}"
        );
    }

    let trimmed = record_stdin(
        &board,
        &json!({
            "suite": "/suites/blank-method",
            "method": " \t\n ",
        }),
    );
    assert_eq!(trimmed["created_suite"], true);
    let stored: Value = serde_json::from_str(&board.read("suites/blank-method.json")).unwrap();
    assert_eq!(stored["method"], "recorded with board runs record");
}
