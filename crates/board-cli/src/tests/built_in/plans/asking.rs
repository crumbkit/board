//! `plans.ask` files a question from flags alone, unless an open question
//! that shares a ref or a folder asks the same words, or an answered one
//! did.

use super::*;

/// A board that commits each put and holds the projects `a` and `b`.
fn asked_board() -> Fixture {
    let board = projects_board();
    board.committing();
    board
}

/// A board that holds the projects `a` and `b`, not yet committing, so that
/// a test can write more files before its one commit.
fn projects_board() -> Fixture {
    let board = board();
    board
        .write("projects/a.md", "# A\n")
        .write("projects/b.md", "# B\n");
    board
}

/// What `plans.ask` returns for `words` about `about`, asked with `flags`.
fn ask(board: &Fixture, words: &str, about: &str, flags: &[&str]) -> Value {
    let all = [&["--question", words, "--refs", about][..], flags].concat();
    board.call("plans.ask", &all)
}

const SESSION: [&str; 2] = ["--session", "local_0a1b"];

/// The record stored at the logical path `path`.
fn stored(board: &Fixture, path: &str) -> Value {
    serde_json::from_str(&board.read(&format!("{}.json", &path[1..]))).unwrap()
}

/// `output`'s `path`.
fn path(output: &Value) -> &str {
    output["path"].as_str().unwrap()
}

#[test]
fn ask_files_a_question_from_its_flags_alone_at_the_boards_own_questions() {
    let board = asked_board();
    board
        .write("notes/why.md", "Background.\n")
        .write("tasks/t.md", "# T\n");
    let output = ask(
        &board,
        "Ship it?",
        "/projects/a",
        &[
            "--refs",
            "/notes/why.md",
            "--option",
            "ship=Ship it, as x=y says.",
            "--option",
            "wait=Wait a week.",
            "--recommendation",
            "ship",
            "--why",
            "It is ready.",
            "--blocks",
            "/tasks/t.md",
            "--blocked_work",
            "The release.",
            "--note",
            "Nobody measured it.",
            "--context_path",
            "/notes/why.md",
            "--agent",
            "orchestrator thread 4",
            "--program",
            "codex",
        ],
    );
    assert_eq!(output["outcome"], "filed", "{output}");
    let at = path(&output);
    assert!(at.starts_with("/questions/"), "{output}");
    assert_eq!(
        output["line"],
        format!("Filed {at}; the owner sees it in /ask.")
    );
    let mut question = stored(&board, at);
    let asked = question.as_object_mut().unwrap().remove("asked").unwrap();
    assert!(board_model::moment(asked.as_str().unwrap()).is_some());
    let minute: String = (asked.as_str().unwrap()[..16].chars())
        .filter(|each| !"-:".contains(*each))
        .collect();
    let id = at.strip_prefix("/questions/").unwrap();
    let suffix = id.strip_prefix(&format!("{minute}Z-")).unwrap();
    assert!(
        suffix.len() == 4 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{id}"
    );
    assert_eq!(
        question,
        json!({
            "$type": "plans/question/v3",
            "question": "Ship it?",
            // A project named by its folder is stored as its file.
            "refs": ["/projects/a.md", "/notes/why.md"],
            "options": [
                {"id": "ship", "text": "Ship it, as x=y says."},
                {"id": "wait", "text": "Wait a week."},
            ],
            "recommendation": "ship",
            "why": "It is ready.",
            "blocks": "/tasks/t.md",
            "blocked_work": "The release.",
            "note": "Nobody measured it.",
            "context_path": "/notes/why.md",
            "by": {"agent": "orchestrator thread 4", "program": "codex"},
            "status": "open",
        })
    );
    assert_eq!(board.checked(at), codes(&[(at, None)]));
    assert!(
        board.message().contains("Board-Plugin: plans@"),
        "{}",
        board.message()
    );
    let (paths, listed) = listed(&board, &[]);
    assert_eq!(paths, [at]);
    let question = &listed["questions"][0];
    assert_eq!(
        (&question["agent"], &question["program"]),
        (&json!("orchestrator thread 4"), &json!("codex"))
    );
    assert_eq!(
        (question.get("session"), question.get("person")),
        (None, None)
    );
}

#[test]
fn ask_names_the_callers_session_when_no_flag_names_an_author_and_is_refused_without_one() {
    let board = asked_board();
    let flags = [
        "--json",
        "call",
        "plans.ask",
        "--question",
        "Ship it?",
        "--refs",
        "/projects/a",
    ];
    let refused = board.run(&flags);
    assert_eq!(refused.code, 1);
    let refusal = json(&refused);
    assert_eq!(refusal["code"], "plans::ask::no_author", "{refusal}");
    for flag in ["--session", "--person", "--program claude-code --agent"] {
        assert!(
            refusal["recovery"].to_string().contains(flag),
            "{flag}: {refusal}"
        );
    }
    assert!(!board.board.workdir().join("questions").exists());
    let session = [("CLAUDE_CODE_HOST_SESSION_ID", "local_9ba41ad4")];
    let filed = board.run_inheriting(&flags, "", &session);
    assert_eq!(filed.code, 0, "{}", text(&filed.stdout));
    let output = json(&filed)["data"]["output"].clone();
    assert_eq!(
        stored(&board, path(&output))["by"],
        json!({"session": "local_9ba41ad4"})
    );
    // A flag that names the author is kept alone.
    let flags = [&flags[..], &["--person", "ana", "--question", "Now?"][..]].concat();
    let flags: Vec<&str> = (flags.iter().enumerate())
        .filter(|(at, _)| ![3, 4].contains(at))
        .map(|(_, flag)| *flag)
        .collect();
    let filed = board.run_inheriting(&flags, "", &session);
    assert_eq!(filed.code, 0, "{}", text(&filed.stdout));
    let output = json(&filed)["data"]["output"].clone();
    assert_eq!(
        stored(&board, path(&output))["by"],
        json!({"person": "ana"})
    );
}

/// What `plans.ask` returns for `words` about `about`, asked with `flags`
/// by a Board that inherited `variables`.
fn ask_inheriting(
    board: &Fixture,
    words: &str,
    about: &str,
    flags: &[&str],
    variables: &[(&str, &str)],
) -> Value {
    let all = [
        &[
            "--json",
            "call",
            "plans.ask",
            "--question",
            words,
            "--refs",
            about,
        ][..],
        flags,
    ]
    .concat();
    let ran = board.run_inheriting(&all, "", variables);
    assert_eq!(ran.code, 0, "{flags:?}: {}", text(&ran.stdout));
    json(&ran)["data"]["output"].clone()
}

#[test]
fn ask_adds_the_environments_session_unless_the_flags_name_a_session_or_a_person() {
    let board = asked_board();
    let session = [("CLAUDE_CODE_HOST_SESSION_ID", "local_9ba41ad4")];
    let agent = ["--program", "codex", "--agent", "orchestrator"];
    let person_and_program = ["--person", "ana", "--program", "codex"];
    for (words, flags, by) in [
        (
            "Ship it?",
            &agent[..],
            json!({"program": "codex", "agent": "orchestrator", "session": "local_9ba41ad4"}),
        ),
        (
            "Wait?",
            &["--agent", "lead"],
            json!({"agent": "lead", "session": "local_9ba41ad4"}),
        ),
        ("Now?", &["--person", "ana"], json!({"person": "ana"})),
        (
            "Later?",
            &person_and_program,
            json!({"person": "ana", "program": "codex"}),
        ),
        (
            "Soon?",
            &["--session", "local_0a1b"],
            json!({"session": "local_0a1b"}),
        ),
    ] {
        let filed = ask_inheriting(&board, words, "/projects/a", flags, &session);
        assert_eq!(stored(&board, path(&filed))["by"], by, "{flags:?}");
    }
    // With no session in the environment, the flags alone are the author.
    let filed = ask(&board, "Never?", "/projects/a", &agent);
    assert_eq!(
        stored(&board, path(&filed))["by"],
        json!({"program": "codex", "agent": "orchestrator"})
    );
}

#[test]
fn an_asker_who_joins_with_a_program_and_agent_joins_with_the_environments_session_too() {
    let board = asked_board();
    let first = ask(&board, "Ship it?", "/projects/a", &SESSION);
    let session = [("CLAUDE_CODE_HOST_SESSION_ID", "local_9ba41ad4")];
    let flags = ["--program", "codex", "--agent", "orchestrator"];
    let again = ask_inheriting(&board, "Ship it?", "/projects/a", &flags, &session);
    assert_eq!(
        (&again["outcome"], &again["path"]),
        (&json!("merged"), &first["path"])
    );
    assert_eq!(
        stored(&board, path(&first))["also_by"],
        json!([{"program": "codex", "agent": "orchestrator", "session": "local_9ba41ad4"}])
    );
    let (paths, _) = listed(&board, &["--by", "local_9ba41ad4"]);
    assert_eq!(paths, [path(&first)]);
}

/// Claude Code outside the desktop app names its session only in
/// `CLAUDE_CODE_SESSION_ID`, a bare id that Board reads as `local_<id>`,
/// after `BOARD_SESSION` and `CLAUDE_CODE_HOST_SESSION_ID`.
#[test]
fn claude_codes_bare_session_id_names_the_session_after_the_two_variables_board_reads_first() {
    let board = asked_board();
    let id = "8b147cfd-bf07-4038-8bba-6f927c21c609";
    for (words, variables, session) in [
        (
            "One?",
            &[("CLAUDE_CODE_SESSION_ID", id)][..],
            format!("local_{id}"),
        ),
        (
            "Two?",
            &[
                ("CLAUDE_CODE_SESSION_ID", id),
                ("CLAUDE_CODE_HOST_SESSION_ID", "local_aa11"),
            ],
            "local_aa11".to_owned(),
        ),
        (
            "Three?",
            &[
                ("CLAUDE_CODE_SESSION_ID", id),
                ("BOARD_SESSION", "local_bb22"),
            ],
            "local_bb22".to_owned(),
        ),
        (
            "Four?",
            &[
                ("CLAUDE_CODE_SESSION_ID", id),
                ("CLAUDE_CODE_HOST_SESSION_ID", "not a session"),
            ],
            format!("local_{id}"),
        ),
    ] {
        let filed = ask_inheriting(&board, words, "/projects/a", &[], variables);
        assert_eq!(
            stored(&board, path(&filed))["by"],
            json!({"session": session}),
            "{variables:?}"
        );
    }
    let head = board.head();
    for malformed in ["", "8B147CFD", "local_8b147cfd", "8b147cfd 0001", "../8b14"] {
        let all = [
            "--json",
            "call",
            "plans.ask",
            "--question",
            "Five?",
            "--refs",
            "/projects/a",
        ];
        let ran = board.run_inheriting(&all, "", &[("CLAUDE_CODE_SESSION_ID", malformed)]);
        assert_eq!(ran.code, 1, "{malformed:?}");
        assert_eq!(json(&ran)["code"], "plans::ask::no_author", "{malformed:?}");
    }
    assert_eq!(board.head(), head, "nothing was written");
}

#[test]
fn ask_refuses_a_ref_that_names_nothing_or_no_ref_and_files_the_twin_whose_ref_resolves() {
    let board = asked_board();
    let head = board.head();
    let flags = |refs: &[&'static str]| -> Vec<&str> {
        let refs = refs.iter().flat_map(|path| ["--refs", path]);
        (["--question", "Ship it?"].into_iter().chain(SESSION))
            .chain(refs)
            .collect()
    };
    let refused = board.refusal("plans.ask", &flags(&["/projects/a", "/projects/gone"]));
    assert_eq!(refused["code"], "plans::board::refused", "{refused}");
    assert_eq!(refused["fields"]["code"], "board::path::not_found");
    assert!(refused.to_string().contains("/projects/gone"), "{refused}");
    for none in [&[][..], &["none"]] {
        let refused = board.refusal("plans.ask", &flags(none));
        assert_eq!(refused["code"], "board::plugin::bad_input", "{refused}");
        assert!(refused.to_string().contains("refs"), "{refused}");
    }
    assert_eq!(board.head(), head, "nothing was written");
    let filed = board.call("plans.ask", &flags(&["/projects/a", "/projects/b"]));
    assert_eq!(filed["outcome"], "filed");
}

/// A ref may name a file that is no record, a folder, a mount or something
/// in one. A path beside each that holds nothing is refused.
#[test]
fn ask_takes_a_ref_to_a_file_a_folder_or_a_mount_and_refuses_a_path_that_holds_nothing() {
    let board = asked_board();
    let (library, commit) = repository(&[], &[("docs/a.md", "# A\n".to_owned())]);
    mount(&board, "repos/lib.json", &library, commit);
    board.write("projects/c/notes.txt", "Notes.\n");
    board.committing();
    for (held, gone) in [
        ("/projects/c/notes.txt", "/projects/c/gone.txt"),
        ("/projects/c", "/projects/d"),
        ("/repos/lib", "/repos/gone"),
        ("/repos/lib/docs", "/repos/lib/gone"),
        ("/repos/lib/docs/a.md", "/repos/lib/docs/gone.md"),
    ] {
        let filed = ask(&board, &format!("Keep {held}?"), held, &SESSION);
        assert_eq!(stored(&board, path(&filed))["refs"], json!([held]));
        let flags = ["--question", "Keep it?", "--refs", gone];
        let refused = board.refusal("plans.ask", &[&flags[..], &SESSION].concat());
        assert_eq!(
            refused["fields"]["code"], "board::path::not_found",
            "{refused}"
        );
    }
}

#[test]
fn ask_refuses_an_option_that_is_not_an_id_and_text_or_repeats_an_id_and_files_its_twin() {
    let board = asked_board();
    for bad in [
        &["ship"][..],
        &["=Ship it."],
        &["ship="],
        &["ship= "],
        &["ship=Ship it.", "ship=Wait."],
    ] {
        let mut flags = vec!["--question", "Ship it?", "--refs", "/projects/a"];
        flags.extend(SESSION);
        flags.extend(bad.iter().flat_map(|option| ["--option", option]));
        let refused = board.refusal("plans.ask", &flags);
        assert_eq!(
            refused["code"], "plans::ask::bad_option",
            "{bad:?}: {refused}"
        );
        assert!(
            refused["recovery"].to_string().contains("--option"),
            "{refused}"
        );
    }
    assert!(!board.board.workdir().join("questions").exists());
    let flags = [&SESSION[..], &["--option", "ship=Ship it."]].concat();
    let filed = ask(&board, "Ship it?", "/projects/a", &flags);
    assert_eq!(filed["outcome"], "filed");
}

/// The waiting line counts a question as blocking only through `blocks`, so
/// one that says in `blocked_work` what waits on it must name that work.
#[test]
fn ask_refuses_blocked_work_without_blocks_and_files_an_empty_blocked_work_alone() {
    let board = asked_board();
    let flags = [
        &["--question", "Ship it?", "--refs", "/projects/a"][..],
        &SESSION,
        &["--blocked_work", "The release."],
    ]
    .concat();
    let refused = board.refusal("plans.ask", &flags);
    assert_eq!(refused["code"], "plans::ask::no_blocks", "{refused}");
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("--blocks"), "{refused}");
    assert!(!board.board.workdir().join("questions").exists());
    let flags = [&SESSION[..], &["--blocked_work", ""]].concat();
    let filed = ask(&board, "Ship it?", "/projects/a", &flags);
    assert_eq!(filed["outcome"], "filed", "{filed}");
}

/// JSON on stdin takes the same names as the flags, and the form `ask`
/// took before, a `project` beside a question object, is refused.
#[test]
fn ask_reads_the_same_fields_on_stdin_and_refuses_a_project_with_a_question_object() {
    let board = asked_board();
    let before =
        json!({"project": "a", "question": {"question": "Ship it?", "by": {"person": "ana"}}});
    let refused = board.run_with(&["--json", "call", "plans.ask"], &before.to_string());
    assert_eq!(json(&refused)["code"], "board::plugin::bad_input");
    let now = json!({"question": "Ship it?", "refs": ["/projects/a"], "person": "ana",
        "option": ["ship=Ship it."]});
    let filed = board.run_with(&["--json", "call", "plans.ask"], &now.to_string());
    assert_eq!(filed.code, 0, "{}", text(&filed.stdout));
    assert_eq!(json(&filed)["data"]["output"]["outcome"], "filed");
}

/// `/` is the board itself, which a question stored elsewhere does not
/// concern, and a `#` names a part of a record and keeps its spelling.
#[test]
fn ask_takes_the_board_itself_and_a_part_of_a_record_as_refs() {
    let board = asked_board();
    board.write("projects/a/questions/q.json", &open(&json!({})));
    let whole = ask(&board, "Which way?", "/", &SESSION);
    assert_eq!(whole["outcome"], "filed", "{whole}");
    assert_eq!(stored(&board, path(&whole))["refs"], json!(["/"]));
    let part = ask(&board, "Keep this part?", "/projects/a#a", &SESSION);
    assert_eq!(
        stored(&board, path(&part))["refs"],
        json!(["/projects/a.md#a"])
    );
    let again = ask(&board, "Which way?", "/", &["--session", "local_0c2d"]);
    assert_eq!(
        (&again["outcome"], &again["path"]),
        (&json!("merged"), &whole["path"])
    );
}

/// A repeat that shares a ref joins the open question, whatever its case
/// and punctuation, and the same words about something else are a new
/// question.
#[test]
fn a_repeat_about_the_same_ref_is_merged_and_the_same_words_about_another_are_filed() {
    let board = asked_board();
    let first = ask(&board, "Ship it, now?", "/projects/a", &SESSION);
    let again = ask(
        &board,
        "ship IT now",
        "/projects/a.md",
        &["--session", "local_0c2d"],
    );
    assert_eq!(
        (&again["outcome"], &again["path"]),
        (&json!("merged"), &first["path"]),
        "{again}"
    );
    assert_eq!(
        again["line"],
        format!(
            "{} already asks this, and its answer reaches you too.",
            path(&first)
        )
    );
    assert_eq!(
        stored(&board, path(&first))["also_by"],
        json!([{"session": "local_0c2d"}])
    );
    let (_, output) = listed(&board, &[]);
    assert_eq!(output["questions"][0]["also_asked"], json!(["local_0c2d"]));
    let elsewhere = ask(&board, "Ship it, now?", "/projects/b", &SESSION);
    assert_eq!(elsewhere["outcome"], "filed");
    assert_ne!(elsewhere["path"], first["path"]);
    let other = ask(&board, "Ship it later?", "/projects/a", &SESSION);
    assert_eq!(other["outcome"], "filed");
}

/// A question that two askers asked is listed for what either said it
/// concerns. The refs of the first stay in front, and one both gave is
/// stored once, in any spelling.
#[test]
fn a_merge_keeps_the_refs_of_both_askers_and_one_that_adds_none_leaves_them_as_they_were() {
    let board = asked_board();
    board.write("projects/c.md", "# C\n");
    let first = ask(
        &board,
        "Ship it?",
        "/projects/a",
        &[&SESSION[..], &["--refs", "/projects/c"]].concat(),
    );
    let question = path(&first);
    let at = |context: &str| listed(&board, &["--context", context]).0;
    assert_eq!(at("/projects/b"), [""; 0]);

    let none = ask(
        &board,
        "Ship it?",
        "/projects/c.md",
        &["--session", "local_0c2d"],
    );
    assert_eq!(none["outcome"], "merged", "{none}");
    assert_eq!(
        stored(&board, question)["refs"],
        json!(["/projects/a.md", "/projects/c.md"])
    );

    let refs = ["--refs", "/projects/a", "--refs", "/projects/a#part"];
    let more = ask(
        &board,
        "Ship it?",
        "/projects/b",
        &[&["--session", "local_0e3f"][..], &refs].concat(),
    );
    assert_eq!(
        (&more["outcome"], &more["path"]),
        (&json!("merged"), &first["path"]),
        "{more}"
    );
    let record = stored(&board, question);
    assert_eq!(
        record["refs"],
        json!([
            "/projects/a.md",
            "/projects/c.md",
            "/projects/b.md",
            "/projects/a.md#part"
        ])
    );
    assert_eq!(
        record["also_by"],
        json!([{"session": "local_0c2d"}, {"session": "local_0e3f"}])
    );
    assert_eq!(board.checked(question), codes(&[(question, None)]));
    for context in ["/projects/a", "/projects/b", "/projects/c"] {
        assert_eq!(at(context), [question], "{context}");
    }
}

/// How the other question of [`beside_another`] names project `b`: by a ref
/// in either spelling, to the whole of it or a part, or by its folder.
const NAMING_B: [(&str, &str); 4] = [
    ("/questions/other", "/projects/b.md"),
    ("/questions/other", "/projects/b"),
    ("/questions/other", "/projects/b.md#part"),
    ("/projects/b/questions/other", ""),
];

/// A board with `/questions/q`, open about project `a`, and the same words
/// at `other` in `status`, whose refs name `named` when it is not empty.
fn beside_another(other: &str, named: &str, status: &str) -> Fixture {
    let board = projects_board();
    let mut fields = json!({"$type": "plans/question/v2"});
    if !named.is_empty() {
        fields["refs"] = json!([named]);
    }
    let other = format!("{}.json", &other[1..]);
    board
        .write("questions/q.json", &context::about(&["/projects/a.md"]))
        .write(&other, &question(status, "2026-10-02T09:00:00Z", &fields));
    board.committing();
    board
}

/// Another session asks the words of `/questions/q` about project `a` and
/// `more`, and joins it.
fn join(board: &Fixture, more: &str) {
    let flags = ["--refs", more, "--session", "local_0c2d"];
    let joined = ask(board, "Which way?", "/projects/a", &flags);
    assert_eq!(
        (&joined["outcome"], &joined["path"]),
        (&json!("merged"), &json!("/questions/q")),
        "{joined}"
    );
    let also = &stored(board, "/questions/q")["also_by"];
    assert_eq!(*also, json!([{"session": "local_0c2d"}]));
}

/// Asserts that a sweep withdraws nothing, and that `/questions/q` alone
/// still waits, about project `a`.
fn assert_kept(board: &Fixture) {
    let swept = board.call("plans.sweep", &["--apply", "true"]);
    assert_eq!(swept["total"], 0, "{swept}");
    let record = stored(board, "/questions/q");
    assert_eq!(
        (&record["status"], &record["refs"]),
        (&json!("open"), &json!(["/projects/a.md"]))
    );
    for flags in [&[][..], &["--context", "/projects/a"]] {
        assert_eq!(listed(board, flags).0, ["/questions/q"]);
        assert_eq!(board.call("plans.waiting", flags)["total"], 1);
    }
}

/// The answer about `b` is none about `a`. The open question takes no ref to
/// `b`, which another in the same words names as one entry of [`NAMING_B`]
/// does. Each entry has a test of its own, so that each stays well below
/// the 45 seconds the slow lane allows a test, and each test takes the
/// array apart, so that a new entry does not compile until every test names
/// it. The other question is `status`, open or withdrawn, and each status has
/// a test of its own too.
fn assert_kept_beside_an_answered((other, named): (&str, &str), status: &str) {
    for more in ["/projects/b", "/projects/b#part"] {
        let board = beside_another(other, named, status);
        let to = other.replace("/questions/", "/answers/");
        board.write(&format!("{}.json", &to[1..]), &answer(other, &json!({})));
        join(&board, more);
        assert_kept(&board);
    }
}

#[test]
fn a_question_joined_about_what_an_answered_open_one_names_by_its_file_stays_open_through_a_sweep()
{
    let [case, _, _, _] = NAMING_B;
    assert_kept_beside_an_answered(case, "open");
}

#[test]
fn a_question_joined_about_what_an_answered_withdrawn_one_names_by_its_file_stays_open_through_a_sweep()
 {
    let [case, _, _, _] = NAMING_B;
    assert_kept_beside_an_answered(case, "withdrawn");
}

#[test]
fn a_question_joined_about_what_an_answered_open_one_names_by_its_path_stays_open_through_a_sweep()
{
    let [_, case, _, _] = NAMING_B;
    assert_kept_beside_an_answered(case, "open");
}

#[test]
fn a_question_joined_about_what_an_answered_withdrawn_one_names_by_its_path_stays_open_through_a_sweep()
 {
    let [_, case, _, _] = NAMING_B;
    assert_kept_beside_an_answered(case, "withdrawn");
}

#[test]
fn a_question_joined_about_what_an_answered_open_one_names_by_a_part_stays_open_through_a_sweep() {
    let [_, _, case, _] = NAMING_B;
    assert_kept_beside_an_answered(case, "open");
}

#[test]
fn a_question_joined_about_what_an_answered_withdrawn_one_names_by_a_part_stays_open_through_a_sweep()
 {
    let [_, _, case, _] = NAMING_B;
    assert_kept_beside_an_answered(case, "withdrawn");
}

#[test]
fn a_question_joined_about_what_an_answered_open_one_names_by_its_folder_stays_open_through_a_sweep()
 {
    let [_, _, _, case] = NAMING_B;
    assert_kept_beside_an_answered(case, "open");
}

#[test]
fn a_question_joined_about_what_an_answered_withdrawn_one_names_by_its_folder_stays_open_through_a_sweep()
 {
    let [_, _, _, case] = NAMING_B;
    assert_kept_beside_an_answered(case, "withdrawn");
}

/// The other question, open beside `/questions/q` and naming `b` as one entry
/// of [`NAMING_B`] does, is answered after another session joined
/// `/questions/q`. Each entry has a test of its own.
fn assert_kept_once_another_open_is_answered((other, named): (&str, &str)) {
    let board = beside_another(other, named, "open");
    join(&board, "/projects/b");
    assert_eq!(listed(&board, &[]).0.len(), 2);
    let flags = ["--path", other, "--option", "none", "--words", "Left."];
    board.call("plans.answer", &flags);
    assert_kept(&board);
}

#[test]
fn a_question_joined_about_what_another_open_one_names_by_its_file_stays_open_once_that_one_is_answered()
 {
    let [case, _, _, _] = NAMING_B;
    assert_kept_once_another_open_is_answered(case);
}

#[test]
fn a_question_joined_about_what_another_open_one_names_by_its_path_stays_open_once_that_one_is_answered()
 {
    let [_, case, _, _] = NAMING_B;
    assert_kept_once_another_open_is_answered(case);
}

#[test]
fn a_question_joined_about_what_another_open_one_names_by_a_part_stays_open_once_that_one_is_answered()
 {
    let [_, _, case, _] = NAMING_B;
    assert_kept_once_another_open_is_answered(case);
}

#[test]
fn a_question_joined_about_what_another_open_one_names_by_its_folder_stays_open_once_that_one_is_answered()
 {
    let [_, _, _, case] = NAMING_B;
    assert_kept_once_another_open_is_answered(case);
}

/// `board sync` can bring the answer to a question that this copy of the
/// board withdrew, after another was joined about the same thing. Each entry
/// of [`NAMING_B`] has a test of its own.
fn assert_kept_when_a_withdrawn_ones_answer_comes_late((other, named): (&str, &str)) {
    let board = beside_another(other, named, "open");
    let flags = ["--path", other, "--reason", "Not needed."];
    board.call("plans.withdraw", &flags);
    join(&board, "/projects/b");
    let to = other.replace("/questions/", "/answers/");
    board.write(&format!("{}.json", &to[1..]), &answer(other, &json!({})));
    board.committing();
    assert_kept(&board);
}

#[test]
fn a_question_joined_about_what_a_withdrawn_one_names_by_its_file_stays_open_when_that_ones_answer_comes_late()
 {
    let [case, _, _, _] = NAMING_B;
    assert_kept_when_a_withdrawn_ones_answer_comes_late(case);
}

#[test]
fn a_question_joined_about_what_a_withdrawn_one_names_by_its_path_stays_open_when_that_ones_answer_comes_late()
 {
    let [_, case, _, _] = NAMING_B;
    assert_kept_when_a_withdrawn_ones_answer_comes_late(case);
}

#[test]
fn a_question_joined_about_what_a_withdrawn_one_names_by_a_part_stays_open_when_that_ones_answer_comes_late()
 {
    let [_, _, case, _] = NAMING_B;
    assert_kept_when_a_withdrawn_ones_answer_comes_late(case);
}

#[test]
fn a_question_joined_about_what_a_withdrawn_one_names_by_its_folder_stays_open_when_that_ones_answer_comes_late()
 {
    let [_, _, _, case] = NAMING_B;
    assert_kept_when_a_withdrawn_ones_answer_comes_late(case);
}

/// The twin: the other question about `b` asks other words, whatever its
/// status.
#[test]
fn a_question_joined_about_what_no_other_in_the_same_words_names_gains_the_ref() {
    for status in ["open", "withdrawn"] {
        let board = beside_another("/questions/other", "/projects/b.md", status);
        let mut other = stored(&board, "/questions/other");
        other["question"] = json!("Another?");
        board.write("questions/other.json", &other.to_string());
        join(&board, "/projects/b");
        assert_eq!(
            stored(&board, "/questions/q")["refs"],
            json!(["/projects/a.md", "/projects/b.md"])
        );
        board.write(
            "answers/other.json",
            &answer("/questions/other", &json!({})),
        );
        let swept = board.call("plans.sweep", &["--apply", "true"]);
        assert_eq!(swept["total"], 0, "{swept}");
        for context in ["/projects/a", "/projects/b"] {
            assert_eq!(
                listed(&board, &["--context", context]).0,
                ["/questions/q"],
                "{context} {status}"
            );
        }
    }
}

/// A question about `a` and `b` that an agent files while the one in the
/// same words about `b` is withdrawn stays open when that one's answer comes
/// late. So does one about `a` that another agent joined about `b`, whether
/// the late answer about `a` comes before or after the second agent. An
/// answer about the other project then ends each of them.
#[test]
fn a_late_answer_about_one_project_leaves_a_question_about_two_open_until_the_other_is_answered() {
    let two = ["--refs", "/projects/b", "--session", "local_0c2d"];
    let ask_about_both = |board: &Fixture| ask(board, "Which way?", "/projects/a", &two);
    let late = |board: &Fixture| {
        board.write("answers/w.json", &answer("/questions/w", &json!({})));
        board.committing();
    };
    for (named, joined, late_first) in [("b", false, false), ("a", true, true), ("a", true, false)]
    {
        let board = asked_board();
        let record = format!("/projects/{named}.md");
        board.write("questions/w.json", &context::about(&[&record]));
        board.committing();
        let reason = ["--path", "/questions/w", "--reason", "Not needed."];
        board.call("plans.withdraw", &reason);
        let question = if joined {
            let first = ask(&board, "Which way?", "/projects/a", &SESSION);
            assert_eq!(first["outcome"], "filed", "{first}");
            if late_first {
                late(&board);
            }
            let second = ask_about_both(&board);
            assert_eq!(second["outcome"], "merged", "{second}");
            assert_eq!(second["path"], first["path"]);
            second
        } else {
            let filed = ask_about_both(&board);
            assert_eq!(filed["outcome"], "filed", "{filed}");
            filed
        };
        if !late_first {
            late(&board);
        }
        let question = path(&question);
        let both = json!(["/projects/a.md", "/projects/b.md"]);
        assert_eq!(stored(&board, question)["refs"], both);
        let swept = board.call("plans.sweep", &["--apply", "true"]);
        assert_eq!(swept["total"], 0, "{named} {late_first}: {swept}");
        assert_eq!(listed(&board, &[]).0, [question]);

        let other = if named == "a" { "b" } else { "a" };
        let record = format!("/projects/{other}.md");
        board
            .write("questions/v.json", &context::about(&[&record]))
            .write("answers/v.json", &answer("/questions/v", &json!({})));
        board.committing();
        let swept = board.call("plans.sweep", &["--apply", "true"]);
        assert_eq!(swept["total"], 1, "{swept}");
        assert_eq!(stored(&board, question)["status"], "withdrawn");
    }
}

/// An asker that already asked joins no second time, and a ref it adds is
/// kept as another asker's is.
#[test]
fn an_asker_that_asks_again_with_another_ref_adds_it_and_its_twin_with_the_same_refs_writes_nothing()
 {
    let board = asked_board();
    let first = ask(&board, "Ship it?", "/projects/a", &SESSION);
    let head = board.head();
    ask(&board, "Ship it?", "/projects/a", &SESSION);
    assert_eq!(board.head(), head);
    let refs = [&SESSION[..], &["--refs", "/projects/b"]].concat();
    let again = ask(&board, "Ship it?", "/projects/a", &refs);
    assert_eq!(again["path"], first["path"]);
    let record = stored(&board, path(&first));
    assert_eq!(record["refs"], json!(["/projects/a.md", "/projects/b.md"]));
    assert_eq!(record.get("also_by"), None);
}

/// A question stored under a project's folder may hold no refs, or be a
/// `plans/question/v1`, which has no such field and becomes a v2. One that
/// names the project by its folder holds it already.
#[test]
fn a_merge_into_a_question_of_a_projects_folder_stores_the_askers_refs_beside_its_own() {
    let v2 = "plans/question/v2";
    for (fields, expected) in [
        (json!({}), json!(["/projects/a.md", "/projects/b.md"])),
        (
            json!({"$type": v2}),
            json!(["/projects/a.md", "/projects/b.md"]),
        ),
        (
            json!({"$type": v2, "refs": ["/projects/a"]}),
            json!(["/projects/a", "/projects/b.md"]),
        ),
    ] {
        let board = asked_board();
        board.write("projects/a/questions/q.json", &open(&fields));
        let question = "/projects/a/questions/q";
        let flags = ["--refs", "/projects/b", "--session", "local_0c2d"];
        let again = ask(&board, "Which way?", "/projects/a", &flags);
        assert_eq!(again["path"], question, "{again}");
        let record = stored(&board, question);
        assert_eq!((&record["$type"], &record["refs"]), (&json!(v2), &expected));
        assert_eq!(board.checked(question), codes(&[(question, None)]));
        for context in ["/projects/a", "/projects/b"] {
            assert_eq!(listed(&board, &["--context", context]).0, [question]);
        }
    }
}

/// A question filed under a project's folder before questions held refs is
/// matched by that folder.
#[test]
fn a_repeat_of_a_question_stored_under_the_refs_folder_is_merged_and_its_twin_elsewhere_is_filed() {
    let board = asked_board();
    board.write("projects/a/questions/q.json", &open(&json!({})));
    let again = ask(
        &board,
        "Which way?",
        "/projects/a",
        &["--session", "local_0c2d"],
    );
    assert_eq!(
        (&again["outcome"], &again["path"]),
        (&json!("merged"), &json!("/projects/a/questions/q"))
    );
    let elsewhere = ask(&board, "Which way?", "/projects/b", &SESSION);
    assert_eq!(elsewhere["outcome"], "filed");
}

#[test]
fn the_same_asker_asking_again_changes_nothing_and_another_asker_joins() {
    for (asker, other) in [
        (
            &["--session", "local_0a1b", "--program", "claude-code"][..],
            &["--session", "local_0c2d"][..],
        ),
        (&["--person", "ana"], &["--person", "ben"]),
        (
            &["--agent", "lane 1", "--program", "codex"],
            &["--agent", "lane 2", "--program", "codex"],
        ),
    ] {
        let board = asked_board();
        let first = ask(&board, "Ship it?", "/projects/a", asker);
        let head = board.head();
        let again = ask(&board, "Ship it?", "/projects/a", asker);
        assert_eq!(
            (&again["outcome"], &again["path"]),
            (&json!("merged"), &first["path"])
        );
        assert_eq!(board.head(), head, "{asker:?} wrote nothing more");
        ask(&board, "Ship it?", "/projects/a", other);
        assert_ne!(board.head(), head, "{other:?} joined");
        ask(&board, "Ship it?", "/projects/a", other);
        let also = stored(&board, path(&first))["also_by"].clone();
        assert_eq!(also.as_array().unwrap().len(), 1, "{also}");
    }
}

/// A repeat of two open questions joins the one its asker already asked,
/// and otherwise the one the owner reads first.
#[test]
fn a_repeat_of_two_open_questions_joins_its_askers_own_or_else_the_first() {
    let board = asked_board();
    let at = |day: u8, session: &str| {
        question(
            "open",
            &format!("2026-10-0{day}T09:00:00Z"),
            &json!({"by": {"session": session}}),
        )
    };
    board
        .write("projects/a/questions/late.json", &at(2, "local_0a1b"))
        .write("projects/a/questions/early.json", &at(1, "local_0c2d"));
    let own = ask(&board, "Which way?", "/projects/a", &SESSION);
    assert_eq!(own["path"], "/projects/a/questions/late");
    let third = ask(
        &board,
        "Which way?",
        "/projects/a",
        &["--session", "local_0e3f"],
    );
    assert_eq!(third["path"], "/projects/a/questions/early");
}

#[test]
fn a_question_already_answered_returns_the_answer_and_its_decisions_and_is_not_filed() {
    let board = asked_board();
    let first = ask(
        &board,
        "Ship it?",
        "/projects/a",
        &["--person", "ana", "--option", "ship=Ship it."],
    );
    let question = path(&first);
    let answered = board.call(
        "plans.answer",
        &["--path", question, "--option", "ship", "--words", "Yes."],
    );
    let answer = answered["answer"].as_str().unwrap();
    let decide = |refs: &str, decision: &str| {
        let flags = [
            "--decision",
            decision,
            "--why",
            "The owner said so.",
            "--person",
            "ana",
            "--refs",
            refs,
        ];
        path(&board.call("plans.decide", &flags)).to_owned()
    };
    let mut decisions = [decide(question, "One."), decide(answer, "Two.")];
    decide("/projects/a", "Three, about neither.");
    decisions.sort();
    let head = board.head();
    let again = ask(&board, "Ship it", "/projects/a", &SESSION);
    assert_eq!(
        again,
        json!({
            "outcome": "answered",
            "path": question,
            "answer": {"path": answer, "choice": "ship", "words": "Yes."},
            "decisions": decisions,
            "line": format!("The owner already answered this at {answer}: Yes."),
        })
    );
    assert_eq!(board.head(), head, "nothing was filed");
    let elsewhere = ask(&board, "Ship it", "/projects/b", &SESSION);
    assert_eq!(elsewhere["outcome"], "filed");
}

/// `ask` writes in the caller's own board, so it joins no question of a
/// mounted board, which may be one it cannot write.
#[test]
fn a_question_in_a_mounted_board_is_not_joined_and_its_twin_in_this_board_is() {
    let board = asked_board();
    let (library, commit) = repository(&["plans"], &[("questions/q.json", open(&json!({})))]);
    mount(&board, "lib.json", &library, commit);
    let filed = ask(&board, "Which way?", "/lib", &SESSION);
    assert_eq!(filed["outcome"], "filed", "{filed}");
    let twin = ask(&board, "Which way?", "/lib", &["--session", "local_0c2d"]);
    assert_eq!(
        (&twin["outcome"], &twin["path"]),
        (&json!("merged"), &filed["path"])
    );
}

/// `put --new` names a question's folder from its type, with no `--var`.
#[test]
fn put_new_writes_each_plans_record_in_the_boards_own_folder_and_takes_no_project() {
    let board = board();
    board.write("questions/q.json", &open(&json!({})));
    for (folder, record) in [
        ("/questions/", open(&json!({}))),
        ("/decisions/", decision(&json!({}))),
        ("/answers/", answer("/questions/q", &json!({}))),
    ] {
        let refused = board.run_with(&["put", "--new", "--var", "project=a"], &record);
        assert!(
            text(&refused.stderr).contains("board::put::var_unused"),
            "{folder}: {}",
            text(&refused.stderr)
        );
        let written = board.run_with(&["put", "--new"], &record);
        assert_eq!(written.code, 0, "{}", text(&written.stderr));
        assert!(
            text(&written.stdout).contains(&format!("wrote {folder}")),
            "{folder}: {}",
            text(&written.stdout)
        );
    }
}

/// When the answers `a` and `z` were given, and which of them is the newest:
/// two in UTC, two at other offsets, and two of which one time cannot be read.
const NEWEST: [(&str, &str, &str); 6] = [
    ("2026-10-02T09:00:00Z", "2026-10-03T09:00:00Z", "z"),
    ("2026-10-03T09:00:00Z", "2026-10-02T09:00:00Z", "a"),
    ("2026-10-03T01:00:00+02:00", "2026-10-02T23:30:00Z", "z"),
    ("2026-10-03T01:00:00Z", "2026-10-03T02:30:00+02:00", "a"),
    ("soon", "2026-10-02T09:00:00Z", "z"),
    ("2026-10-02T09:00:00Z", "soon", "a"),
];

#[test]
fn the_newest_of_the_matching_answers_in_utc_is_returned_whichever_path_comes_first() {
    let [z_newer, a_newer, _, _, _, _] = NEWEST;
    assert_newest_returned([z_newer, a_newer]);
}

#[test]
fn the_newest_of_the_matching_answers_at_other_offsets_is_returned_whichever_path_comes_first() {
    let [_, _, z_newer, a_newer, _, _] = NEWEST;
    assert_newest_returned([z_newer, a_newer]);
}

#[test]
fn a_matching_answer_whose_time_cannot_be_read_comes_after_the_other_whichever_path_comes_first() {
    let [_, _, _, _, z_newer, a_newer] = NEWEST;
    assert_newest_returned([z_newer, a_newer]);
}

/// Several answers to the same words, of several questions or of one, give
/// the one answered last, at any offset. One whose time cannot be read comes
/// after the others. `sweep` names the same answer in its reason. Each test
/// above takes two entries of [`NEWEST`], so that each stays well below the
/// 45 seconds the slow lane allows a test, and takes the array apart, so that
/// a new entry does not compile until every test names it.
fn assert_newest_returned(cases: [(&str, &str, &str); 2]) {
    for (a, z, newest) in cases {
        for named in [["a", "z"], ["a", "a"]] {
            let board = asked_board();
            for (id, question, answered) in [("a", named[0], a), ("z", named[1], z)] {
                let question = format!("/projects/a/questions/{question}");
                board
                    .write(&format!("{}.json", &question[1..]), &open(&json!({})))
                    .write(
                        &format!("projects/a/answers/{id}.json"),
                        &answer(&question, &json!({"answered": answered, "words": id})),
                    );
            }
            let found = ask(&board, "Which way?", "/projects/a", &SESSION);
            let path = format!("/projects/a/answers/{newest}");
            assert_eq!(found["answer"]["path"], path, "{a} {z} {named:?}");
            assert_eq!(found["answer"]["words"], newest);

            board.write("projects/a/questions/again.json", &open(&json!({})));
            let swept = board.call("plans.sweep", &[]);
            let reason = swept["withdrawn"][0]["reason"].as_str().unwrap();
            assert!(reason.contains(&path), "{a} {z} {named:?}: {reason}");
        }
    }
}

/// Asks `words` about project `a` or `b`, or both, as `who`.
fn ask_about(board: &Fixture, projects: &[&str], who: &str) -> Value {
    let refs: Vec<_> = (projects.iter())
        .flat_map(|name| ["--refs".to_owned(), format!("/projects/{name}")])
        .collect();
    let mut flags = vec!["--question", "Ship it?", "--session", who];
    flags.extend(refs.iter().map(String::as_str));
    flags.extend(["--option", "ship=Ship it.", "--option", "wait=Wait."]);
    board.call("plans.ask", &flags)
}

/// Answers `question` with `option` and `words`, and gives the answer's path.
fn give(board: &Fixture, question: &str, option: &str, words: &str) -> String {
    let flags = [
        "--path", question, "--option", option, "--words", words, "--person", "ana",
    ];
    let answered = board.call("plans.answer", &flags);
    answered["answer"].as_str().unwrap().to_owned()
}

/// An answer about `b` is none about `a`, so a question about both is filed
/// and stays through a sweep. One about `b` alone gets its answer, also while
/// the question about both is open, and one about both joins that question.
#[test]
fn a_question_about_two_projects_is_filed_when_only_one_was_answered_and_one_about_that_one_is_not()
{
    let board = asked_board();
    let about_b = ask_about(&board, &["b"], "local_01");
    let answer = give(&board, path(&about_b), "ship", "Yes.");
    let alone = ask_about(&board, &["b"], "local_02");
    assert_eq!(alone["answer"]["path"], answer, "{alone}");

    let both = ask_about(&board, &["a", "b"], "local_02");
    assert_eq!(both["outcome"], "filed", "{both}");
    assert_eq!(both.get("answer"), None);
    assert_eq!(
        stored(&board, path(&both))["refs"],
        json!(["/projects/a.md", "/projects/b.md"])
    );
    let swept = board.call("plans.sweep", &["--apply", "true"]);
    assert_eq!(swept["total"], 0, "{swept}");
    assert_eq!(listed(&board, &[]).0, [path(&both)]);

    let head = board.head();
    let alone = ask_about(&board, &["b"], "local_03");
    assert_eq!(
        (&alone["outcome"], &alone["answer"]["path"]),
        (&json!("answered"), &json!(answer)),
        "{alone}"
    );
    assert_eq!(board.head(), head, "nobody joined the open question");
    let again = ask_about(&board, &["a", "b"], "local_03");
    assert_eq!(
        (&again["outcome"], &again["path"]),
        (&json!("merged"), &both["path"]),
        "{again}"
    );
}

#[test]
fn one_answer_about_two_projects_is_returned_for_both_and_for_each() {
    let board = asked_board();
    let both = ask_about(&board, &["a", "b"], "local_01");
    let answer = give(&board, path(&both), "ship", "Yes.");
    for projects in [&["a", "b"][..], &["b", "a"], &["a"], &["b"]] {
        let again = ask_about(&board, projects, "local_02");
        assert_eq!(
            again,
            json!({
                "outcome": "answered",
                "path": both["path"],
                "answer": {"path": answer, "choice": "ship", "words": "Yes."},
                "decisions": [],
                "line": format!("The owner already answered this at {answer}: Yes."),
            })
        );
    }
}

/// Two answers that only together are about everything asked may differ, so
/// `line` gives each with its choice, its words and what it is about, and no
/// `answer` stands for them both.
#[test]
fn two_answers_that_together_are_about_everything_asked_are_each_given_in_the_line() {
    let board = asked_board();
    let mut decisions = vec![];
    for (id, at, choice, words) in [
        ("a", "2026-10-02T09:00:00Z", json!("ship"), "Yes, \"now\"."),
        ("b", "2026-10-03T09:00:00Z", Value::Null, "Not yet."),
    ] {
        let about = json!({"$type": "plans/question/v2", "question": "Ship it?", "refs": [format!("/projects/{id}.md")]});
        let mut given = json!({"answered": at, "words": words});
        if !choice.is_null() {
            given["choice"] = choice;
        }
        board
            .write(&format!("questions/{id}.json"), &open(&about))
            .write(
                &format!("answers/{id}.json"),
                &answer(&format!("/questions/{id}"), &given),
            );
        let refs = format!("/answers/{id}");
        let flags = [
            "--decision",
            id,
            "--why",
            "So.",
            "--person",
            "ana",
            "--refs",
            &refs,
        ];
        decisions.push(path(&board.call("plans.decide", &flags)).to_owned());
    }
    board.committing();
    decisions.sort();
    let head = board.head();
    let again = ask_about(&board, &["a", "b"], "local_02");
    assert_eq!(
        again,
        json!({
            "outcome": "answered",
            "path": "/questions/b",
            "decisions": decisions,
            "line": "The owner already answered this in 2 answers, the newest first, \
                and the newest about a thing counts for it. \
                /answers/b, about /projects/b: \"Not yet.\" \
                /answers/a, about /projects/a, chose ship: \"Yes, \"now\".\"",
        })
    );
    assert_eq!(board.head(), head, "nothing was filed");
}

/// A newer answer about `b` counts for `b`, and the older one about both for
/// `a` alone, so neither stands for both.
#[test]
fn a_newer_answer_about_one_of_two_projects_is_given_beside_the_older_one_about_both() {
    let about = |refs: &[&str]| {
        open(&json!({"$type": "plans/question/v2", "question": "Ship it?", "refs": refs}))
    };
    for (newer, several) in [("/questions/b", true), ("/questions/both", false)] {
        let board = asked_board();
        for (id, refs) in [
            ("b", &["/projects/b.md"][..]),
            ("both", &["/projects/a.md", "/projects/b.md"]),
        ] {
            let question = format!("/questions/{id}");
            let day = if question == newer { 3 } else { 2 };
            let given = json!({"answered": format!("2026-10-0{day}T09:00:00Z"), "words": id});
            board
                .write(&format!("questions/{id}.json"), &about(refs))
                .write(&format!("answers/{id}.json"), &answer(&question, &given));
        }
        let again = ask_about(&board, &["a", "b"], "local_02");
        assert_eq!(again["path"], newer, "{again}");
        if several {
            assert_eq!(again.get("answer"), None);
            assert_eq!(
                again["line"],
                "The owner already answered this in 2 answers, the newest first, \
                 and the newest about a thing counts for it. \
                 /answers/b, about /projects/b: \"b\" \
                 /answers/both, about /projects/a and /projects/b: \"both\""
            );
        } else {
            assert_eq!(again["answer"]["path"], "/answers/both");
        }
    }
}

/// The open question about `a` takes no ref to `b`, which the answered one
/// names, so the asker of both waits on `a` alone. Once that is answered the
/// same call returns both answers.
#[test]
fn an_asker_of_two_projects_joins_the_one_still_open_and_gets_both_answers_once_it_is_answered() {
    let board = asked_board();
    let about_a = ask_about(&board, &["a"], "local_01");
    let about_b = ask_about(&board, &["b"], "local_01");
    let wait = give(&board, path(&about_b), "wait", "Later.");
    let joined = ask_about(&board, &["a", "b"], "local_02");
    assert_eq!(
        (&joined["outcome"], &joined["path"]),
        (&json!("merged"), &about_a["path"]),
        "{joined}"
    );
    assert_eq!(
        joined["line"],
        format!(
            "{} already asks this, but its answer will not be about /projects/b. \
             The owner already answered about /projects/b. \
             {wait}, about /projects/b, chose wait: \"Later.\"",
            path(&about_a)
        )
    );
    let question = stored(&board, path(&about_a));
    assert_eq!(
        (&question["refs"], &question["also_by"]),
        (
            &json!(["/projects/a.md"]),
            &json!([{"session": "local_02"}])
        )
    );
    let ship = give(&board, path(&about_a), "ship", "Yes.");
    let again = ask_about(&board, &["a", "b"], "local_02");
    assert_eq!(again["outcome"], "answered", "{again}");
    let line = again["line"].as_str().unwrap();
    for each in [
        format!("{ship}, about /projects/a, chose ship: \"Yes.\""),
        format!("{wait}, about /projects/b, chose wait: \"Later.\""),
    ] {
        assert!(line.contains(&each), "{each}: {line}");
    }
}

/// What `line` says when the joined question is about everything asked.
fn reaches(question: &str) -> String {
    format!("{question} already asks this, and its answer reaches you too.")
}

/// The twin of the test above: nothing else concerns `b`, so the question
/// about `a` takes the ref and its answer is about both.
#[test]
fn an_asker_of_two_projects_joins_the_one_still_open_for_both_when_no_other_question_names_one() {
    let board = asked_board();
    let about_a = ask_about(&board, &["a"], "local_01");
    let joined = ask_about(&board, &["a", "b"], "local_02");
    assert_eq!(
        joined,
        json!({"outcome": "merged", "path": about_a["path"], "line": reaches(path(&about_a))})
    );
    give(&board, path(&about_a), "ship", "Yes.");
    let again = ask_about(&board, &["a", "b"], "local_02");
    assert_eq!(again["answer"]["words"], "Yes.", "{again}");
}

/// Nobody answered the question about `b`, so `line` says to ask about `b`
/// alone. That joins the question about `b` when it is open, and files one
/// when it was withdrawn. Each status has two tests of its own, one for each
/// half of [`NAMING_B`].
fn assert_told_to_ask_alone(cases: [(&str, &str); 2], status: &str, outcome: &str) {
    for (other, named) in cases {
        let board = beside_another(other, named, status);
        let about = |refs: &[&str]| {
            let flags = [&["--session", "local_0c2d"][..], &refs[1..]].concat();
            ask(&board, "Which way?", refs[0], &flags)
        };
        for _ in 0..2 {
            let joined = about(&["/projects/a", "--refs", "/projects/b"]);
            assert_eq!(
                joined,
                json!({
                    "outcome": "merged",
                    "path": "/questions/q",
                    "line": "/questions/q already asks this, but its answer will not be \
                        about /projects/b. The owner has not answered about /projects/b: \
                        ask the same with only that in --refs.",
                })
            );
        }
        let alone = about(&["/projects/b"]);
        assert_eq!(alone["outcome"], outcome, "{alone}");
        if outcome == "merged" {
            assert_eq!(alone["line"], reaches(other));
        }
        let waiting = listed(&board, &["--context", "/projects/b"]).0;
        assert_eq!(waiting, [path(&alone)]);
    }
}

#[test]
fn an_asker_is_told_to_ask_alone_about_what_the_joined_open_question_leaves_out_when_another_names_it_by_its_file_or_path()
 {
    let [file, path, _, _] = NAMING_B;
    assert_told_to_ask_alone([file, path], "open", "merged");
}

#[test]
fn an_asker_is_told_to_ask_alone_about_what_the_joined_open_question_leaves_out_when_another_names_it_by_a_part_or_its_folder()
 {
    let [_, _, part, folder] = NAMING_B;
    assert_told_to_ask_alone([part, folder], "open", "merged");
}

#[test]
fn an_asker_is_told_to_ask_alone_about_what_the_joined_withdrawn_question_leaves_out_when_another_names_it_by_its_file_or_path()
 {
    let [file, path, _, _] = NAMING_B;
    assert_told_to_ask_alone([file, path], "withdrawn", "filed");
}

#[test]
fn an_asker_is_told_to_ask_alone_about_what_the_joined_withdrawn_question_leaves_out_when_another_names_it_by_a_part_or_its_folder()
 {
    let [_, _, part, folder] = NAMING_B;
    assert_told_to_ask_alone([part, folder], "withdrawn", "filed");
}

/// Questions about two parts of a record are open and the whole is asked.
/// Asking about the whole alone joins the same question again, so `line`
/// says to wait for it. Once both are answered the whole is filed.
#[test]
fn an_asker_about_a_whole_record_is_told_to_ask_again_after_the_joined_question_about_a_part() {
    let board = asked_board();
    for id in ["x", "y"] {
        let refs = format!("/projects/a.md#{id}");
        let file = format!("questions/{id}.json");
        board.write(&file, &context::about(&[&refs]));
    }
    board.committing();
    for id in ["x", "y"] {
        let question = format!("/questions/{id}");
        let joined = ask(&board, "Which way?", "/projects/a", &SESSION);
        assert_eq!(
            joined,
            json!({
                "outcome": "merged",
                "path": question,
                "line": format!(
                    "{question} already asks this, but its answer will not be about /projects/a. \
                     The owner has not answered about /projects/a: \
                     ask the same again once {question} is answered or withdrawn."
                ),
            })
        );
        give(&board, &question, "none", "Left.");
    }
    let whole = ask(&board, "Which way?", "/projects/a", &SESSION);
    assert_eq!(whole["outcome"], "filed", "{whole}");
}

/// Of what the joined question leaves out, `b` and `c` were answered, `b`
/// three times, and only a part of `d` was. `line` gives the newest answer about each and
/// says what to do about `d`.
#[test]
fn an_asker_gets_the_newest_answer_about_each_thing_left_out_and_is_told_which_has_none() {
    let board = asked_board();
    board
        .write("projects/c.md", "# C\n")
        .write("projects/d.md", "# D\n")
        .write("questions/q.json", &context::about(&["/projects/a.md"]));
    for (id, refs, day) in [
        ("old", &["/projects/b.md"][..], 2),
        ("both", &["/projects/b.md", "/projects/c.md"], 3),
        ("new", &["/projects/b.md"], 4),
        ("part", &["/projects/d.md#x"], 5),
    ] {
        let given = json!({"answered": format!("2026-10-0{day}T09:00:00Z"), "words": id});
        let question = format!("/questions/{id}");
        board
            .write(&format!("questions/{id}.json"), &context::about(refs))
            .write(&format!("answers/{id}.json"), &answer(&question, &given));
    }
    board.committing();
    let refs = ["b", "c", "d"].map(|id| ["--refs".to_owned(), format!("/projects/{id}")]);
    let refs: Vec<_> = refs.iter().flatten().map(String::as_str).collect();
    let joined = ask(
        &board,
        "Which way?",
        "/projects/a",
        &[&SESSION[..], &refs].concat(),
    );
    assert_eq!(
        joined["line"],
        "/questions/q already asks this, but its answer will not be about \
         /projects/b and /projects/c and /projects/d. \
         The owner already answered about /projects/b and /projects/c in 2 answers, \
         the newest first, and the newest about a thing counts for it. \
         /answers/new, about /projects/b: \"new\" \
         /answers/both, about /projects/b and /projects/c: \"both\" \
         The owner has not answered about /projects/d: ask the same with only that in --refs."
    );
}

/// A question concerns the whole of the folder that holds it and each part of
/// a record it names, so it leaves neither out although another question
/// keeps it from taking the ref.
#[test]
fn what_the_joined_question_concerns_without_taking_the_ref_is_not_called_left_out() {
    for (into, held, other, asked) in [
        (
            "/projects/a/questions/q",
            "",
            "/projects/a.md",
            "/projects/a",
        ),
        (
            "/questions/q",
            "/projects/a.md",
            "/projects/a.md#x",
            "/projects/a#x",
        ),
    ] {
        let board = asked_board();
        let question = if held.is_empty() {
            open(&json!({}))
        } else {
            context::about(&[held])
        };
        let withdrawn = json!({"$type": "plans/question/v2", "refs": [other]});
        board
            .write(&format!("{}.json", &into[1..]), &question)
            .write(
                "questions/other.json",
                &super::question("withdrawn", "2026-10-02T09:00:00Z", &withdrawn),
            );
        board.committing();
        let joined = ask(&board, "Which way?", asked, &["--session", "local_0c2d"]);
        assert_eq!(
            joined,
            json!({"outcome": "merged", "path": into, "line": reaches(into)})
        );
        let refs = &stored(&board, into)["refs"];
        assert_eq!(refs.is_null(), held.is_empty(), "no ref was taken: {refs}");
    }
}

/// Texts that ask the same words: in capitals, with other spacing and
/// punctuation, and with a character whose lower case is an ASCII letter or
/// begins with one, the Kelvin sign and the capital I with a dot.
const SAME_WORDS: [&[&str]; 4] = [
    &[
        "Take it, now?",
        "TAKE  it\tnow",
        "  take-it\n(NOW)!",
        "Ta\u{212a}e it now.",
    ],
    &[
        "\u{c4}ndern \u{0130} stan 12?",
        "\u{e4}ndern i\u{307} STAN\u{2014}12",
        "\u{c4}NDERN I stan 12",
    ],
    &[
        "\u{39f}\u{3b4}\u{3cc}\u{3c2} 7?",
        "\u{3bf}\u{394}\u{38c}\u{3c2}, 7",
    ],
    &["\u{5f00}\u{59cb}\u{ff1f}", "\u{5f00}\u{59cb}"],
];

/// Texts of other words that hold the same letters as `Take it, now?`.
const SAME_LETTERS: [&str; 3] = ["Now, take it?", "Teak it now?", "Take it no w?"];

/// Asserts that `ask` and `sweep` take `stored` and `asked` for the same
/// question when `same` says so, and for two when it does not.
fn assert_asks(stored: &str, asked: &str, same: bool) {
    let about = |words: &str| {
        open(&json!({"$type": "plans/question/v2", "question": words, "refs": ["/projects/a.md"]}))
    };
    let board = projects_board();
    board.write("questions/first.json", &about(stored));
    board.committing();
    let joined = ask(&board, asked, "/projects/a", &["--session", "local_0c2d"]);
    let outcome = if same { "merged" } else { "filed" };
    assert_eq!(joined["outcome"], outcome, "{stored:?} {asked:?}: {joined}");

    let board = projects_board();
    board
        .write("questions/first.json", &about(stored))
        .write(
            "answers/first.json",
            &answer("/questions/first", &json!({})),
        )
        .write("questions/second.json", &about(asked));
    board.committing();
    let swept = board.call("plans.sweep", &[]);
    assert_eq!(
        swept["counts"]["answered"],
        u8::from(same),
        "{stored:?} {asked:?}: {swept}"
    );
}

/// Asserts that each of `texts` asks the same as the next, whichever is
/// stored.
fn assert_all_ask_the_same(texts: &[&str]) {
    for pair in texts.windows(2) {
        assert_asks(pair[0], pair[1], true);
        assert_asks(pair[1], pair[0], true);
    }
}

/// `ask` and `sweep` compare in full only texts in which a few letters occur
/// equally often, so texts with the same words must all pass that, and other
/// texts that pass it must still be told apart.
///
/// Each group of [`SAME_WORDS`] has a test of its own, so that each stays
/// well below the 45 seconds the slow lane allows a test, and each test takes
/// the array apart, so that a new group does not compile until every test
/// names it.
#[test]
fn texts_of_the_same_english_words_ask_the_same() {
    let [english, _, _, _] = SAME_WORDS;
    assert_all_ask_the_same(english);
}

#[test]
fn texts_of_the_same_words_with_an_umlaut_or_a_dotted_capital_i_ask_the_same() {
    let [_, umlauts, _, _] = SAME_WORDS;
    assert_all_ask_the_same(umlauts);
}

#[test]
fn texts_of_the_same_greek_words_ask_the_same() {
    let [_, _, greek, _] = SAME_WORDS;
    assert_all_ask_the_same(greek);
}

#[test]
fn texts_of_the_same_chinese_words_ask_the_same() {
    let [_, _, _, chinese] = SAME_WORDS;
    assert_all_ask_the_same(chinese);
}

#[test]
fn texts_of_other_words_that_share_their_letters_do_not_ask_the_same() {
    for text in SAME_LETTERS {
        assert_asks(SAME_WORDS[0][0], text, false);
    }
}

/// Starlark code frees no memory during a call, so `ask` puts in `words`
/// only the stored questions that may ask the same.
#[test]
fn ask_finds_the_question_in_its_words_beside_many_long_ones_about_the_same_project() {
    let board = asked_board();
    let about = |words: &str| {
        open(&json!({"$type": "plans/question/v2", "question": words, "refs": ["/projects/a.md"]}))
    };
    let text = "Is this one of the long ones? ".repeat(4_000);
    for at in 0..60 {
        board.write(
            &format!("questions/long-{at}.json"),
            &about(&format!("{text}{at}")),
        );
    }
    board.write("questions/q.json", &about("Ship it?"));
    board.committing();
    let joined = ask(
        &board,
        "ship IT",
        "/projects/a",
        &["--session", "local_0c2d"],
    );
    assert_eq!(
        (&joined["outcome"], &joined["path"]),
        (&json!("merged"), &json!("/questions/q"))
    );
    let filed = ask(&board, "Ship it later?", "/projects/a", &SESSION);
    assert_eq!(filed["outcome"], "filed");
}

/// `board get` answers a record's path typed with `.json`, but a plugin's
/// `board.get` does not, so plans still stores the record's own path.
#[test]
fn ask_stores_a_ref_typed_with_json_as_the_records_path_and_open_takes_either_spelling() {
    let board = asked_board();
    board.write("things/p.json", r#"{"name": "p"}"#);
    let output = ask(&board, "Keep p?", "/things/p.json", &SESSION);
    let asked = path(&output).to_owned();
    assert_eq!(stored(&board, &asked)["refs"], json!(["/things/p"]));
    for context in ["/things/p.json", "/things/p"] {
        let (paths, _) = listed(&board, &["--context", context]);
        assert_eq!(paths, std::slice::from_ref(&asked), "{context}");
    }
}
