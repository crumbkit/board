//! Which records `list` and `show` find for a subject: both spellings of
//! one subject, a subject that is gone, a mounted board's records by paths
//! that work in the calling board, and good records beside invalid ones.

use super::*;

/// The output of `handoff.list` with `flags`.
fn listed(board: &Fixture, flags: &[&str]) -> Value {
    board.call("handoff.list", flags)
}

/// The paths of `output`'s records, sorted.
fn paths(output: &Value) -> Vec<String> {
    let paths: Vec<&Value> = (output["records"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    sorted(&paths)
}

/// `record`, a typed handoff's text, marked superseded by `by`.
fn marked(record: &str, by: &str) -> String {
    record.replace(
        "status: \"current\"\n",
        &format!("status: \"superseded\"\nsuperseded_by: [\"{by}\"]\n"),
    )
}

#[test]
fn list_gives_a_mounted_records_subject_and_successors_as_paths_that_work_in_the_calling_board() {
    let notes = notes();
    let old = "handoffs/projects/lead/20261031T000000Z-old.md";
    let about_lead = typed(
        "/projects/lead.md",
        "Old",
        Some("lead"),
        "2026-10-31T00:00:00Z",
    );
    let root = "handoffs/20261102T000000Z-root.md";
    notes
        .write(old, &marked(&about_lead, &format!("/{NOTES_LEAD}")))
        .write(
            root,
            &typed("/", "Root", Some("lead"), "2026-11-02T00:00:00Z"),
        );
    notes.committing();
    let board = board();
    mounting(&board, &notes);
    let own = board.handoff(&flags(&about("/", "Own root", "o\n")));
    let all = listed(&board, &["--all"]);
    let row = |path: &str| {
        let rows = all["records"].as_array().unwrap();
        let found = rows.iter().find(|row| row["path"] == json!(path));
        found.unwrap_or_else(|| panic!("{path} in {all}")).clone()
    };
    let mounted = |path: &str| format!("/repos/notes/{path}");
    for (path, subject) in [
        (own["path"].as_str().unwrap().to_owned(), "/"),
        (mounted(root), "/repos/notes"),
        (mounted(NOTES_LEAD), "/repos/notes/projects/lead.md"),
        (mounted(old), "/repos/notes/projects/lead.md"),
    ] {
        assert_eq!(row(&path)["subject"], json!(subject), "{path}");
        // The subject a row gives finds the row again.
        let again = listed(&board, &["--subject", subject, "--all"]);
        assert!(paths(&again).contains(&path), "{subject}: {again}");
    }
    assert_eq!(
        row(&mounted(old))["superseded_by"],
        json!([mounted(NOTES_LEAD)])
    );
    let shown = shown(&board, &["--subject", "/repos/notes", "--role", "lead"]);
    assert_eq!(
        (&shown["path"], &shown["subject"]),
        (&json!(mounted(root)), &json!("/repos/notes"))
    );
}

#[test]
fn a_record_and_the_folder_beside_it_are_one_subject_before_and_after_the_folder_exists() {
    let board = Fixture::enabling(&["handoff", "projects"]);
    board.committing();
    board.call("projects.new", &["--name", "garden", "--title", "Garden"]);
    let (folder, record) = ("/projects/garden", "/projects/garden.md");
    let first = board.handoff(&flags(&about(record, "First", "1\n")));
    // No folder is there yet: the path without its extension names the
    // record, and a write stores the path that resolves.
    let second = board.handoff(&flags(&about(folder, "Second", "2\n")));
    let path = second["path"].as_str().unwrap();
    assert_eq!(board.front(path)["subject"], json!(record));
    assert_eq!(board.checked(path), codes(&[(path, None)]));
    let both = sorted(&[&first["path"], &second["path"]]);
    for subject in [folder, record] {
        assert_eq!(current(&board, subject), both, "{subject}");
    }
    board.write("projects/garden/notes.md", "# Notes\n");
    let third = board.handoff(&flags(&superseding(
        about(folder, "Third", "3\n"),
        &[&first["path"], &second["path"]],
    )));
    for subject in [folder, record] {
        assert_eq!(current(&board, subject), sorted(&[&third["path"]]));
        let shown = shown(&board, &["--subject", subject, "--role", "lead"]);
        assert_eq!(shown["path"], third["path"], "{subject}");
    }
}

#[test]
fn a_handoff_that_names_the_folder_and_one_that_names_the_file_are_both_found_by_either_path() {
    let board = board();
    let folder = "handoffs/projects/lead/20261101T000000Z-folder.md";
    let file = "handoffs/projects/lead/20261102T000000Z-file.md";
    let lead = Some("lead");
    board
        .write("projects/lead/notes.md", "# Notes\n")
        .write(
            folder,
            &typed("/projects/lead", "Folder", lead, "2026-11-01T00:00:00Z"),
        )
        .write(
            file,
            &typed("/projects/lead.md", "File", lead, "2026-11-02T00:00:00Z"),
        )
        .write(
            "handoffs/projects/leader/20261102T000000Z-other.md",
            &typed("/projects/board.md", "Other", lead, "2026-11-02T00:00:00Z"),
        );
    board.committing();
    let both = [format!("/{folder}"), format!("/{file}")];
    for subject in ["/projects/lead", "/projects/lead.md"] {
        assert_eq!(current(&board, subject), both, "{subject}");
    }
}

#[test]
fn each_spelling_of_a_file_or_a_folder_is_written_as_the_one_that_is_there_and_a_missing_one_is_refused()
 {
    let board = board();
    board.write("projects/garden/notes.md", "# Notes\n");
    board.committing();
    for (spellings, stored) in [
        // Markdown with no `$type` and no folder beside it.
        (
            ["/projects/lead", "/projects/lead.md", "/projects/lead.json"],
            "/projects/lead.md",
        ),
        // A folder with no file beside it.
        (
            [
                "/projects/garden",
                "/projects/garden.md",
                "/projects/garden.json",
            ],
            "/projects/garden",
        ),
    ] {
        let written = spellings.map(|subject| {
            let written = board.handoff(&flags(&about(subject, "Spelled", "s\n")));
            let path = written["path"].as_str().unwrap();
            assert_eq!(board.front(path)["subject"], json!(stored), "{subject}");
            written["path"].clone()
        });
        for subject in spellings {
            assert_eq!(
                current(&board, subject),
                sorted(&written.iter().collect::<Vec<_>>()),
                "{subject}"
            );
        }
    }
    let head = board.head();
    for missing in ["/projects/missing", "/projects/missing.md"] {
        let refused = board.refusal("handoff.write", &flags(&about(missing, "Missing", "m\n")));
        assert_eq!(
            (&refused["code"], &refused["fields"]["code"]),
            (
                &json!("handoff::board::refused"),
                &json!("board::path::not_found")
            )
        );
    }
    assert_eq!(board.head(), head);
}

#[test]
fn a_deleted_subject_still_lists_its_handoffs_and_one_no_handoff_names_is_refused() {
    let board = board();
    let written = board.handoff(&flags(&about("/tasks/fix.md", "Fix", "f\n")));
    let removed = board.run(&["rm", "/tasks/fix.md", "--leave-dangling"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    assert_eq!(
        current(&board, "/tasks/fix.md"),
        sorted(&[&written["path"]])
    );
    let refused = board.refusal("handoff.list", &["--subject", "/tasks/never.md"]);
    assert_eq!(
        refused["fields"]["code"],
        json!("board::path::not_found"),
        "{refused}"
    );
}

#[test]
fn a_handoff_that_names_the_subject_through_another_mount_is_found_too() {
    let notes = notes();
    let crew = board();
    mount(&crew, "repos/inner.json", &notes.board, notes.head());
    let through = "handoffs/repos/inner/projects/lead/20261103T000000Z-crew.md";
    crew.write(
        through,
        &typed(
            "/repos/inner/projects/lead.md",
            "Crew",
            Some("lead"),
            "2026-11-03T00:00:00Z",
        ),
    );
    crew.committing();
    let board = board();
    mounting(&board, &notes);
    mount(&board, "repos/crew.json", &crew.board, crew.head());
    board.committing();
    let both = [
        format!("/repos/crew/{through}"),
        format!("/repos/notes/{NOTES_LEAD}"),
    ];
    for subject in [
        "/repos/notes/projects/lead.md",
        "/repos/notes/projects/lead",
        "/repos/crew/repos/inner/projects/lead.md",
    ] {
        assert_eq!(current(&board, subject), both, "{subject}");
    }
}

#[test]
fn an_invalid_handoff_here_or_in_a_mounted_board_is_named_and_hides_no_good_one() {
    let good = typed(
        "/projects/lead.md",
        "Good",
        Some("lead"),
        "2026-11-01T00:00:00Z",
    );
    let invalid = [
        (
            "no-subject",
            good.replace("subject: \"/projects/lead.md\"\n", ""),
        ),
        ("no-title", good.replace("title: \"Good\"\n", "")),
        (
            "no-written",
            good.replace("written: \"2026-11-01T00:00:00Z\"\n", ""),
        ),
        (
            "one-successor",
            good.replace(
                "status: \"current\"\n",
                "status: \"superseded\"\nsuperseded_by: \"/projects/lead.md\"\n",
            ),
        ),
    ];
    let notes = notes();
    let board = board();
    let mut named = Vec::new();
    for (name, text) in &invalid {
        assert_ne!(text, &good, "{name}");
        let file = format!("handoffs/projects/lead/{name}.md");
        notes.write(&file, text);
        board.write(&file, text);
        for root in ["", "/repos/notes"] {
            named.push(json!({"path": format!("{root}/{file}"), "code": "board::record::invalid"}));
        }
    }
    named.sort_by_key(|each| each["path"].as_str().unwrap().to_owned());
    notes.committing();
    mounting(&board, &notes);
    let own = board.handoff(&flags(&lead("Own", "o\n")));
    let mounted = json!(format!("/repos/notes/{NOTES_LEAD}"));
    for (flags, found) in [
        (vec![], sorted(&[&own["path"], &mounted])),
        (vec!["--all"], sorted(&[&own["path"], &mounted])),
        (
            vec!["--subject", "/projects/lead.md", "--kind", "handoff"],
            sorted(&[&own["path"]]),
        ),
    ] {
        let output = listed(&board, &flags);
        assert_eq!(paths(&output), found, "{flags:?}");
        assert_eq!(output["unreadable"], json!(named), "{flags:?}");
    }
    let shown = shown_role(&board, "lead");
    assert_eq!(
        (&shown["path"], &shown["unreadable"]),
        (&own["path"], &json!(named))
    );
}

#[test]
fn a_board_of_valid_handoffs_names_none_unreadable_and_orders_fractions_of_a_second() {
    let board = board();
    let earlier = "handoffs/projects/lead/b.md";
    let later = "handoffs/projects/lead/a.md";
    board
        .write(
            earlier,
            &typed("/projects/lead.md", "Earlier", None, "2026-11-01T00:00:00Z"),
        )
        .write(
            later,
            &typed("/projects/lead.md", "Later", None, "2026-11-01T00:00:00.5Z"),
        );
    board.committing();
    assert_eq!(listed(&board, &[])["unreadable"], json!([]));
    let shown = shown(&board, &["--subject", "/projects/lead.md"]);
    assert_eq!(
        (
            &shown["title"],
            &shown["also_current"],
            &shown["unreadable"]
        ),
        (&json!("Later"), &json!([format!("/{earlier}")]), &json!([]))
    );
}
