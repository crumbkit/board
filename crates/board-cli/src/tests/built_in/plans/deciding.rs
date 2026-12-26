//! `plans.decide` records a decision from its flags at the board's own
//! `/decisions/`.

use super::*;

const DECIDING: [&str; 4] = ["--decision", "Ship it.", "--why", "It is ready."];

/// The decision record `board get` reads at `path`.
fn stored(board: &Fixture, path: &str) -> Value {
    board.json(&["get", path])["data"][0]["record"].clone()
}

#[test]
fn decide_records_every_flag_and_fills_in_its_type_and_time() {
    let board = board();
    board
        .write("projects/a.md", "# A\n")
        .write("questions/q.json", &open(&json!({})));
    let flags = [
        &DECIDING[..],
        &[
            "--session",
            "local_0a1b",
            "--person",
            "pat",
            "--program",
            "claude-code",
            "--refs",
            "/projects/a",
            "--refs",
            "/questions/q#check",
            "--decides",
            "/questions/q",
            "--urls",
            "https://example.com/pull/1",
            "--alternatives",
            "Wait.",
            "--alternatives",
            "Drop it.",
            "--review",
        ],
    ]
    .concat();
    let output = board.call("plans.decide", &flags);
    let path = output["path"].as_str().unwrap();
    assert!(path.starts_with("/decisions/"), "{output}");
    assert!(is_markdown(path), "{output}");
    assert_eq!(
        output,
        json!({"path": path, "line": format!("Recorded {path}.")})
    );
    let mut record = stored(&board, path);
    let decided = record.as_object_mut().unwrap().remove("decided").unwrap();
    assert!(board_model::moment(decided.as_str().unwrap()).is_some());
    assert_eq!(
        record,
        json!({
            "$type": "plans/decision/v1",
            "decision": "Ship it.",
            "why": "It is ready.",
            "by": {"session": "local_0a1b", "person": "pat", "program": "claude-code"},
            "refs": ["/projects/a.md", "/questions/q#check"],
            "decides": "/questions/q",
            "urls": ["https://example.com/pull/1"],
            "alternatives": ["Wait.", "Drop it."],
            "review": "wanted",
        })
    );
    assert_eq!(board.checked(path), codes(&[(path, None)]));
}

/// A pull request shows the decision and its reason as plain lines, with
/// no JSON quoting.
#[test]
fn decide_writes_a_markdown_file_whose_decision_and_why_are_literal_blocks() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [
        "--decision",
        "Ship it.\nThen tell the team.",
        "--why",
        "It is ready.",
        "--person",
        "pat",
        "--refs",
        "/projects/a",
    ];
    let path = board.call("plans.decide", &flags)["path"].clone();
    let text = board.read(&path.as_str().unwrap()[1..]);
    let head = "---\n$type: \"plans/decision/v1\"\ndecision: |-\n  Ship it.\n  Then tell the team.\nwhy: |-\n  It is ready.\nby: ";
    assert!(text.starts_with(head), "{text}");
    assert!(text.ends_with("\n---\n"), "{text}");
    for quoted in ["decision: \"", "why: \""] {
        assert!(!text.contains(quoted), "{text}");
    }
}

#[test]
fn a_repeat_of_the_same_call_writes_a_second_decision() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [&DECIDING[..], &["--person", "pat", "--refs", "/projects/a"]].concat();
    let first = board.call("plans.decide", &flags);
    let second = board.call("plans.decide", &flags);
    assert_ne!(first["path"], second["path"]);
    assert_eq!(board.checked("/decisions/").len(), 2);
}

#[test]
fn decide_reads_its_input_on_stdin_and_refuses_one_with_no_session_person_or_agent() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let mut input = json!({"decision": "Ship it.", "why": "It is ready.",
        "refs": ["/projects/a"], "program": "codex"});
    let refused = board.run_with(&["--json", "plans", "decide"], &input.to_string());
    let refusal = json(&refused);
    assert_eq!(refusal["code"], "plans::decide::no_author", "{refusal}");
    assert!(
        (refusal["recovery"].to_string()).contains("--program claude-code --agent"),
        "{refusal}"
    );
    assert!(!board.board.workdir().join("decisions").exists());
    input["person"] = json!("pat");
    let written = board.run_with(&["--json", "plans", "decide"], &input.to_string());
    assert_eq!(written.code, 0, "{}", text(&written.stdout));
}

/// A program alone names no author, so the call is refused when the
/// environment names no session either.
#[test]
fn decide_refuses_a_call_that_gives_only_a_program_and_no_session_in_the_environment() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [
        &DECIDING[..],
        &["--refs", "/projects/a", "--program", "codex"],
    ]
    .concat();
    let refused = board.refusal("plans.decide", &flags);
    assert_eq!(refused["code"], "plans::decide::no_author", "{refused}");
    assert!(!board.board.workdir().join("decisions").exists());
}

/// The decision of `--person` run in a session names both the session
/// that recorded it and the person who made it.
#[test]
fn decide_names_the_environment_session_beside_a_person_who_decided() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [&DECIDING[..], &["--refs", "/projects/a", "--person", "pat"]].concat();
    let arguments = [&["--json", "call", "plans.decide"][..], &flags].concat();
    let session = [("BOARD_SESSION", "local_5e55")];
    let written = board.run_inheriting(&arguments, "", &session);
    assert_eq!(written.code, 0, "{}", text(&written.stdout));
    let output = json(&written)["data"]["output"].clone();
    assert_eq!(
        stored(&board, output["path"].as_str().unwrap())["by"],
        json!({"session": "local_5e55", "person": "pat"})
    );
    let alone = board.call("plans.decide", &flags);
    assert_eq!(
        stored(&board, alone["path"].as_str().unwrap())["by"],
        json!({"person": "pat"})
    );
}

#[test]
fn decide_keeps_a_given_session_over_the_environments() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [
        &DECIDING[..],
        &[
            "--refs",
            "/projects/a",
            "--session",
            "local_0a1b",
            "--person",
            "pat",
        ],
    ]
    .concat();
    let arguments = [&["--json", "call", "plans.decide"][..], &flags].concat();
    let written = board.run_inheriting(&arguments, "", &[("BOARD_SESSION", "local_5e55")]);
    assert_eq!(written.code, 0, "{}", text(&written.stdout));
    let output = json(&written)["data"]["output"].clone();
    assert_eq!(
        stored(&board, output["path"].as_str().unwrap())["by"],
        json!({"session": "local_0a1b", "person": "pat"})
    );
}

#[test]
fn decide_names_an_agent_by_program_and_name_and_the_session_the_environment_names() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let flags = [
        &DECIDING[..],
        &["--refs", "/projects/a", "--program", "codex"],
    ]
    .concat();
    let named = [&flags[..], &["--agent", "release checker"]].concat();
    let decided = board.call("plans.decide", &named);
    assert_eq!(
        stored(&board, decided["path"].as_str().unwrap())["by"],
        json!({"program": "codex", "agent": "release checker"})
    );
    let session = [("BOARD_SESSION", "local_5e55")];
    for (given, by) in [
        (&flags, json!({"session": "local_5e55", "program": "codex"})),
        (
            &named,
            json!({"session": "local_5e55", "program": "codex", "agent": "release checker"}),
        ),
    ] {
        let arguments = [&["--json", "call", "plans.decide"][..], given].concat();
        let written = board.run_inheriting(&arguments, "", &session);
        assert_eq!(written.code, 0, "{}", text(&written.stdout));
        let output = json(&written)["data"]["output"].clone();
        assert_eq!(stored(&board, output["path"].as_str().unwrap())["by"], by);
    }
}

#[test]
fn decide_refuses_a_ref_that_names_nothing_or_no_ref_and_records_the_twin_whose_ref_resolves() {
    let board = board();
    board.write("projects/a.md", "# A\n");
    let with = |refs: &[&'static str]| [&DECIDING[..], &["--person", "pat"], refs].concat();
    let refused = board.refusal("plans.decide", &with(&["--refs", "/projects/gone"]));
    assert_eq!(refused["code"], "plans::board::refused", "{refused}");
    assert_eq!(refused["fields"]["code"], "board::path::not_found");
    let refused = board.refusal("plans.decide", &with(&[]));
    assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
    assert!(!board.board.workdir().join("decisions").exists());
    board.call("plans.decide", &with(&["--refs", "/projects/a"]));
}

/// `/lib` mounts a second board, which enables `plugins` and mounts a
/// repository at its own `/repos/r`. `/repos/r` here is an alias of that
/// mount, and `/repos/own` mounts the repository itself. Gives the second
/// board and the repository, which the mounts read.
fn two_boards(board: &Fixture, plugins: &[&str]) -> (Scenario, Scenario) {
    let (code, commit) = repository(&[], &[("docs/a.md", "# A\n".to_owned())]);
    let mounted = mount_of(&code.path(), commit);
    let (library, held) = repository(
        plugins,
        &[
            ("repos/r.json", mounted),
            ("projects/p.md", "# P\n".to_owned()),
        ],
    );
    mount(board, "lib.json", &library, held);
    mount(board, "repos/own.json", &code, commit);
    let alias = json!({"$type": "board/mount/v1", "path": "/lib/repos/r"});
    board.write("repos/r.json", &alias.to_string());
    (library, code)
}

/// The hint's command names the ref as the other board spells it, with its
/// fragment. Each refused ref is recorded when `/` comes first.
#[test]
fn decide_refuses_a_context_another_board_mounts_and_records_the_twin_that_names_it_second() {
    let board = board();
    let (library, _code) = two_boards(&board, &["plans"]);
    let root = library.workdir().canonicalize().unwrap();
    let root = root.to_str().unwrap();
    let with = |refs: &[&'static str]| [&DECIDING[..], &["--person", "pat"], refs].concat();
    let cases = [
        ("/repos/r", "/repos/r"),
        ("/lib/repos/r", "/repos/r"),
        ("/repos/r/docs/a.md#b", "/repos/r/docs/a.md#b"),
        ("/lib/projects/p", "/projects/p.md"),
        ("/lib", "/"),
    ];
    for (context, there) in cases {
        let refused = board.refusal("plans.decide", &with(&["--refs", context]));
        assert_eq!(refused["code"], "plans::decide::other_board", "{refused}");
        let message = refused["message"].as_str().unwrap();
        assert!(
            message.contains(&format!("is in the board at {root},")),
            "{refused}"
        );
        let hint = refused["recovery"]["text"].as_str().unwrap();
        let quoted = if there.contains('#') {
            format!("'{there}'")
        } else {
            there.to_owned()
        };
        assert!(
            hint.contains(&format!("`board -C {root} plans decide --refs {quoted}`")),
            "{refused}"
        );
    }
    assert!(!board.board.workdir().join("decisions").exists());
    for (context, _) in cases {
        board.call("plans.decide", &with(&["--refs", "/", "--refs", context]));
    }
    assert_eq!(board.checked("/decisions/").len(), cases.len());
}

/// Only the context is translated, so the command holds no other path and
/// the hint says how to give each one.
#[test]
fn the_hint_of_a_context_in_another_board_gives_no_other_path_in_its_command() {
    let board = board();
    let (library, _code) = two_boards(&board, &["plans"]);
    board.write("projects/here.md", "# H\n");
    let root = library.workdir().canonicalize().unwrap();
    let flags = [
        &DECIDING[..],
        &["--person", "pat", "--refs", "/repos/r"],
        &["--refs", "/projects/here", "--decides", "/projects/here"],
    ]
    .concat();
    let refused = board.refusal("plans.decide", &flags);
    assert_eq!(
        refused["recovery"]["text"],
        format!(
            "run `board -C {} plans decide --refs /repos/r` and add the flags that hold no path \
             as given; give each other path, in --refs or --decides, as that board spells it, or \
             leave it out when that board does not have it; if the decision is this board's own, \
             give a record of this board, or /, as the first --refs",
            root.display()
        ),
        "{refused}"
    );
}

/// A board without the plans plugin cannot record the decision, so its
/// paths are recorded here, as those of a repository this board mounts are.
#[test]
fn decide_records_a_context_in_a_plain_repository_or_in_a_board_without_plans() {
    let board = board();
    let _boards = two_boards(&board, &["tasks"]);
    for context in ["/repos/own", "/repos/own/docs/a.md", "/lib", "/repos/r"] {
        let flags = [&DECIDING[..], &["--person", "pat", "--refs", context]].concat();
        let path = board.call("plans.decide", &flags)["path"].clone();
        assert_eq!(
            stored(&board, path.as_str().unwrap())["refs"],
            json!([context])
        );
    }
}
