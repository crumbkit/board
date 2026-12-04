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
    let text = board.read(path.trim_start_matches('/'));
    assert!(
        text.starts_with(
            "---\n$type: \"handoff/doc/v1\"\ntitle: \"Lead handoff\"\nkind: \"handoff\"\n\
             subject: \"/projects/lead\"\nrole: \"lead\"\nby: "
        ),
        "{text}"
    );
    assert!(
        text.ends_with("---\n# Lead handoff\n\nNext: land #440.\n"),
        "{text}"
    );
    assert_eq!(board.checked(path), codes(&[(path, None)]));
}

/// Runs `board skills install` into `skills` with `more` after it.
fn install(board: &Fixture, skills: &Path, more: &[&str]) -> Output {
    let arguments = [
        &[
            "--json",
            "skills",
            "install",
            "--dir",
            skills.to_str().unwrap(),
        ],
        more,
    ]
    .concat();
    board.run(&arguments)
}

#[test]
fn skills_install_writes_the_handoff_skill_without_its_workflow_and_removes_handoff_records() {
    let board = board();
    let home = Scenario::new();
    home.write(
        "skills/handoff-records/.board-skill",
        Item::File("board 0.1.9 handoff-records\n"),
    )
    .write("skills/handoff-records/SKILL.md", Item::File("old\n"));
    let skills = home.workdir().join("skills");
    let installed = install(&board, &skills, &[]);
    assert_eq!(installed.code, 0, "{}", text(&installed.stderr));
    let report = json(&installed);
    let state = |name: &str| {
        let rows = report["data"].as_array().unwrap();
        let row = rows.iter().find(|row| row["name"] == name).unwrap();
        row["state"].as_str().unwrap().to_owned()
    };
    assert_eq!(state("handoff-records"), "removed");
    assert_eq!(state("handoff"), "written");
    assert!(!skills.join("handoff-records").exists());
    let ours = std::fs::read_to_string(skills.join("handoff/SKILL.md")).unwrap();
    assert!(ours.starts_with("---\nname: handoff\n"), "{ours}");
    assert!(skills.join("handoff/.board-skill").is_file());
    assert!(!skills.join("handoff/workflow.json").exists());
}

#[test]
fn skills_install_refuses_while_a_handoff_folder_lacks_boards_marker_and_admits_one_with_it() {
    let board = board();
    let home = Scenario::new();
    let theirs = "---\nname: handoff\ndescription: 'The home handoff skill.'\n---\n";
    home.write("skills/handoff/SKILL.md", Item::File(theirs));
    let skills = home.workdir().join("skills");
    let refused = install(&board, &skills, &[]);
    assert_eq!(refused.code, 1, "{}", text(&refused.stdout));
    let failure = json(&refused);
    assert_eq!(failure["code"], "board::skills::not_board", "{failure}");
    assert_eq!(failure["fields"]["folders"], json!(["handoff"]));
    assert!(!skills.join("tasks").exists(), "install wrote nothing");
    assert_eq!(
        std::fs::read_to_string(skills.join("handoff/SKILL.md")).unwrap(),
        theirs
    );

    home.write(
        "skills/handoff/.board-skill",
        Item::File("board 0.1.9 handoff\n"),
    );
    let admitted = install(&board, &skills, &[]);
    assert_eq!(admitted.code, 0, "{}", text(&admitted.stdout));
    let ours = std::fs::read_to_string(skills.join("handoff/SKILL.md")).unwrap();
    assert!(ours.starts_with("---\nname: handoff\n"), "{ours}");
}

#[test]
fn first_writes_at_once_for_one_subject_and_role_leave_one_current_record() {
    let board = board();
    // The fixture is not Send, so each racer runs `board` itself in the
    // fixture's root with its cache.
    let (root, cache, path) = (
        board.board.workdir().to_owned(),
        board.cache.path().to_owned(),
        board.path.clone(),
    );
    let written: Vec<Value> = std::thread::scope(|scope| {
        let racers: Vec<_> = (0..4)
            .map(|racer| {
                let (root, cache, path) = (&root, &cache, &path);
                scope.spawn(move || {
                    let title = format!("Racer {racer}");
                    let mut arguments = vec!["--json", "call", "handoff.write"];
                    let given = lead(&title, "r\n");
                    arguments.extend(flags(&given));
                    arguments.extend(["--session", SESSION]);
                    let (output, _) =
                        cached_with(root, None, Some(cache), path, &[], &arguments, b"");
                    assert_eq!(output.code, 0, "{}", text(&output.stdout));
                    json(&output)["data"]["output"].clone()
                })
            })
            .collect();
        racers
            .into_iter()
            .map(|racer| racer.join().unwrap())
            .collect()
    });
    let listed = board.call("handoff.list", &["--subject", "/projects/lead"]);
    let current = listed["records"].as_array().unwrap();
    assert_eq!(current.len(), 1, "{listed}");
    let winner = &current[0]["path"];
    // A racer that found an earlier one's record supersedes it in its own
    // put, so each superseded record leads, through superseded_by, to the
    // one current record.
    for output in &written {
        let mut at = output["path"].clone();
        for _ in 0..written.len() {
            let front = board.front(at.as_str().unwrap());
            if front["status"] == json!("current") {
                break;
            }
            at = front["superseded_by"].clone();
        }
        assert_eq!(&at, winner, "{output}");
    }
}

#[test]
fn an_adopt_and_a_write_at_once_for_one_subject_and_role_leave_one_current_record() {
    let board = board();
    let subjects: Vec<String> = (0..4).map(|n| format!("/projects/a{n}")).collect();
    for subject in &subjects {
        board.write(&format!("{}/handoff.md", &subject[1..]), "# Old\n");
    }
    board.committing();
    let (root, cache, path) = (
        board.board.workdir().to_owned(),
        board.cache.path().to_owned(),
        board.path.clone(),
    );
    let run = |arguments: Vec<String>| {
        let mut called = vec!["--json".to_owned(), "call".to_owned()];
        called.extend(arguments);
        called.extend(["--session".to_owned(), SESSION.to_owned()]);
        let called: Vec<&str> = called.iter().map(String::as_str).collect();
        let (output, _) = cached_with(&root, None, Some(&cache), &path, &[], &called, b"");
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
    };
    std::thread::scope(|scope| {
        for subject in &subjects {
            let run = &run;
            let adopted = format!("{subject}/handoff.md");
            scope.spawn(move || {
                run(["handoff.adopt", "--path", &adopted, "--role", "lead"]
                    .into_iter()
                    .chain(["--written", "2026-11-20T00:00:00Z"])
                    .map(str::to_owned)
                    .collect());
            });
            scope.spawn(move || {
                let mut given = vec!["handoff.write".to_owned()];
                given.extend(lead("New", "n\n").into_iter().map(|flag| {
                    if flag == "/projects/lead" {
                        subject.clone()
                    } else {
                        flag
                    }
                }));
                run(given);
            });
        }
    });
    for subject in &subjects {
        let listed = board.call("handoff.list", &["--subject", subject]);
        let current = listed["records"].as_array().unwrap();
        assert_eq!(current.len(), 1, "{listed}");
        assert!(
            current[0]["path"].as_str().unwrap().contains("/handoffs/"),
            "the write is newer than the adopted file: {listed}"
        );
    }
}

#[test]
fn a_write_about_a_task_file_supersedes_the_handoff_adopt_gave_the_same_task() {
    let board = board();
    board
        .write("tasks/fix.md", "# Fix\n")
        .write("tasks/fix/handoffs/2026-11-20-old.md", "# Old\n");
    board.committing();
    let old = "/tasks/fix/handoffs/2026-11-20-old.md";
    let adopted = board.call("handoff.adopt", &["--path", old]);
    // The task file beside the folder is the subject, so the record
    // references the task.
    assert_eq!(
        adopted["files"][0]["frontmatter"]["subject"],
        json!("/tasks/fix.md")
    );
    let written = board.handoff(&[
        "--kind",
        "handoff",
        "--subject",
        "/tasks/fix.md",
        "--title",
        "New",
        "--body",
        "n\n",
    ]);
    assert_eq!(written["superseded"], json!([old]));
    let path = written["path"].as_str().unwrap();
    assert!(path.starts_with("/tasks/fix/handoffs/"), "{path}");
    assert_eq!(board.front(path)["subject"], json!("/tasks/fix.md"));
    let shown = board.call("handoff.show", &["--subject", "/tasks/fix"]);
    assert_eq!(shown["path"], json!(path));
    let report = board.json(&["refs", "/tasks/fix.md"]);
    let [answer] = report["data"].as_array().unwrap().as_slice() else {
        panic!("{report}");
    };
    let mut from: Vec<&str> = (answer["to"].as_array().unwrap().iter())
        .map(|found| found["logical"].as_str().unwrap())
        .collect();
    from.sort_unstable();
    let mut expected = vec![old, path];
    expected.sort_unstable();
    assert_eq!(from, expected, "{report}");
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
fn two_writes_with_one_title_in_quick_succession_get_two_paths_and_the_second_supersedes_the_first()
{
    let board = board();
    let first = board.handoff(&flags(&lead("Same", "one\n")));
    let second = board.handoff(&flags(&lead("Same", "two\n")));
    let (first, second) = (
        first["path"].as_str().unwrap(),
        second["path"].as_str().unwrap(),
    );
    assert_ne!(first, second);
    // Written in the same second, the second takes the next suffix.
    if first[..first.len() - "-same.md".len()] == second[..first.len() - "-same.md".len()] {
        assert!(second.ends_with("-same-2.md"), "{second}");
    }
    assert_eq!(board.front(first)["superseded_by"], json!(second));
    assert_eq!(board.front(second)["status"], json!("current"));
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
fn a_bodys_frontmatter_fills_flags_and_an_unknown_field_moves_into_the_body_with_a_warning() {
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
    let text = board.read(path.trim_start_matches('/'));
    assert!(
        text.ends_with("---\nThe frontmatter held these fields, which handoff/doc/v1 has no place for:\n\n```yaml\nowner: ana\n```\n\nkept\n"),
        "{text}"
    );
}

#[test]
fn adopt_carries_the_fields_the_type_has_no_place_for_into_the_body_and_the_dry_run_says_so() {
    let board = board();
    let held =
        "---\nStatus: blocked on review\nNext: land 440\ntitle: Board handoff\n---\n# Board\n";
    board.write("projects/board/handoff.md", held);
    board.committing();
    let flags = [
        "--path",
        "/projects/board/handoff.md",
        "--written",
        "2026-11-20T09:00:00Z",
    ];
    let dry: Vec<&str> = flags.iter().copied().chain(["--dry-run"]).collect();
    let planned = board.call("handoff.adopt", &dry);
    let notes = planned["files"][0]["notes"].to_string();
    assert!(notes.contains("Next, Status"), "{notes}");
    let adopted = board.call("handoff.adopt", &flags);
    assert_eq!(adopted["files"][0]["outcome"], json!("adopted"));
    let text = board.read("projects/board/handoff.md");
    assert!(
        text.ends_with(
            "---\nThe frontmatter held these fields, which handoff/doc/v1 has no place for:\n\n\
             ```yaml\nStatus: blocked on review\nNext: land 440\n```\n\n# Board\n"
        ),
        "{text}"
    );
    let front = board.front("/projects/board/handoff.md");
    assert_eq!(
        (&front["title"], front.get("Status")),
        (&json!("Board handoff"), None)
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
    // The role came from --role alone, and the old file's name names a
    // topic, so the dry run asks the owner to check it; handoff.md is the
    // role's own handoff and gets no such note, only that it is undated.
    let notes = files[1]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].as_str().unwrap().contains("names no date"),
        "{notes:?}"
    );
    let note = files[2]["notes"][0].as_str().unwrap();
    assert!(note.contains("--role lead"), "{note}");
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
    let shown = board.call(
        "handoff.show",
        &["--subject", "/projects/lead", "--role", "lead"],
    );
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

/// The path in [`notes`] of its lead handoff, written before any other.
const NOTES_LEAD: &str = "projects/lead/handoffs/20261101T000000Z-notes-lead.md";

/// A typed handoff record about `/projects/lead` with `role`, written at
/// `written`, current.
fn typed(title: &str, role: Option<&str>, written: &str) -> String {
    let role = role.map_or_else(String::new, |role| format!("role: \"{role}\"\n"));
    format!(
        "---\n$type: \"handoff/doc/v1\"\ntitle: \"{title}\"\nkind: \"handoff\"\n\
         subject: \"/projects/lead\"\n{role}by: {{\"session\":\"local_cd34\"}}\n\
         written: \"{written}\"\nstatus: \"current\"\n---\n{title}\n"
    )
}

/// A second board that enables handoff and holds a current lead handoff
/// for `/projects/lead` at [`NOTES_LEAD`], committed.
fn notes() -> Fixture {
    let notes = board();
    notes.write(
        NOTES_LEAD,
        &typed("Notes lead", Some("lead"), "2026-11-01T00:00:00Z"),
    );
    notes.committing();
    notes
}

/// `board` with `notes` mounted at `/repos/notes`, pinned to its HEAD and
/// committed.
fn mounting(board: &Fixture, notes: &Fixture) {
    mount(board, "repos/notes.json", &notes.board, notes.head());
    board.committing();
}

/// The status of the record at `path` as `handoff list --all` reads it.
fn listed_status(board: &Fixture, path: &str) -> Value {
    let all = board.call("handoff.list", &["--all"]);
    (all["records"].as_array().unwrap().iter())
        .find(|row| row["path"] == json!(path))
        .map_or(Value::Null, |row| row["status"].clone())
}

#[test]
fn a_write_supersedes_its_own_boards_handoff_and_leaves_a_mounted_boards_current() {
    let notes = notes();
    let board = board();
    mounting(&board, &notes);
    let mounted = format!("/repos/notes/{NOTES_LEAD}");
    let pin = board.read("repos/notes.json");
    let notes_head = notes.head();
    let first = board.handoff(&flags(&lead("First", "one\n")));
    assert_eq!(first["superseded"], json!([]));
    let second = board.handoff(&flags(&lead("Second", "two\n")));
    // The board's own record is superseded, as before.
    assert_eq!(second["superseded"], json!([first["path"]]));
    assert_eq!(
        board.front(first["path"].as_str().unwrap())["status"],
        json!("superseded")
    );
    // The mounted board's record stays current and nothing was written
    // through the mount.
    assert_eq!(listed_status(&board, &mounted), json!("current"));
    assert_eq!(board.read("repos/notes.json"), pin);
    assert_eq!(notes.head(), notes_head);
    let listed = board.call("handoff.list", &["--subject", "/projects/lead"]);
    let paths: Vec<&Value> = (listed["records"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    assert!(paths.contains(&&json!(mounted)), "{paths:?}");
    assert!(paths.contains(&&second["path"]), "{paths:?}");
}

#[test]
fn a_write_in_a_mounted_board_opened_as_itself_supersedes_that_boards_own_record() {
    let notes = notes();
    let board = board();
    mounting(&board, &notes);
    let written = notes.handoff(&flags(&lead("Notes next", "n\n")));
    assert_eq!(written["superseded"], json!([format!("/{NOTES_LEAD}")]));
    assert_eq!(notes.front(NOTES_LEAD)["status"], json!("superseded"));
}

#[test]
fn adopt_ranks_records_per_board_and_leaves_a_mounted_boards_record_current() {
    let notes = notes();
    let board = with_plain_files();
    mounting(&board, &notes);
    let notes_head = notes.head();
    let adopted = adopt(&board, &["--role", "lead"]);
    let files = adopted["files"].as_array().unwrap();
    assert_eq!(files[1]["path"], json!("/projects/lead/handoff.md"));
    assert_eq!(files[1]["outcome"], json!("adopted"));
    assert_eq!(
        board.front("/projects/lead/handoff.md")["status"],
        json!("current")
    );
    assert_eq!(
        board.front("/projects/lead/handoffs/20261120T0900Z-old.md")["superseded_by"],
        json!("/projects/lead/handoff.md")
    );
    assert_eq!(
        listed_status(&board, &format!("/repos/notes/{NOTES_LEAD}")),
        json!("current")
    );
    assert_eq!(notes.head(), notes_head);
}

/// `board --json call handoff.show` with `flags`: its output and the
/// warnings it printed.
fn shown(board: &Fixture, flags: &[&str]) -> (Value, String) {
    let arguments: Vec<&str> = ["--json", "call", "handoff.show"]
        .into_iter()
        .chain(flags.iter().copied())
        .collect();
    let output = board.run(&arguments);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    (
        json(&output)["data"]["output"].clone(),
        text(&output.stderr),
    )
}

#[test]
fn show_without_a_role_prints_the_role_less_record_when_a_workers_is_newer() {
    let notes = board();
    notes.write(
        "projects/lead/handoffs/20261102T000000Z-notes.md",
        &typed("Notes", None, "2026-11-02T00:00:00Z"),
    );
    notes.committing();
    let board = board();
    board
        .write(
            "projects/lead/handoffs/20261101T000000Z-plain.md",
            &typed("Plain", None, "2026-11-01T00:00:00Z"),
        )
        .write(
            "projects/lead/handoffs/20261103T000000Z-worker.md",
            &typed("Worker", Some("worker"), "2026-11-03T00:00:00Z"),
        );
    mounting(&board, &notes);
    let (output, warnings) = shown(&board, &["--subject", "/projects/lead"]);
    // The mounted board's role-less record is newer, so show prints it, and
    // one current record in each board is no reason to warn.
    assert_eq!(
        output["path"],
        json!("/repos/notes/projects/lead/handoffs/20261102T000000Z-notes.md")
    );
    assert_eq!(output["role"], Value::Null);
    assert!(!warnings.contains("several_current"), "{warnings}");
    let (worker, _) = shown(&board, &["--subject", "/projects/lead", "--role", "worker"]);
    assert_eq!(
        worker["path"],
        json!("/projects/lead/handoffs/20261103T000000Z-worker.md")
    );
}

#[test]
fn show_warns_when_two_role_less_records_are_current_in_one_board() {
    let board = board();
    board
        .write(
            "projects/lead/handoffs/20261101T000000Z-one.md",
            &typed("One", None, "2026-11-01T00:00:00Z"),
        )
        .write(
            "projects/lead/handoffs/20261102T000000Z-two.md",
            &typed("Two", None, "2026-11-02T00:00:00Z"),
        );
    board.committing();
    let (output, warnings) = shown(&board, &["--subject", "/projects/lead"]);
    assert_eq!(
        (&output["path"], &output["also_current"]),
        (
            &json!("/projects/lead/handoffs/20261102T000000Z-two.md"),
            &json!(["/projects/lead/handoffs/20261101T000000Z-one.md"])
        )
    );
    assert!(
        warnings.contains("handoff::show::several_current"),
        "{warnings}"
    );
}

#[test]
fn show_without_a_role_refuses_when_no_role_less_record_is_current_and_names_the_roles() {
    let board = board();
    board.handoff(&flags(&lead("Lead", "l\n")));
    let mut worker = lead("Worker", "w\n");
    worker[5] = "worker".to_owned();
    board.handoff(&flags(&worker));
    let refused = board.refusal("handoff.show", &["--subject", "/projects/lead"]);
    assert_eq!(refused["code"], json!("handoff::show::none"));
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("--role lead"), "{hint}");
    assert!(hint.contains("--role worker"), "{hint}");
    let (admitted, _) = shown(&board, &["--subject", "/projects/lead", "--role", "lead"]);
    assert_eq!(admitted["title"], json!("Lead"));
}

#[test]
fn show_of_a_role_state_without_a_role_hints_a_command_that_names_the_kind_and_reads_the_record() {
    let board = board();
    board.handoff(&[
        "--kind",
        "role-state",
        "--subject",
        "/projects/lead",
        "--role",
        "orchestrator",
        "--title",
        "Orchestrator state",
        "--body",
        "o\n",
    ]);
    let refused = board.refusal(
        "handoff.show",
        &["--subject", "/projects/lead", "--kind", "role-state"],
    );
    assert_eq!(refused["code"], json!("handoff::show::none"));
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains(
            "board handoff show --subject /projects/lead --kind role-state` again with --role orchestrator"
        ),
        "{hint}"
    );
    let (admitted, _) = shown(
        &board,
        &[
            "--subject",
            "/projects/lead",
            "--kind",
            "role-state",
            "--role",
            "orchestrator",
        ],
    );
    assert_eq!(admitted["title"], json!("Orchestrator state"));
    let unheld = board.refusal(
        "handoff.show",
        &[
            "--subject",
            "/projects/lead",
            "--kind",
            "role-state",
            "--role",
            "worker",
        ],
    );
    let hint = unheld["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains(
            "board handoff list --subject /projects/lead --kind role-state --role worker --all"
        ),
        "{hint}"
    );
}

#[test]
fn show_of_another_kind_without_a_role_prints_its_role_less_record_and_a_handoff_hint_names_no_kind()
 {
    let board = board();
    board.handoff(&[
        "--kind",
        "research",
        "--subject",
        "/projects/board",
        "--title",
        "Research",
        "--body",
        "r\n",
    ]);
    let (admitted, _) = shown(
        &board,
        &["--subject", "/projects/board", "--kind", "research"],
    );
    assert_eq!(
        (&admitted["title"], &admitted["role"]),
        (&json!("Research"), &Value::Null)
    );
    board.handoff(&flags(&lead("Lead", "l\n")));
    let refused = board.refusal("handoff.show", &["--subject", "/projects/lead"]);
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains("board handoff show --subject /projects/lead` again with --role lead"),
        "{hint}"
    );
}
