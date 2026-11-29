//! The handoff plugin through the binary, in a board that commits each
//! put: what `write` fills and supersedes, what `show` and `list` read
//! back, what `adopt` gives a plain file, and each refusal.

use super::*;

/// A board that enables handoff, holds a lead project and commits each
/// put.
fn board() -> Fixture {
    let board = Fixture::enabling(&["handoff"]);
    board
        .write("projects/lead/notes.md", "# Lead notes\n")
        .write("projects/board/notes.md", "# Board notes\n");
    board.committing();
    board
}

const SESSION: &str = "local_ab12";

impl Fixture {
    /// `handoff.write` with `flags` and the test's session, which must
    /// answer.
    fn handoff(&self, flags: &[&str]) -> Value {
        let flags: Vec<&str> = (flags.iter().copied())
            .chain(["--session", SESSION])
            .collect();
        self.call("handoff.write", &flags)
    }

    /// The frontmatter of the record at `path`, a logical path.
    fn front(&self, path: &str) -> Value {
        let text = self.read(path.trim_start_matches('/'));
        board_model::frontmatter(text.as_bytes()).unwrap().unwrap()
    }
}

fn lead(title: &str, body: &str) -> Vec<String> {
    [
        "--kind",
        "handoff",
        "--subject",
        "/projects/lead",
        "--role",
        "lead",
        "--title",
        title,
        "--body",
        body,
    ]
    .map(str::to_owned)
    .to_vec()
}

fn flags(owned: &[String]) -> Vec<&str> {
    owned.iter().map(String::as_str).collect()
}

#[test]
fn write_fills_what_it_knows_writes_beside_the_subject_and_prints_the_path() {
    let board = board();
    let output = board.handoff(&flags(&lead(
        "Lead handoff",
        "# Lead handoff\n\nNext: land #440.\n",
    )));
    let path = output["path"].as_str().unwrap();
    assert!(
        path.starts_with("/projects/lead/handoffs/") && path.ends_with("Z-lead-handoff.md"),
        "{path}"
    );
    assert_eq!(output["superseded"], json!([]));
    assert_eq!(output["warnings"], json!([]));
    assert_eq!(output["commit"], json!(board.head().to_string()));
    let front = board.front(path);
    let written = front["written"].as_str().unwrap();
    assert!(board_model::moment(written).is_some(), "{written}");
    assert_eq!(
        front,
        json!({
            "$type": "handoff/doc/v1",
            "title": "Lead handoff",
            "kind": "handoff",
            "subject": "/projects/lead",
            "role": "lead",
            "by": {"session": SESSION},
            "written": written,
            "status": "current",
        })
    );
    assert!(
        board
            .read(path.trim_start_matches('/'))
            .ends_with("---\n# Lead handoff\n\nNext: land #440.\n")
    );
    assert_eq!(board.checked(path), codes(&[(path, None)]));
}

#[test]
fn a_second_handoff_supersedes_the_first_in_one_commit_and_another_roles_does_not() {
    let board = board();
    let first = board.handoff(&flags(&lead("First", "one\n")));
    let first = first["path"].as_str().unwrap().to_owned();
    let mut orchestrator = lead("Orchestrator handoff", "o\n");
    orchestrator[5] = "orchestrator".to_owned();
    let other = board.handoff(&flags(&orchestrator));
    assert_eq!(other["superseded"], json!([]));
    let before = board.head();
    let second = board.handoff(&flags(&lead("Second", "two\n")));
    let second = second["path"].as_str().unwrap().to_owned();
    let head = board.board.head().unwrap();
    assert_eq!(head.parents, [before]);
    assert!(head.files.contains_key(second.trim_start_matches('/')));
    let old = board.front(&first);
    assert_eq!(
        (&old["status"], &old["superseded_by"]),
        (&json!("superseded"), &json!(second))
    );
    let kept = board.front(other["path"].as_str().unwrap());
    assert_eq!(kept["status"], json!("current"));
    assert!(
        board
            .read(first.trim_start_matches('/'))
            .ends_with("---\none\n")
    );
    assert_eq!(board.checked(&first), codes(&[(first.as_str(), None)]));
}

#[test]
fn a_research_write_supersedes_nothing_unless_it_names_the_report_it_replaces() {
    let board = board();
    let research = |title: &str, more: &[&str]| {
        let mut given = vec![
            "--kind",
            "research",
            "--subject",
            "/projects/board",
            "--title",
            title,
            "--body",
            "r\n",
        ];
        given.extend(more);
        board.handoff(&given)
    };
    let first = research("Friction study", &[]);
    let first = first["path"].as_str().unwrap().to_owned();
    assert!(first.starts_with("/projects/board/research/"), "{first}");
    let second = research("Another study", &[]);
    assert_eq!(second["superseded"], json!([]));
    assert_eq!(board.front(&first)["status"], json!("current"));
    let third = research("Friction study again", &["--supersedes", &first]);
    assert_eq!(third["superseded"], json!([first]));
    assert_eq!(board.front(&first)["superseded_by"], third["path"]);
    let refused = board.refusal(
        "handoff.write",
        &[
            "--kind",
            "retro",
            "--subject",
            "/projects/board",
            "--title",
            "t",
            "--supersedes",
            &first,
        ],
    );
    assert_eq!(refused["code"], json!("handoff::supersedes::not_current"));
}

#[test]
fn show_prints_the_current_record_and_list_all_adds_the_superseded() {
    let board = board();
    let first = board.handoff(&flags(&lead("First", "one\n")));
    let second = board.handoff(&flags(&lead("Second", "# Second\n\ntwo\n")));
    let shown = board.call(
        "handoff.show",
        &["--subject", "/projects/lead", "--role", "lead"],
    );
    assert_eq!(shown["path"], second["path"]);
    assert_eq!(
        (
            &shown["title"],
            &shown["body"],
            &shown["by"],
            &shown["also_current"]
        ),
        (
            &json!("Second"),
            &json!("# Second\n\ntwo\n"),
            &json!({"session": SESSION}),
            &json!([])
        )
    );
    let listed = board.call("handoff.list", &[]);
    let paths: Vec<&Value> = listed["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| &row["path"])
        .collect();
    assert_eq!(paths, [&second["path"]]);
    let all = board.call("handoff.list", &["--all"]);
    let rows = all["records"].as_array().unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| (&row["path"], &row["status"]))
            .collect::<Vec<_>>(),
        [
            (&second["path"], &json!("current")),
            (&first["path"], &json!("superseded"))
        ]
    );
    assert_eq!(rows[1]["superseded_by"], second["path"]);
    assert_eq!(board.answer("handoff.list", &["--all"], true), all);
    let none = board.refusal("handoff.show", &["--subject", "/projects/board"]);
    assert_eq!(none["code"], json!("handoff::show::none"));
    let hint = none["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains("board handoff list --subject /projects/board --all"),
        "{hint}"
    );
}

#[test]
fn a_write_with_no_kind_subject_or_title_is_refused_with_the_smallest_valid_command() {
    let board = board();
    let before = board.head();
    let refused = board.refusal("handoff.write", &["--title", "t", "--body", "b"]);
    assert_eq!(refused["code"], json!("handoff::write::incomplete"));
    assert_eq!(refused["fields"]["missing"], json!(["kind", "subject"]));
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains("board handoff write --kind handoff --subject"),
        "{hint}"
    );
    let roleless = board.refusal(
        "handoff.write",
        &[
            "--kind",
            "role-state",
            "--subject",
            "/projects/lead",
            "--title",
            "t",
        ],
    );
    assert_eq!(roleless["code"], json!("handoff::write::no_role"));
    assert_eq!(board.head(), before);
}

#[test]
fn a_bodys_frontmatter_fills_flags_and_an_unknown_field_is_dropped_with_a_warning() {
    let board = board();
    let body = "---\ntitle: From the body\nkind: handoff\nsubject: /projects/lead\nowner: ana\n---\nkept\n";
    let output = board.handoff(&[&format!("--body={body}")]);
    let path = output["path"].as_str().unwrap();
    let warnings = output["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
        warnings[0].as_str().unwrap().contains("owner"),
        "{warnings:?}"
    );
    let front = board.front(path);
    assert_eq!(
        (&front["title"], front.get("owner")),
        (&json!("From the body"), None)
    );
    assert!(
        board
            .read(path.trim_start_matches('/'))
            .ends_with("---\nkept\n")
    );
}

#[test]
fn a_handoff_over_8000_bytes_is_written_with_a_warning_naming_the_budget_rule() {
    let board = board();
    let body = "x".repeat(8_100);
    let output = board.handoff(&flags(&lead("Long", &body)));
    let warning = output["warnings"][0].as_str().unwrap();
    assert!(
        warning.contains("/rules/handoff/lead-handoff-budget"),
        "{warning}"
    );
    assert_eq!(
        board.front(output["path"].as_str().unwrap())["status"],
        json!("current")
    );
}

const OLD: &str = "# Old lead handoff\r\n\r\nstate one\n";
const NEW: &str = "no heading here\n";

/// The three files the adopt tests give it: an old dated handoff, an
/// undated `handoff.md`, and a file another type already claims.
const ADOPTED: [&str; 6] = [
    "--path",
    "/projects/lead/handoff.md",
    "--path",
    "/projects/lead/handoffs/20261120T0900Z-old.md",
    "--path",
    "/projects/lead/handoffs/typed.md",
];

/// [`board`] holding the files [`ADOPTED`] names, committed.
fn with_plain_files() -> Fixture {
    let board = board();
    board
        .write("projects/lead/handoffs/20261120T0900Z-old.md", OLD)
        .write("projects/lead/handoff.md", NEW)
        .write(
            "projects/lead/handoffs/typed.md",
            "---\n$type: tasks/task/v3\ntitle: t\n---\n",
        );
    board.committing();
    board
}

/// `handoff.adopt` of [`ADOPTED`] with `more` flags.
fn adopt(board: &Fixture, more: &[&str]) -> Value {
    let flags: Vec<&str> = ADOPTED
        .iter()
        .copied()
        .chain(more.iter().copied())
        .collect();
    board.call("handoff.adopt", &flags)
}

#[test]
fn adopt_dry_run_writes_nothing_and_says_what_each_file_would_gain() {
    let board = with_plain_files();
    let before = board.head();
    let dry_run = adopt(&board, &["--role", "lead", "--dry-run"]);
    assert_eq!(board.head(), before);
    assert_eq!(board.read("projects/lead/handoff.md"), NEW);
    let files = dry_run["files"].as_array().unwrap();
    let outcomes: Vec<(&Value, &Value)> = files
        .iter()
        .map(|file| (&file["path"], &file["outcome"]))
        .collect();
    assert_eq!(
        outcomes,
        [
            (
                &json!("/projects/lead/handoffs/typed.md"),
                &json!("skipped")
            ),
            (&json!("/projects/lead/handoff.md"), &json!("would_adopt")),
            (
                &json!("/projects/lead/handoffs/20261120T0900Z-old.md"),
                &json!("would_adopt")
            ),
        ]
    );
    assert!(files[0]["why"].as_str().unwrap().contains("tasks/task/v3"));
    // handoff.md names no date, so it is written now, the newest.
    assert_eq!(files[1]["frontmatter"]["status"], json!("current"));
    assert_eq!(files[1]["frontmatter"]["title"], json!("handoff"));
    let old = &files[2]["frontmatter"];
    assert_eq!(
        (
            &old["status"],
            &old["superseded_by"],
            &old["title"],
            &old["written"]
        ),
        (
            &json!("superseded"),
            &json!("/projects/lead/handoff.md"),
            &json!("Old lead handoff"),
            &json!("2026-11-20T09:00:00Z")
        )
    );
}

#[test]
fn adopt_keeps_each_body_byte_for_byte_makes_the_newest_current_and_skips_it_the_second_time() {
    let board = with_plain_files();
    let adopted = adopt(&board, &["--role", "lead"]);
    let files = adopted["files"].as_array().unwrap();
    assert_eq!(files[1]["outcome"], json!("adopted"));
    for (path, body) in [
        ("projects/lead/handoff.md", NEW),
        ("projects/lead/handoffs/20261120T0900Z-old.md", OLD),
    ] {
        let text = board.read(path);
        assert!(
            text.starts_with("---\n$type: \"handoff/doc/v1\"\n"),
            "{text}"
        );
        assert!(text.ends_with(&format!("---\n{body}")), "{text}");
    }
    assert_eq!(
        board.checked("/projects/lead/handoff"),
        codes(&[
            ("/projects/lead/handoff.md", None),
            ("/projects/lead/handoffs/20261120T0900Z-old.md", None),
            // Left as it was: its type is one this board does not enable.
            (
                "/projects/lead/handoffs/typed.md",
                Some("board::record::unknown_type")
            ),
        ])
    );
    let shown = board.call("handoff.show", &["--subject", "/projects/lead"]);
    assert_eq!(shown["path"], json!("/projects/lead/handoff.md"));
    assert_eq!(shown["body"], json!(NEW));
    let again = board.call("handoff.adopt", &["--path", "/projects/lead/handoff.md"]);
    assert_eq!(again["files"][0]["outcome"], json!("skipped"));
    let next = board.handoff(&flags(&lead("Next", "n\n")));
    assert_eq!(next["superseded"], json!(["/projects/lead/handoff.md"]));
}

#[test]
fn adopt_skips_a_file_whose_subject_its_path_does_not_give() {
    let board = board();
    board.write("handoffs/2026-11-20/a.md", "# A\n");
    let output = board.call(
        "handoff.adopt",
        &["--path", "/handoffs/2026-11-20/a.md", "--dry-run"],
    );
    let file = &output["files"][0];
    assert_eq!(file["outcome"], json!("skipped"));
    assert!(
        file["why"].as_str().unwrap().contains("--subject"),
        "{file}"
    );
    let output = board.call(
        "handoff.adopt",
        &[
            "--path",
            "/handoffs/2026-11-20/a.md",
            "--subject",
            "/projects/board",
            "--dry-run",
        ],
    );
    let front = &output["files"][0]["frontmatter"];
    assert_eq!(
        (&front["kind"], &front["subject"], &front["written"]),
        (
            &json!("handoff"),
            &json!("/projects/board"),
            &json!("2026-11-20T00:00:00Z")
        )
    );
}
