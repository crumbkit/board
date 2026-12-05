//! The preferences plugin through the binary: which board's preferences a
//! session loads from a directory the personal board holds, one another
//! board holds, one a mount of the personal board holds and one no board
//! holds; what `write` writes and each refusal beside an admitted twin,
//! with nothing written; and `migrate`'s dry run, its refusal and its
//! write.

use std::path::PathBuf;

use super::*;

/// The name the plugin shows for the second board, by its directory.
const TEAM: &str = "team";
/// The personal board's id, which `when.board` names it by.
const HOME_ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
/// The second board's id.
const TEAM_ID: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

/// `when.board` naming the board whose id is `id`, as frontmatter lines.
fn on_board(id: &str) -> String {
    format!("when:\n  board: [{id}]\n")
}

/// Gives the board at `directory` the id `id` in its settings, keeping the
/// plugins it enables.
#[expect(
    clippy::disallowed_methods,
    reason = "the settings are rewritten in place, as `board upgrade apply` writes an id"
)]
fn identify(directory: &Path, id: &str) {
    let file = directory.join(".board/board.json");
    let mut config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    config["min_board"] = json!({"board_id": id});
    std::fs::write(file, config.to_string()).unwrap();
}

/// The personal board and a second board in a directory named [`TEAM`],
/// both enabling the preferences plugin, both listed in the known boards
/// file, with the second board's directory.
fn boards() -> (Personal, tempfile::TempDir, PathBuf) {
    let personal = Personal::enabling(&["preferences"]);
    let parent = tempfile::tempdir().unwrap();
    let team = parent.path().join(TEAM);
    init(&team);
    put(
        &team,
        ".board/board.json",
        r#"{"$type": "board/config/v1", "commit_on_put": false}"#,
    );
    let known = json!({
        "boards": [personal.board.path(), team.display().to_string()],
        "personal": personal.board.path(),
    });
    personal
        .xdg
        .write("board/config.json", Item::File(&known.to_string()));
    personal.enable(&team, &["preferences"]);
    identify(personal.board.workdir(), HOME_ID);
    identify(&team, TEAM_ID);
    (personal, parent, team)
}

/// A new git repository at `directory`.
#[expect(
    clippy::disallowed_methods,
    reason = "the second board needs a directory of a fixed name, which a Scenario cannot give"
)]
fn init(directory: &Path) {
    std::fs::create_dir_all(directory).unwrap();
    let done = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

/// A typed preference named `name`, with `extra` frontmatter lines.
fn preference(name: &str, extra: &str) -> String {
    format!(
        "---\n$type: preferences/preference/v1\nname: {name}\ndescription: Rule {name}.\n{extra}date: 2026-11-29\n---\n\nThe full text of {name}.\n"
    )
}

/// A preference as the home script wrote it, with `scope`.
fn legacy(name: &str, scope: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Rule {name}.\nscope: {scope}\ndate: 2026-11-22\n---\n\nWhy {name}.\n"
    )
}

/// Writes `text` at `path` under `directory`, a board no Scenario holds.
#[expect(
    clippy::disallowed_methods,
    reason = "the second board is in a directory of a fixed name, which a Scenario cannot give"
)]
fn put(directory: &Path, path: &str, text: &str) {
    let file = directory.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

impl Personal {
    /// `board --json [--personal] call preferences.<capability>` in
    /// `directory` with `input` on stdin, its exit code and its document.
    fn preferences(
        &self,
        directory: &Path,
        personal: bool,
        capability: &str,
        input: &Value,
    ) -> (u8, Value) {
        let target = format!("preferences.{capability}");
        let mut arguments = vec!["--json"];
        if personal {
            arguments.push("--personal");
        }
        arguments.extend(["call", &target, "--stdin"]);
        let ran = self.run_at(directory, &arguments, &input.to_string());
        (ran.code, json(&ran))
    }

    /// Runs `board` in `directory` as [`Personal::run_in`] does, with
    /// `directory` as the caller's directory, as the binary names the
    /// directory it was started in.
    fn run_at(&self, directory: &Path, arguments: &[&str], stdin: &str) -> Output {
        let context = Context {
            start: directory.to_path_buf(),
            home: None,
            cache: Some(self.cache.path().to_path_buf()),
            plugins: None,
            boards: Some(self.xdg.workdir().join("board/config.json")),
            signer: Some(self.signer.program().into_os_string()),
            allowed_signers: Some(self.signer.allowed()),
            attention_allowed_signers: Some(self.signer.allowed()),
            signed_rounds: None,
            environment: board_plugin::Environment {
                path: Some("/usr/bin:/bin".into()),
                caller: Some(directory.as_os_str().to_owned()),
                ..board_plugin::Environment::default()
            },
            complete: None,
            terminal: false,
            browser: None,
            binary: None,
            cursor: None,
            built_in: board_plugins::BUILT_IN,
        };
        let arguments = std::iter::once(BINARY_NAME)
            .chain(arguments.iter().copied())
            .map(OsString::from);
        run(
            arguments,
            &context,
            &mut stdin.as_bytes(),
            &mut Ran::default(),
        )
    }

    /// The output of a call that answers.
    fn answered(&self, directory: &Path, capability: &str, input: &Value) -> Value {
        let (code, document) = self.preferences(directory, false, capability, input);
        assert_eq!(code, 0, "{document}");
        document["data"]["output"].clone()
    }
}

/// Each listed row's name, and the board that holds it.
fn shown(output: &Value) -> Vec<(String, String)> {
    (output["shown"].as_array().unwrap().iter())
        .map(|row| {
            (
                row["name"].as_str().unwrap().to_owned(),
                row["board"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
    (rows.iter())
        .map(|(name, board)| ((*name).to_owned(), (*board).to_owned()))
        .collect()
}

#[test]
fn a_session_loads_the_preferences_of_the_board_that_holds_its_directory_and_the_personal_board_s_unconditioned_ones()
 {
    let (personal, _parent, team) = boards();
    personal
        .write("preferences/a-all.md", &preference("a-all", ""))
        .write(
            "preferences/b-personal.md",
            &preference("b-personal", &on_board(HOME_ID)),
        )
        .write("preferences/old.md", &legacy("old", "all"));
    put(
        &team,
        "preferences/c-team.md",
        &preference("c-team", &on_board(TEAM_ID)),
    );
    put(
        &team,
        "preferences/d-other.md",
        &preference("d-other", &on_board(HOME_ID)),
    );

    let at_home = personal.answered(personal.board.workdir(), "load", &json!({}));
    assert_eq!(at_home["facets"]["board"], HOME_ID);
    assert_eq!(at_home["facets"]["name"], "personal");
    assert_eq!(
        shown(&at_home),
        rows(&[("a-all", "personal"), ("b-personal", "personal")])
    );
    assert_eq!(
        at_home["skipped"],
        json!([{"board": "personal", "path": "/preferences/old.md", "code": "preferences::record::untyped"}])
    );
    let text = at_home["text"].as_str().unwrap();
    assert!(
        text.contains("\n- a-all: Rule a-all.\n- b-personal: Rule b-personal.\n"),
        "{text}"
    );
    assert!(
        text.contains("1 file is in /preferences without being a typed preference"),
        "{text}"
    );

    let in_team = personal.answered(&team, "load", &json!({}));
    assert_eq!(in_team["facets"]["board"], TEAM_ID);
    assert_eq!(in_team["facets"]["name"], TEAM);
    assert_eq!(
        shown(&in_team),
        rows(&[("a-all", "personal"), ("c-team", TEAM)])
    );
    let text = in_team["text"].as_str().unwrap();
    assert!(
        text.contains("- a-all (personal): Rule a-all.\n- c-team: Rule c-team.\n"),
        "{text}"
    );
    assert_eq!(in_team["unread"], json!([]));
    assert!(!text.contains("preferences are missing"), "{text}");
}

/// The known boards file names a personal board that cannot be opened, so
/// a session in the second board gets its own board's preferences and a
/// line saying the personal board's are missing, with Board's code.
#[test]
fn a_session_whose_personal_board_cannot_be_opened_is_told_that_board_s_preferences_are_missing() {
    let (personal, parent, team) = boards();
    personal.write("preferences/a-all.md", &preference("a-all", ""));
    put(
        &team,
        "preferences/c-team.md",
        &preference("c-team", &on_board(TEAM_ID)),
    );
    let gone = parent.path().join("gone");
    let known = json!({
        "boards": [team.display().to_string()],
        "personal": gone.display().to_string(),
    });
    personal
        .xdg
        .write("board/config.json", Item::File(&known.to_string()));
    let output = personal.answered(&team, "load", &json!({}));
    assert_eq!(shown(&output), rows(&[("c-team", TEAM)]));
    assert_eq!(output["unread"][0]["board"], "personal", "{output}");
    let code = output["unread"][0]["code"].as_str().unwrap();
    let text = output["text"].as_str().unwrap();
    assert!(
        text.contains(&format!(
            "The personal board's preferences are missing from this block, because it could not \
             be read ({code}); `board --personal preferences load` shows why: "
        )),
        "{text}"
    );
}

#[test]
fn a_directory_in_no_board_is_refused_and_with_personal_loads_only_the_preferences_that_name_no_board()
 {
    let (personal, _parent, _team) = boards();
    personal
        .write("preferences/a-all.md", &preference("a-all", ""))
        .write(
            "preferences/b-personal.md",
            &preference("b-personal", &on_board(HOME_ID)),
        );
    let nowhere = tempfile::tempdir().unwrap();
    let (code, refused) = personal.preferences(nowhere.path(), false, "load", &json!({}));
    assert_ne!(code, 0);
    assert_eq!(refused["code"], "board::config::not_found", "{refused}");
    let (code, document) = personal.preferences(nowhere.path(), true, "load", &json!({}));
    assert_eq!(code, 0, "{document}");
    let output = &document["data"]["output"];
    assert_eq!(
        output["facets"],
        json!({"name": null, "board": null, "repo": null, "org": null, "paths": []})
    );
    assert_eq!(shown(output), rows(&[("a-all", "personal")]));
    let text = output["text"].as_str().unwrap();
    assert!(text.contains("(no board holds this directory"), "{text}");
}

#[test]
fn a_repository_a_board_mounts_gives_its_path_and_remote_as_facets() {
    let (personal, _parent, _team) = boards();
    let library = Scenario::new();
    let commit = library.commit(&[("x.json", "1")]);
    library.write("docs/a.md", Item::File("a"));
    personal.write("repos/lib.json", &mount_of(&library.path(), commit));
    personal
        .write(
            "preferences/in-lib.md",
            &preference("in-lib", "when:\n  path: [/repos/lib]\n"),
        )
        .write(
            "preferences/in-docs.md",
            &preference("in-docs", "when:\n  path: [/repos/lib/docs]\n"),
        )
        .write(
            "preferences/elsewhere.md",
            &preference("elsewhere", "when:\n  path: [/notes]\n"),
        );
    let output = personal.answered(&library.workdir().join("docs"), "load", &json!({}));
    assert_eq!(output["facets"]["board"], HOME_ID);
    assert!(
        (output["facets"]["paths"].as_array().unwrap()).contains(&json!("/repos/lib/docs")),
        "{output}"
    );
    assert_eq!(
        shown(&output),
        rows(&[("in-docs", "personal"), ("in-lib", "personal")])
    );
}

#[test]
fn a_refinement_replaces_its_parent_where_it_applies_and_a_role_adds_its_own() {
    let (personal, _parent, team) = boards();
    personal
        .write("preferences/drafts.md", &preference("drafts", ""))
        .write(
            "preferences/drafts-home.md",
            &preference(
                "drafts-home",
                &format!("{}refines: /preferences/drafts.md\n", on_board(HOME_ID)),
            ),
        )
        .write(
            "preferences/lead.md",
            &preference("lead", "roles: [lead]\n"),
        )
        .write(
            "preferences/high.md",
            &preference("high", "priority: high\n"),
        );
    let home = personal.answered(personal.board.workdir(), "load", &json!({}));
    assert_eq!(
        shown(&home),
        rows(&[("high", "personal"), ("drafts-home", "personal")])
    );
    let lead = personal.answered(personal.board.workdir(), "load", &json!({"role": "lead"}));
    assert_eq!(
        shown(&lead),
        rows(&[
            ("lead", "personal"),
            ("high", "personal"),
            ("drafts-home", "personal")
        ])
    );
    let away = personal.answered(&team, "load", &json!({}));
    assert_eq!(
        shown(&away),
        rows(&[("high", "personal"), ("drafts", "personal")])
    );
    let short = personal.answered(personal.board.workdir(), "load", &json!({"max_count": 1}));
    assert_eq!(short["left_out"][0]["name"], "drafts-home");
    assert!(
        short["text"]
            .as_str()
            .unwrap()
            .contains("1 more preferences are not shown")
    );
}

#[test]
fn write_adds_a_preference_board_check_passes_and_a_correction_replaces_it() {
    let (personal, _parent, _team) = boards();
    let home = personal.board.workdir();
    let first = json!({"name": "no-drafts", "description": "Never hand the owner a draft pull request.", "text": "Mark it ready first.", "priority": "high", "everywhere": true});
    let written = personal.answered(home, "write", &first);
    assert_eq!(
        written,
        json!({"path": "/preferences/no-drafts.md", "name": "no-drafts", "replaced": null})
    );
    let checked =
        json(&personal.run(&["--json", "check", "--healthy", "/preferences/no-drafts.md"]));
    assert_eq!(checked["data"][0]["status"], "ok", "{checked}");
    let correction = json!({"name": "no-drafts-ever", "description": "Never hand the owner a draft pull request; mark it ready.", "text": "Mark it ready.", "everywhere": true});
    let replaced = personal.answered(home, "write", &correction);
    assert_eq!(replaced["replaced"], "no-drafts");
    let file = std::fs::read_to_string(home.join("preferences/no-drafts.md")).unwrap();
    assert!(
        file.contains("priority: high\n") && file.contains("Mark it ready.\n"),
        "{file}"
    );
    assert!(!home.join("preferences/no-drafts-ever.md").exists());
    let found = personal.answered(home, "find", &json!({"words": "draft pull request"}));
    assert_eq!(found["found"][0]["name"], "no-drafts");
    let named = json!({"name": "ready-reviews", "description": "Ask for review only on a ready pull request.", "text": "Ready first.", "replaces": "no-drafts", "everywhere": true});
    let replaced = personal.answered(home, "write", &named);
    assert_eq!(
        replaced,
        json!({"path": "/preferences/no-drafts.md", "name": "no-drafts", "replaced": "no-drafts"})
    );
    let file = std::fs::read_to_string(home.join("preferences/no-drafts.md")).unwrap();
    assert!(
        file.contains("description: \"Ask for review only on a ready pull request.\"\n"),
        "{file}"
    );
    assert!(!home.join("preferences/ready-reviews.md").exists());
}

#[test]
fn write_refuses_a_secret_a_near_subject_and_a_refinement_that_does_not_narrow_and_writes_nothing()
{
    let (personal, _parent, _team) = boards();
    let home = personal.board.workdir();
    personal.write(
        "preferences/pull-request-size.md",
        &preference("pull-request-size", &on_board(HOME_ID)).replace(
            "Rule pull-request-size.",
            "Keep every pull request small enough to review.",
        ),
    );
    let refused = |input: &Value, code: &str| {
        let (status, document) = personal.preferences(home, false, "write", input);
        assert_ne!(status, 0, "{document}");
        assert_eq!(document["code"], code, "{document}");
    };
    let unset = json!({"name": "unset", "description": "A rule.", "text": "Why."});
    refused(&unset, "preferences::write::where_unset");
    let (_, document) = personal.preferences(home, false, "write", &unset);
    assert!(
        document.to_string().contains(HOME_ID),
        "the hint names this board's id: {document}"
    );
    refused(
        &json!({"name": "by-name", "description": "A rule.", "text": "Why.", "when": {"board": ["personal"]}}),
        "board::plugin::bad_input",
    );
    refused(
        &json!({"name": "both", "description": "A rule.", "text": "Why.", "when": {"board": [HOME_ID]}, "everywhere": true}),
        "preferences::write::when_and_everywhere",
    );
    let titles = json!({"name": "pull-request-titles", "description": "Name every pull request by what it does.", "text": "Why.", "everywhere": true});
    refused(&titles, "preferences::write::near_duplicate");
    let mut leaky = json!({"name": "leaky", "description": "A rule.", "text": format!("token ghp_{}", "a".repeat(36)), "everywhere": true});
    refused(&leaky, "preferences::write::secret");
    let mut wider = json!({"name": "size-everywhere", "description": "Small reviews.", "text": "Why.", "refines": "/preferences/pull-request-size.md", "everywhere": true});
    refused(&wider, "preferences::write::not_narrower");
    refused(
        &json!({"name": "x", "description": "A rule.", "text": "Why.", "refines": "/preferences/missing.md", "everywhere": true}),
        "preferences::refines::not_found",
    );
    refused(
        &json!({"name": "x", "description": "A rule.", "text": "Why.", "replaces": "missing", "everywhere": true}),
        "preferences::replaces::not_found",
    );
    let mut multiline = json!({"name": "british-spelling", "description": "Spell each word the British way.\nAlways.", "text": "Why.", "everywhere": true});
    refused(&multiline, "preferences::write::multiline");
    let mut both_ways = json!({"name": "issue-labels", "description": "Label an issue by its area.", "text": "Why.", "replaces": "pull-request-size", "new": true, "everywhere": true});
    refused(&both_ways, "preferences::write::replaces_and_new");
    let listed: Vec<_> = std::fs::read_dir(home.join("preferences"))
        .unwrap()
        .collect();
    assert_eq!(listed.len(), 1);

    let mut new = titles;
    new["new"] = json!(true);
    personal.answered(home, "write", &new);
    multiline["description"] = json!("Spell each word the British way.");
    personal.answered(home, "write", &multiline);
    both_ways.as_object_mut().unwrap().remove("replaces");
    let added = personal.answered(home, "write", &both_ways);
    assert_eq!(added["replaced"], Value::Null);
    leaky["text"] = json!("Never print a token.");
    personal.answered(home, "write", &leaky);
    wider.as_object_mut().unwrap().remove("everywhere");
    wider["when"] = json!({"board": [HOME_ID], "repo": ["crumbkit/board"]});
    let narrower = personal.answered(home, "write", &wider);
    assert_eq!(narrower["path"], "/preferences/size-everywhere.md");
    let file = std::fs::read_to_string(home.join("preferences/size-everywhere.md")).unwrap();
    assert!(
        file.contains("refines: \"/preferences/pull-request-size.md\"\n"),
        "{file}"
    );
}

#[test]
fn migrate_lists_what_it_would_write_refuses_with_any_file_it_cannot_type_and_writes_every_file_at_once()
 {
    let (personal, _parent, team) = boards();
    let home = personal.board.workdir();
    personal
        .write("preferences/a-all.md", &legacy("a-all", "all"))
        .write(
            "preferences/b-personal.md",
            &legacy("b-personal", "personal"),
        )
        .write("preferences/c-studio.md", &legacy("c-studio", "studio"))
        .write(
            "preferences/d-roles.md",
            &legacy("d-roles", "all").replace("scope: all\n", "scope: all\nroles: [Not A Slug]\n"),
        )
        .write("preferences/typed.md", &preference("typed", ""));
    let before = std::fs::read_to_string(home.join("preferences/b-personal.md")).unwrap();
    let dry = personal.answered(home, "migrate", &json!({}));
    assert_eq!(dry["board"], "personal");
    assert_eq!(dry["applied"], false);
    assert_eq!(
        dry["files"],
        json!([
            {"path": "/preferences/a-all.md", "scope": "all", "becomes": "no when"},
            {"path": "/preferences/b-personal.md", "scope": "personal", "becomes": format!("when.board: [{HOME_ID}]")},
        ])
    );
    assert_eq!(dry["refused"][0]["path"], "/preferences/c-studio.md");
    assert_eq!(
        dry["refused"][1]["path"], "/preferences/d-roles.md",
        "{dry}"
    );
    assert!(
        (dry["refused"][1]["why"].as_str().unwrap()).contains("Board refuses it"),
        "{dry}"
    );
    assert_eq!(dry["typed"], 1);
    let (code, refused) = personal.preferences(home, false, "migrate", &json!({"yes": true}));
    assert_ne!(code, 0);
    assert_eq!(
        refused["code"], "preferences::migrate::refused",
        "{refused}"
    );
    assert_eq!(
        std::fs::read_to_string(home.join("preferences/b-personal.md")).unwrap(),
        before
    );

    personal
        .board
        .write("preferences/c-studio.md", Item::Deleted);
    personal
        .board
        .write("preferences/d-roles.md", Item::Deleted);
    put(&team, "preferences/c-studio.md", &legacy("c-studio", TEAM));
    let applied = personal.answered(home, "migrate", &json!({"yes": true}));
    assert_eq!(applied["applied"], true);
    let after = std::fs::read_to_string(home.join("preferences/b-personal.md")).unwrap();
    assert_eq!(
        after,
        format!(
            "---\n$type: preferences/preference/v1\nname: b-personal\ndescription: \"Rule b-personal.\"\ndate: 2026-11-22\nwhen:\n  board: [\"{HOME_ID}\"]\n---\n\nWhy b-personal.\n"
        )
    );
    let again = personal.answered(home, "migrate", &json!({}));
    assert_eq!(
        (again["files"].clone(), again["typed"].clone()),
        (json!([]), json!(3))
    );
    let loaded = personal.answered(home, "load", &json!({}));
    assert_eq!(
        shown(&loaded),
        rows(&[
            ("a-all", "personal"),
            ("b-personal", "personal"),
            ("typed", "personal")
        ])
    );
    let theirs = personal.answered(&team, "migrate", &json!({"yes": true}));
    assert_eq!(
        (theirs["board"].clone(), theirs["applied"].clone()),
        (json!(TEAM), json!(true))
    );
    let in_team = personal.answered(&team, "load", &json!({}));
    assert_eq!(
        shown(&in_team),
        rows(&[
            ("a-all", "personal"),
            ("c-studio", TEAM),
            ("typed", "personal")
        ])
    );
}

/// A file holding a line the standard layout has no place for is refused
/// in the dry run with that line, and `--yes` writes nothing. Without the
/// line, `--yes` rewrites each file in the bytes `write` renders for the
/// same preference, on the file's own date.
#[test]
fn migrate_refuses_a_line_the_layout_has_no_place_for_and_without_it_writes_what_write_renders() {
    let (personal, _parent, _team) = boards();
    let home = personal.board.workdir();
    let commented =
        legacy("e-comment", "all").replace("scope: all\n", "scope: all\n# until the review\n");
    personal
        .write(
            "preferences/b-personal.md",
            &legacy("b-personal", "personal"),
        )
        .write("preferences/e-comment.md", &commented);
    let dry = personal.answered(home, "migrate", &json!({}));
    assert_eq!(dry["refused"][0]["path"], "/preferences/e-comment.md");
    assert!(
        (dry["refused"][0]["why"].as_str().unwrap()).contains("line 5, `# until the review`"),
        "{dry}"
    );
    let (code, refused) = personal.preferences(home, false, "migrate", &json!({"yes": true}));
    assert_ne!(code, 0);
    assert!(
        (refused["message"].as_str().unwrap()).contains("/preferences/e-comment.md: line 5"),
        "{refused}"
    );
    assert_eq!(
        std::fs::read_to_string(home.join("preferences/b-personal.md")).unwrap(),
        legacy("b-personal", "personal")
    );

    personal.write("preferences/e-comment.md", &legacy("e-comment", "all"));
    let applied = personal.answered(home, "migrate", &json!({"yes": true}));
    assert_eq!(applied["applied"], true, "{applied}");
    let after = std::fs::read_to_string(home.join("preferences/b-personal.md")).unwrap();
    assert_eq!(
        after,
        format!(
            "---\n$type: preferences/preference/v1\nname: b-personal\ndescription: \"Rule b-personal.\"\ndate: 2026-11-22\nwhen:\n  board: [\"{HOME_ID}\"]\n---\n\nWhy b-personal.\n"
        )
    );
    // write renders the same bytes for the same preference, apart from the
    // date, which write sets to today.
    personal.answered(
        home,
        "write",
        &json!({"name": "b-personal", "description": "Rule b-personal.", "text": "Why b-personal.", "when": {"board": [HOME_ID]}}),
    );
    let rewritten = std::fs::read_to_string(home.join("preferences/b-personal.md")).unwrap();
    let date = |text: &str| {
        (text.lines())
            .find(|line| line.starts_with("date: "))
            .unwrap()
            .to_owned()
    };
    assert_eq!(after.replace(&date(&after), &date(&rewritten)), rewritten);
}

/// A board that holds no id matches no `when.board`, so its sessions get
/// only the preferences that name no board, and migrate refuses a scope
/// that names it. Once the board holds an id, both pass.
#[test]
fn a_board_that_holds_no_id_matches_no_when_board_and_migrate_refuses_a_scope_naming_it_until_it_holds_one()
 {
    let (personal, _parent, team) = boards();
    put(
        &team,
        ".board/board.json",
        r#"{"$type": "board/config/v1", "commit_on_put": false}"#,
    );
    personal.enable(&team, &["preferences"]);
    personal.write("preferences/a-all.md", &preference("a-all", ""));
    put(
        &team,
        "preferences/c-team.md",
        &preference("c-team", &on_board(TEAM_ID)),
    );
    put(&team, "preferences/d-legacy.md", &legacy("d-legacy", TEAM));
    let unnamed = personal.answered(&team, "load", &json!({}));
    assert_eq!(unnamed["facets"]["board"], Value::Null);
    assert_eq!(unnamed["facets"]["name"], TEAM);
    assert_eq!(shown(&unnamed), rows(&[("a-all", "personal")]));
    let text = unnamed["text"].as_str().unwrap();
    assert!(text.contains("which holds no board id"), "{text}");
    let dry = personal.answered(&team, "migrate", &json!({}));
    assert_eq!(
        dry["refused"][0]["path"], "/preferences/d-legacy.md",
        "{dry}"
    );
    assert!(
        (dry["refused"][0]["why"].as_str().unwrap()).contains("board id show --apply"),
        "{dry}"
    );

    identify(&team, TEAM_ID);
    let named = personal.answered(&team, "load", &json!({}));
    assert_eq!(named["facets"]["board"], TEAM_ID);
    assert_eq!(
        shown(&named),
        rows(&[("a-all", "personal"), ("c-team", TEAM)])
    );
    let dry = personal.answered(&team, "migrate", &json!({}));
    assert_eq!(dry["refused"], json!([]), "{dry}");
    assert_eq!(
        dry["files"][0]["becomes"],
        format!("when.board: [{TEAM_ID}]")
    );
}
