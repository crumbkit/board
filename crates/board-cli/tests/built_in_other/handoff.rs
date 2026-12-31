//! The handoff plugin's starlark code through the binary, in a board that
//! commits each put: what `write` fills, where it stores a record and
//! which records it supersedes, what `show` and `list` read back across
//! mounts, and each refusal beside its admitted twin.

use super::*;

mod found;

/// A board that enables handoff, holds a lead project and commits each
/// put.
fn board() -> Fixture {
    let board = Fixture::enabling(&["handoff"]);
    board
        .write("projects/lead.md", "# Lead\n")
        .write("projects/board.md", "# Board\n")
        .write("tasks/fix.md", "# Fix\n");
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

/// The flags of a lead handoff about `/projects/lead.md` titled `title`.
fn lead(title: &str, body: &str) -> Vec<String> {
    about("/projects/lead.md", title, body)
}

/// The flags of a lead handoff about `subject` titled `title`.
fn about(subject: &str, title: &str, body: &str) -> Vec<String> {
    [
        "--kind",
        "handoff",
        "--subject",
        subject,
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

/// `owned` with `--supersedes` and each of `paths` after it.
fn superseding(mut owned: Vec<String>, paths: &[&Value]) -> Vec<String> {
    for path in paths {
        owned.extend(["--supersedes".to_owned(), path.as_str().unwrap().to_owned()]);
    }
    owned
}

/// The paths of the current lead handoffs `list --subject subject` gives.
fn current(board: &Fixture, subject: &str) -> Vec<String> {
    let listed = board.call("handoff.list", &["--subject", subject, "--role", "lead"]);
    let mut paths: Vec<String> = (listed["records"].as_array().unwrap().iter())
        .map(|row| row["path"].as_str().unwrap().to_owned())
        .collect();
    paths.sort_unstable();
    paths
}

fn sorted(paths: &[&Value]) -> Vec<String> {
    let mut paths: Vec<String> = (paths.iter())
        .map(|path| path.as_str().unwrap().to_owned())
        .collect();
    paths.sort_unstable();
    paths
}

#[test]
fn write_fills_what_it_knows_stores_the_record_under_handoffs_and_prints_the_path() {
    let board = board();
    let output = board.handoff(&flags(&lead(
        "Lead handoff",
        "# Lead handoff\n\nNext: land #440.\n",
    )));
    let path = output["path"].as_str().unwrap();
    assert!(
        path.starts_with("/handoffs/projects/lead/") && path.ends_with("Z-lead-handoff.md"),
        "{path}"
    );
    assert_eq!(
        (&output["superseded"], &output["warnings"]),
        (&json!([]), &json!([]))
    );
    assert_eq!(
        board.message().lines().next(),
        Some(format!("board put --batch {path}").as_str())
    );
    let front = board.front(path);
    let written = front["written"].as_str().unwrap();
    assert!(board_model::moment(written).is_some(), "{written}");
    assert_eq!(
        front,
        json!({
            "$type": "handoff/doc/v2",
            "title": "Lead handoff",
            "kind": "handoff",
            "subject": "/projects/lead.md",
            "role": "lead",
            "by": {"session": SESSION},
            "written": written,
            "status": "current",
        })
    );
    let text = board.read(path.trim_start_matches('/'));
    assert!(
        text.starts_with(
            "---\n$type: \"handoff/doc/v2\"\ntitle: \"Lead handoff\"\nkind: \"handoff\"\n\
             subject: \"/projects/lead.md\"\nrole: \"lead\"\nby: "
        ),
        "{text}"
    );
    assert!(
        text.ends_with("---\n# Lead handoff\n\nNext: land #440.\n"),
        "{text}"
    );
    assert_eq!(board.checked(path), codes(&[(path, None)]));
}

#[test]
fn the_session_board_session_names_fills_by_and_a_write_with_no_writer_warns() {
    let board = board();
    let given = lead("Named", "n\n");
    let arguments: Vec<&str> = ["--json", "call", "handoff.write"]
        .into_iter()
        .chain(flags(&given))
        .collect();
    let named = board.run_inheriting(&arguments, "", &[("BOARD_SESSION", "local_cd34")]);
    assert_eq!(named.code, 0, "{}", text(&named.stdout));
    let path = json(&named)["data"]["output"]["path"].clone();
    assert_eq!(
        board.front(path.as_str().unwrap())["by"],
        json!({"session": "local_cd34"})
    );
    // Claude Code outside the desktop app names its session by a bare id.
    let given = lead("Bare", "b\n");
    let arguments: Vec<&str> = ["--json", "call", "handoff.write"]
        .into_iter()
        .chain(flags(&given))
        .collect();
    let bare = board.run_inheriting(&arguments, "", &[("CLAUDE_CODE_SESSION_ID", "cd34-ef56")]);
    assert_eq!(bare.code, 0, "{}", text(&bare.stdout));
    let path = json(&bare)["data"]["output"]["path"].clone();
    assert_eq!(
        board.front(path.as_str().unwrap())["by"],
        json!({"session": "local_cd34-ef56"})
    );
    let unnamed = board.call("handoff.write", &flags(&lead("Unnamed", "u\n")));
    let warnings = unnamed["warnings"].as_array().unwrap();
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .starts_with("handoff::write::no_author:"),
        "{unnamed}"
    );
    assert_eq!(
        board.front(unnamed["path"].as_str().unwrap())["by"],
        json!({"agent": "unknown"})
    );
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
fn two_writes_that_name_nothing_both_stay_current_and_a_third_naming_both_supersedes_both() {
    let board = board();
    let first = board.handoff(&flags(&lead("First", "one\n")));
    let second = board.handoff(&flags(&lead("Second", "two\n")));
    assert_eq!(second["superseded"], json!([]));
    assert_eq!(
        current(&board, "/projects/lead.md"),
        sorted(&[&first["path"], &second["path"]])
    );
    let third = board.handoff(&flags(&superseding(
        lead("Third", "three\n"),
        &[&first["path"], &second["path"]],
    )));
    assert_eq!(third["superseded"], json!([first["path"], second["path"]]));
    // The new record and both marks are one commit.
    assert_eq!(
        board.message().lines().next(),
        Some("board put --batch (3 handoff/doc/v2)")
    );
    for old in [&first, &second] {
        let front = board.front(old["path"].as_str().unwrap());
        assert_eq!(
            (&front["status"], &front["superseded_by"]),
            (&json!("superseded"), &json!([third["path"]]))
        );
    }
    // The superseded record keeps its body byte for byte.
    let text = board.read(first["path"].as_str().unwrap().trim_start_matches('/'));
    assert!(text.ends_with("---\none\n"), "{text}");
    assert_eq!(
        current(&board, "/projects/lead.md"),
        sorted(&[&third["path"]])
    );
    let first_path = first["path"].as_str().unwrap();
    assert_eq!(board.checked(first_path), codes(&[(first_path, None)]));
}

#[test]
fn naming_a_superseded_record_again_is_admitted_and_appends_the_new_successor() {
    let board = board();
    let read = board.handoff(&flags(&lead("Read by both", "h\n")));
    let one = board.handoff(&flags(&superseding(lead("One", "1\n"), &[&read["path"]])));
    // A second lead read the same handoff before the first wrote; its write
    // names it too, and both successors stay current.
    let two = board.handoff(&flags(&superseding(lead("Two", "2\n"), &[&read["path"]])));
    assert_eq!(two["superseded"], json!([read["path"]]));
    let front = board.front(read["path"].as_str().unwrap());
    assert_eq!(
        (&front["status"], &front["superseded_by"]),
        (&json!("superseded"), &json!([one["path"], two["path"]]))
    );
    assert_eq!(
        current(&board, "/projects/lead.md"),
        sorted(&[&one["path"], &two["path"]])
    );
}

#[test]
fn writes_at_once_naming_one_record_are_refused_stale_or_written_and_their_reruns_add_each_successor()
 {
    let board = board();
    let read = board.handoff(&flags(&lead("Read by all", "h\n")));
    let (root, cache, path) = (
        board.board.workdir().to_owned(),
        board.cache.path().to_owned(),
        board.path.clone(),
    );
    let racer = |title: String| {
        let mut arguments = vec![
            "--json".to_owned(),
            "call".to_owned(),
            "handoff.write".to_owned(),
        ];
        arguments.extend(superseding(lead(&title, "r\n"), &[&read["path"]]));
        arguments.extend(["--session".to_owned(), SESSION.to_owned()]);
        arguments
    };
    let run = |arguments: &[String]| {
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        cached_with(&root, None, Some(&cache), &path, &[], &arguments, b"").0
    };
    let racers: Vec<Vec<String>> = (0..4).map(|n| racer(format!("Racer {n}"))).collect();
    let outputs: Vec<Output> = std::thread::scope(|scope| {
        let spawned: Vec<_> = (racers.iter())
            .map(|arguments| scope.spawn(|| run(arguments)))
            .collect();
        spawned
            .into_iter()
            .map(|racer| racer.join().unwrap())
            .collect()
    });
    let mut written = Vec::new();
    for (arguments, output) in racers.iter().zip(outputs) {
        let mut output = output;
        for _ in 0..racers.len() {
            if output.code == 0 {
                break;
            }
            // A racer whose put found the record changed wrote nothing and
            // is told to run the write again, which reads it afresh.
            let refused = json(&output);
            assert_eq!(
                (&refused["code"], &refused["fields"]["code"]),
                (
                    &json!("handoff::board::refused"),
                    &json!("board::put::stale")
                ),
                "{refused}"
            );
            let hint = refused["recovery"]["text"].as_str().unwrap();
            assert!(hint.contains("run the same command again"), "{hint}");
            output = run(arguments);
        }
        assert_eq!(output.code, 0, "{}", text(&output.stdout));
        written.push(json(&output)["data"]["output"]["path"].clone());
    }
    let front = board.front(read["path"].as_str().unwrap());
    let successors: Vec<&Value> = front["superseded_by"].as_array().unwrap().iter().collect();
    assert_eq!(
        sorted(&successors),
        sorted(&written.iter().collect::<Vec<_>>())
    );
    assert_eq!(
        current(&board, "/projects/lead.md"),
        sorted(&written.iter().collect::<Vec<_>>())
    );
}

#[test]
fn a_write_names_its_subject_as_given_and_a_file_subject_is_stored_without_its_extension() {
    let board = board();
    let written = board.handoff(&[
        "--kind",
        "research",
        "--subject",
        "/tasks/fix.md",
        "--title",
        "Why the fix",
        "--body",
        "r\n",
    ]);
    let path = written["path"].as_str().unwrap();
    assert!(path.starts_with("/handoffs/tasks/fix/"), "{path}");
    assert_eq!(board.front(path)["subject"], json!("/tasks/fix.md"));
    let report = board.json(&["refs", "/tasks/fix.md"]);
    let to: Vec<&str> = (report["data"][0]["to"].as_array().unwrap().iter())
        .map(|found| found["logical"].as_str().unwrap())
        .collect();
    assert_eq!(to, [path], "{report}");
}

#[test]
fn a_write_whose_path_is_taken_gets_the_next_free_suffix_and_one_whose_path_is_free_gets_none() {
    let board = board();
    // The name holds the second the write starts in, so the test takes the
    // path of each second the writes could start in.
    let now = std::time::SystemTime::now();
    let mut taken = Vec::new();
    for after in 0..120 {
        let at = board_model::utc_seconds(now + std::time::Duration::from_secs(after));
        let stem = format!(
            "handoffs/projects/lead/{}-taken",
            at.replace(['-', ':'], "")
        );
        board.write(&format!("{stem}.md"), "held\n");
        taken.push(stem);
    }
    board.committing();
    let write = |title: &str| {
        let written = board.handoff(&flags(&lead(title, "t\n")));
        written["path"].as_str().unwrap().to_owned()
    };
    let second = write("Taken");
    let stem = second.trim_start_matches('/').strip_suffix("-2.md");
    let stem = stem.unwrap_or_else(|| panic!("{second}"));
    assert!(taken.iter().any(|each| each == stem), "{second}");
    assert_eq!(board.read(&format!("{stem}.md")), "held\n");
    for stem in &taken {
        let two = format!("{stem}-2.md");
        if !board.board.workdir().join(&two).exists() {
            board.write(&two, "held\n");
        }
    }
    let third = write("Taken");
    assert!(third.ends_with("Z-taken-3.md"), "{third}");
    let free = write("Free");
    assert!(free.ends_with("Z-free.md"), "{free}");
    assert_eq!(current(&board, "/projects/lead.md").len(), 3);
}

#[test]
fn a_folder_and_the_boards_root_are_subjects_list_finds_their_handoffs_by() {
    let board = board();
    board.write("projects/garden/notes.md", "# Garden\n");
    board.committing();
    for (subject, under) in [
        ("/projects/garden", "/handoffs/projects/garden/"),
        ("/", "/handoffs/"),
    ] {
        let written = board.handoff(&flags(&about(subject, "Context", "c\n")));
        let path = written["path"].as_str().unwrap();
        let rest = path.strip_prefix(under).unwrap_or_else(|| panic!("{path}"));
        assert!(!rest.contains('/'), "{path}");
        assert_eq!(current(&board, subject), [path], "{subject}");
        let shown = board.call("handoff.show", &["--subject", subject, "--role", "lead"]);
        assert_eq!(shown["path"], json!(path));
    }
}

/// The path in [`notes`] of its lead handoff about its own
/// `/projects/lead.md`.
const NOTES_LEAD: &str = "handoffs/projects/lead/20261101T000000Z-notes-lead.md";

/// A typed handoff record about `subject` with `role`, written at
/// `written`, current.
fn typed(subject: &str, title: &str, role: Option<&str>, written: &str) -> String {
    let role = role.map_or_else(String::new, |role| format!("role: \"{role}\"\n"));
    format!(
        "---\n$type: \"handoff/doc/v2\"\ntitle: \"{title}\"\nkind: \"handoff\"\n\
         subject: \"{subject}\"\n{role}by: {{\"session\":\"local_cd34\"}}\n\
         written: \"{written}\"\nstatus: \"current\"\n---\n{title}\n"
    )
}

/// A second board that enables handoff and holds a current lead handoff
/// about its own `/projects/lead.md` at [`NOTES_LEAD`], committed.
fn notes() -> Fixture {
    let notes = board();
    notes.write(
        NOTES_LEAD,
        &typed(
            "/projects/lead.md",
            "Notes lead",
            Some("lead"),
            "2026-11-01T00:00:00Z",
        ),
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

#[test]
fn a_subject_in_a_mounted_board_is_written_under_handoffs_here_and_found_with_the_mounted_boards_own()
 {
    let notes = notes();
    let board = board();
    mounting(&board, &notes);
    let pin = board.read("repos/notes.json");
    let notes_head = notes.head();
    let subject = "/repos/notes/projects/lead.md";
    let written = board.handoff(&flags(&about(subject, "About the notes lead", "n\n")));
    let path = written["path"].as_str().unwrap();
    assert!(
        path.starts_with("/handoffs/repos/notes/projects/lead/"),
        "{path}"
    );
    // Nothing was written through the mount.
    assert_eq!(board.read("repos/notes.json"), pin);
    assert_eq!(notes.head(), notes_head);
    // The mounted board's own handoff names the same record from its own
    // root, so list finds both.
    let mounted = format!("/repos/notes/{NOTES_LEAD}");
    assert_eq!(
        current(&board, subject),
        sorted(&[&json!(mounted), &written["path"]])
    );
    // A write never reaches into a mount, so naming the mounted board's
    // record is refused whole, and naming this board's own is admitted.
    let head = board.head();
    let next = about(subject, "Next", "n\n");
    let refused = board.refusal(
        "handoff.write",
        &flags(&superseding(next.clone(), &[&json!(mounted)])),
    );
    assert_eq!(
        refused["fields"]["refusals"][0]["code"],
        json!("board::put::through_mount"),
        "{refused}"
    );
    assert_eq!(board.head(), head);
    let admitted = board.handoff(&flags(&superseding(next, &[&written["path"]])));
    assert_eq!(admitted["superseded"], json!([path]));
}

#[test]
fn a_mount_point_as_subject_is_written_under_handoffs_and_found_by_list() {
    let notes = notes();
    let board = board();
    mounting(&board, &notes);
    let written = board.handoff(&flags(&about("/repos/notes", "Notes board", "n\n")));
    let path = written["path"].as_str().unwrap();
    assert!(path.starts_with("/handoffs/repos/notes/"), "{path}");
    assert_eq!(current(&board, "/repos/notes"), [path]);
}

#[test]
fn a_subject_board_cannot_resolve_is_refused_and_writes_nothing_and_an_existing_one_is_written() {
    let board = board();
    let head = board.head();
    let refused = board.refusal(
        "handoff.write",
        &flags(&about("/projects/missing.md", "Missing", "m\n")),
    );
    assert_eq!(
        refused["code"],
        json!("handoff::board::refused"),
        "{refused}"
    );
    assert_eq!(board.head(), head);
    let admitted = board.handoff(&flags(&about("/projects/board.md", "Board", "b\n")));
    assert!(
        admitted["path"]
            .as_str()
            .unwrap()
            .starts_with("/handoffs/projects/board/")
    );
}

#[test]
fn supersedes_naming_no_handoff_is_refused_and_naming_one_is_admitted() {
    let board = board();
    let refused = board.refusal(
        "handoff.write",
        &flags(&superseding(
            lead("New", "n\n"),
            &[&json!("/projects/board.md")],
        )),
    );
    assert_eq!(
        (&refused["code"], &refused["fields"]["supersedes"]),
        (
            &json!("handoff::supersedes::not_a_record"),
            &json!("/projects/board.md")
        )
    );
    let old = board.handoff(&flags(&lead("Old", "o\n")));
    let admitted = board.handoff(&flags(&superseding(lead("New", "n\n"), &[&old["path"]])));
    assert_eq!(admitted["superseded"], json!([old["path"]]));
}

#[test]
fn a_write_with_no_kind_subject_or_title_is_refused_with_the_smallest_valid_command() {
    let board = board();
    let refused = board.refusal("handoff.write", &["--body", "x\n"]);
    assert_eq!(refused["code"], json!("handoff::write::incomplete"));
    assert_eq!(
        refused["fields"]["missing"],
        json!(["kind", "subject", "title"])
    );
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains("board call handoff.write --kind handoff"),
        "{hint}"
    );
    let mut role_state = lead("State", "s\n");
    role_state[1] = "role-state".to_owned();
    role_state.drain(4..6);
    let roleless = board.refusal("handoff.write", &flags(&role_state));
    assert_eq!(roleless["code"], json!("handoff::write::no_role"));
    let admitted = board.handoff(&flags(&lead("Complete", "c\n")));
    assert!(admitted["path"].is_string());
}

#[test]
fn a_body_that_opens_with_frontmatter_is_refused_and_one_that_opens_with_a_heading_is_written() {
    let board = board();
    let head = board.head();
    let refused = board.refusal(
        "handoff.write",
        &flags(&lead("Fronted", "---\nstatus: done\n---\n# Body\n")),
    );
    assert_eq!(refused["code"], json!("handoff::write::body_frontmatter"));
    assert_eq!(board.head(), head);
    let admitted = board.handoff(&flags(&lead("Fronted", "# Body\n\n---\n")));
    let path = admitted["path"].as_str().unwrap();
    assert!(
        board
            .read(path.trim_start_matches('/'))
            .ends_with("---\n# Body\n\n---\n")
    );
}

#[test]
fn a_handoff_over_8000_bytes_is_written_with_a_warning_naming_the_budget_rule() {
    let board = board();
    let long = "é".repeat(4_000);
    let written = board.handoff(&flags(&lead("Long", &long)));
    let warnings = written["warnings"].as_array().unwrap();
    let warning = warnings[0].as_str().unwrap();
    assert!(
        warning.starts_with("handoff::write::over_budget:")
            && warning.contains("/rules/handoff/lead-handoff-budget"),
        "{written}"
    );
    let short = board.handoff(&flags(&lead("Short", "s\n")));
    assert_eq!(short["warnings"], json!([]));
}

/// `board --json call handoff.show` with `flags`: its output.
fn shown(board: &Fixture, flags: &[&str]) -> Value {
    board.call("handoff.show", flags)
}

#[test]
fn show_prints_the_newest_current_record_and_lists_every_other_current_one_without_a_warning() {
    let notes = board();
    notes.write(
        "handoffs/projects/lead/20261104T000000Z-notes.md",
        &typed("/projects/lead.md", "Notes", None, "2026-11-04T00:00:00Z"),
    );
    notes.committing();
    let board = board();
    board
        .write(
            "handoffs/projects/lead/20261101T000000Z-plain.md",
            &typed("/projects/lead.md", "Plain", None, "2026-11-01T00:00:00Z"),
        )
        .write(
            "handoffs/projects/lead/20261102T000000Z-later.md",
            &typed("/projects/lead.md", "Later", None, "2026-11-02T00:00:00Z"),
        )
        .write(
            "handoffs/projects/lead/20261103T000000Z-worker.md",
            &typed(
                "/projects/lead.md",
                "Worker",
                Some("worker"),
                "2026-11-03T00:00:00Z",
            ),
        );
    mounting(&board, &notes);
    let arguments = [
        "--json",
        "call",
        "handoff.show",
        "--subject",
        "/projects/lead.md",
    ];
    let output = board.run(&arguments);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    assert!(text(&output.stderr).is_empty(), "{}", text(&output.stderr));
    let newest = json(&output)["data"]["output"].clone();
    // Two role-less records are current, which is normal: show prints the
    // newer and lists the older. The mounted board's record names its own
    // /projects/lead.md, so it is about another record.
    assert_eq!(
        (&newest["path"], &newest["also_current"], &newest["body"]),
        (
            &json!("/handoffs/projects/lead/20261102T000000Z-later.md"),
            &json!(["/handoffs/projects/lead/20261101T000000Z-plain.md"]),
            &json!("Later\n")
        )
    );
    let worker = shown_role(&board, "worker");
    assert_eq!(
        worker["path"],
        json!("/handoffs/projects/lead/20261103T000000Z-worker.md")
    );
    let mounted = shown(&board, &["--subject", "/repos/notes/projects/lead.md"]);
    assert_eq!(
        (&mounted["path"], &mounted["subject"]),
        (
            &json!("/repos/notes/handoffs/projects/lead/20261104T000000Z-notes.md"),
            &json!("/repos/notes/projects/lead.md")
        )
    );
}

fn shown_role(board: &Fixture, role: &str) -> Value {
    shown(board, &["--subject", "/projects/lead.md", "--role", role])
}

#[test]
fn show_without_a_role_refuses_when_no_role_less_record_is_current_and_names_the_roles() {
    let board = board();
    board.handoff(&flags(&lead("Lead", "l\n")));
    let mut worker = lead("Worker", "w\n");
    worker[5] = "worker".to_owned();
    board.handoff(&flags(&worker));
    let refused = board.refusal("handoff.show", &["--subject", "/projects/lead.md"]);
    assert_eq!(refused["code"], json!("handoff::show::none"));
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(hint.contains("`--role=lead`"), "{hint}");
    assert!(hint.contains("`--role=worker`"), "{hint}");
    assert_eq!(shown_role(&board, "lead")["title"], json!("Lead"));
}

#[test]
fn show_refuses_when_no_handoff_matches_at_all_with_the_list_command_and_prints_one_once_written() {
    let board = board();
    let board_handoff = board.handoff(&flags(&about("/projects/board.md", "Other", "o\n")));
    for (more, named, flag) in [
        (vec![], "", ""),
        (vec!["--role", "lead"], " and the role lead", " --role=lead"),
    ] {
        let asked = [&["--subject", "/projects/lead.md"], more.as_slice()].concat();
        let refused = board.refusal("handoff.show", &asked);
        assert_eq!(
            (&refused["code"], &refused["message"]),
            (
                &json!("handoff::show::none"),
                &json!(format!(
                    "no current handoff record has the subject /projects/lead.md{named}"
                ))
            )
        );
        assert_eq!(
            (&refused["fields"]["subject"], &refused["fields"]["kind"]),
            (&json!("/projects/lead.md"), &json!("handoff"))
        );
        assert_eq!(
            refused["recovery"]["text"],
            json!(format!(
                "run `board call handoff.list --subject /projects/lead.md{flag} --all` to see \
                 every record"
            ))
        );
    }
    let written = board.handoff(&flags(&superseding(
        lead("Lead", "l\n"),
        &[&board_handoff["path"]],
    )));
    assert_eq!(shown_role(&board, "lead")["path"], written["path"]);
}

#[test]
fn show_of_a_role_state_hints_a_command_that_names_the_kind_and_list_all_adds_the_superseded() {
    let board = board();
    let state = |title: &str, more: &[&str]| {
        let mut given = vec![
            "--kind",
            "role-state",
            "--subject",
            "/projects/lead.md",
            "--role",
            "orchestrator",
            "--title",
            title,
            "--body",
            "o\n",
        ];
        given.extend(more);
        board.handoff(&given)
    };
    let first = state("First state", &[]);
    let first_path = first["path"].as_str().unwrap().to_owned();
    state("Orchestrator state", &["--supersedes", &first_path]);
    let refused = board.refusal(
        "handoff.show",
        &["--subject", "/projects/lead.md", "--kind", "role-state"],
    );
    assert_eq!(refused["code"], json!("handoff::show::none"));
    let hint = refused["recovery"]["text"].as_str().unwrap();
    assert!(
        hint.contains(
            "board call handoff.show --subject /projects/lead.md --kind=role-state` again with `--role=orchestrator`"
        ),
        "{hint}"
    );
    let admitted = shown(
        &board,
        &[
            "--subject",
            "/projects/lead.md",
            "--kind",
            "role-state",
            "--role",
            "orchestrator",
        ],
    );
    assert_eq!(
        (&admitted["title"], &admitted["also_current"]),
        (&json!("Orchestrator state"), &json!([]))
    );
    let listed = board.call("handoff.list", &["--kind", "role-state"]);
    assert_eq!(listed["records"].as_array().unwrap().len(), 1, "{listed}");
    let all = board.call("handoff.list", &["--kind", "role-state", "--all"]);
    let rows = all["records"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{all}");
    let old = rows
        .iter()
        .find(|row| row["path"] == json!(first_path))
        .unwrap();
    assert_eq!(old["status"], json!("superseded"));
}

#[test]
fn list_without_a_subject_lists_every_current_record_in_the_board_and_its_mounts() {
    let notes = notes();
    let board = board();
    mounting(&board, &notes);
    let own = board.handoff(&flags(&lead("Own", "o\n")));
    let listed = board.call("handoff.list", &[]);
    let paths: Vec<&Value> = (listed["records"].as_array().unwrap().iter())
        .map(|row| &row["path"])
        .collect();
    assert_eq!(
        sorted(&paths),
        sorted(&[&own["path"], &json!(format!("/repos/notes/{NOTES_LEAD}"))])
    );
}
