//! The rules plugin through the binary: what enabling it writes and what
//! `rules.for-path` answers, each refusal or omission beside its admitted
//! twin.

use super::*;

/// A board that enables rules.
fn board() -> Fixture {
    Fixture::enabling(&["rules"])
}

/// A `rules/rule/v2` record with `requirement` and `fields`.
fn rule(requirement: &str, fields: &Value) -> String {
    record(
        json!({
            "$type": "rules/rule/v2",
            "requirement": requirement,
            "purpose": "A test.",
        }),
        fields,
    )
}

/// The paths of the rules `rules.for-path` returns for `path`.
fn applying(board: &Fixture, path: &str) -> Vec<String> {
    let output = board.call("rules.for-path", &["--path", path]);
    (output["rules"].as_array().unwrap().iter())
        .map(|item| item["rule"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn enabling_the_plugin_writes_every_schema_it_ships_unchanged() {
    let board = Fixture::enabling_via_cli(&["rules"]);
    let shipped = shipped("rules");
    let paths: Vec<&str> = shipped.iter().map(|(path, _)| path.as_str()).collect();
    assert_eq!(
        paths,
        [
            ".board/types/rules/rule/v2.schema.json",
            ".board/types/rules/rule/v1.schema.json",
            ".board/types/rules/source/v1.schema.json",
            ".board/types/rules/group/v1.schema.json",
            ".board/types/rules/report/v3.schema.json",
            ".board/types/rules/report/v2.schema.json",
            ".board/types/rules/report/v1.schema.json",
            ".board/types/controls/control/v1.schema.json",
            ".board/types/controls/source/v1.schema.json",
        ]
    );
    for (path, _) in &shipped {
        assert!(board.board.workdir().join(path).is_file(), "{path}");
    }
}

#[test]
fn a_rule_applies_to_what_its_applies_to_names_and_to_what_its_patterns_match() {
    let board = board();
    board
        .write("AGENTS.md", "Rules.\n")
        .write("docs/a.md", "A.\n")
        .write("docs/deep/b.md", "B.\n")
        .write("docs/c.txt", "C.\n")
        .write(
            "rules/agents.json",
            &rule("Stay small.", &json!({"applies_to": ["/AGENTS.md"]})),
        )
        .write(
            "rules/docs.json",
            &rule("Say what exists.", &json!({"paths": ["docs/*.md"]})),
        )
        .write(
            "rules/old.json",
            &record(
                json!({"$type": "rules/rule/v1", "requirement": "Old.", "purpose": "A test."}),
                &json!({"paths": ["docs/c.*"]}),
            ),
        );
    assert_eq!(applying(&board, "/AGENTS.md"), ["/rules/agents"]);
    // `*` matches across `/`, as SQLite's GLOB does.
    assert_eq!(applying(&board, "/docs/a.md"), ["/rules/docs"]);
    assert_eq!(applying(&board, "/docs/deep/b.md"), ["/rules/docs"]);
    assert_eq!(applying(&board, "/docs/c.txt"), ["/rules/old"]);
    assert_eq!(applying(&board, "/README.md"), Vec::<String>::new());
    // A file not written yet is matched by the path it will have.
    assert_eq!(applying(&board, "/docs/new.md"), ["/rules/docs"]);
}

/// `board`, which enables rules, with a board mounted at /boards/team that
/// holds `files`.
fn mounting(board: &Fixture, files: &[(&str, String)]) -> Scenario {
    let (repository, commit) = super::repository(&["rules"], files);
    mount(board, "boards/team.json", &repository, commit);
    repository
}

/// An obligation says what left it owed, by its path here, and how to close
/// it, and a standing rule says neither, even when it names `owed_by`.
#[test]
fn the_output_carries_each_field_and_what_an_obligation_owes_and_how_to_close_it() {
    let board = board();
    let owed = json!({"applies_to": ["/AGENTS.md"], "summary": "Short.", "kind": "obligation",
        "owed_by": "/decisions/d"});
    let standing = json!({"applies_to": ["/AGENTS.md"], "owed_by": "/decisions/d"});
    board
        .write("AGENTS.md", "Rules.\n")
        .write("rules/owed.json", &rule("Stay short.", &owed))
        .write("rules/standing.json", &rule("Stay.", &standing));
    let _team = mounting(
        &board,
        &[
            ("AGENTS.md", "Rules.\n".to_owned()),
            ("rules/owed.json", rule("Stay short.", &owed)),
        ],
    );
    let row = |rule: &str, owed_by: &str| {
        json!({
            "rule": rule,
            "requirement": "Stay short.",
            "purpose": "A test.",
            "summary": "Short.",
            "kind": "obligation",
            "owed_by": owed_by,
            "close": format!("Once the work this obligation names is committed, delete it with \
                `board rm {rule} -m '<message naming the work>'`; merging the work does not clear it."),
        })
    };
    let output = board.call("rules.for-path", &["--path", "/AGENTS.md"]);
    assert_eq!(
        output,
        json!({
            "rules": [row("/rules/owed", "/decisions/d"), {
                "rule": "/rules/standing",
                "requirement": "Stay.",
                "purpose": "A test.",
                "summary": null,
                "kind": "standing",
                "owed_by": null,
                "close": null,
            }],
            "warnings": [],
        })
    );
    let output = board.call("rules.for-path", &["--path", "/boards/team/AGENTS.md"]);
    let mounted = row("/boards/team/rules/owed", "/boards/team/decisions/d");
    assert_eq!(output["rules"], json!([mounted]));
}

/// A JSON file's logical path leaves out `.json`, which a pattern may hold,
/// so either spelling lists a rule of each kind, and a file that is no JSON
/// file matches no `.json` pattern.
#[test]
fn a_json_file_is_matched_by_its_logical_path_and_by_its_files_name() {
    let board = board();
    board
        .write("data/x.json", r#"{"a": 1}"#)
        .write("data/LICENSE", "Text.\n")
        .write(
            "rules/glob.json",
            &rule("R.", &json!({"paths": ["data/*.json"]})),
        )
        .write(
            "rules/named.json",
            &rule("R.", &json!({"applies_to": ["/data/x"]})),
        )
        .write(
            "rules/mounted.json",
            &rule("R.", &json!({"paths": ["boards/team/flows/*.json"]})),
        );
    let _team = mounting(
        &board,
        &[
            ("flows/f.json", r#"{"a": 1}"#.to_owned()),
            (
                "rules/flows.json",
                rule("R.", &json!({"paths": ["flows/*.json"]})),
            ),
        ],
    );
    for path in ["/data/x", "/data/x.json"] {
        assert_eq!(
            applying(&board, path),
            ["/rules/glob", "/rules/named"],
            "{path}"
        );
    }
    assert_eq!(applying(&board, "/data/LICENSE"), Vec::<String>::new());
    for path in ["/boards/team/flows/f", "/boards/team/flows/f.json"] {
        let expected = ["/boards/team/rules/flows", "/rules/mounted"];
        assert_eq!(applying(&board, path), expected, "{path}");
    }
    // A JSON file not written yet, by either name.
    for path in ["/data/new", "/data/new.json"] {
        assert_eq!(applying(&board, path), ["/rules/glob"], "{path}");
    }
    assert_eq!(applying(&board, "/data/new.md"), Vec::<String>::new());
}

#[test]
fn a_file_asked_through_a_link_is_matched_as_the_file_it_leads_to_and_one_elsewhere_is_not() {
    let board = board();
    let link = |to: &str| json!({"$type": "board/mount/v1", "path": to}).to_string();
    board
        .write("data/n.md", "N.\n")
        .write("other/n.md", "N.\n")
        .write("alias.json", &link("/data"))
        .write("one.json", &link("/data/n.md"))
        .write(
            "rules/glob.json",
            &rule("R.", &json!({"paths": ["data/*.md"]})),
        )
        .write(
            "rules/named.json",
            &rule("R.", &json!({"applies_to": ["/data/n.md"]})),
        )
        .write(
            "rules/via.json",
            &rule("R.", &json!({"applies_to": ["/alias/n.md"]})),
        );
    assert_eq!(
        applying(&board, "/alias/n.md"),
        ["/rules/glob", "/rules/named", "/rules/via"]
    );
    for path in ["/data/n.md", "/one"] {
        assert_eq!(
            applying(&board, path),
            ["/rules/glob", "/rules/named"],
            "{path}"
        );
    }
    // A file not written yet is where the link would put it.
    assert_eq!(applying(&board, "/alias/new.md"), ["/rules/glob"]);
    assert_eq!(applying(&board, "/other/n.md"), Vec::<String>::new());
}

#[test]
fn a_path_in_a_mount_board_cannot_read_is_refused_with_why_and_one_outside_it_is_answered() {
    let board = board();
    board
        .write("docs/a.md", "A.\n")
        .write("rules/docs.json", &rule("R.", &json!({"paths": ["*.md"]})));
    let (repository, _) = super::repository(&["rules"], &[]);
    let gone = ObjectId::from_hex(&"1".repeat(40)).unwrap();
    mount(&board, "boards/team.json", &repository, gone);
    let refused = board.refusal("rules.for-path", &["--path", "/boards/team/a.md"]);
    assert_eq!(refused["code"], "rules::path::not_resolved");
    assert_eq!(refused["fields"]["code"], "board::mount::commit_missing");
    assert_eq!(applying(&board, "/docs/a.md"), ["/rules/docs"]);
}

#[test]
fn an_invalid_rule_applies_to_nothing_and_its_valid_twin_and_one_with_a_dangling_reference_apply() {
    let board = board();
    board
        .write("AGENTS.md", "Rules.\n")
        .write(
            "rules/broken.json",
            &rule("R.", &json!({"applies_to": ["/AGENTS.md"], "extra": true})),
        )
        .write(
            "rules/dangling.json",
            &rule("R.", &json!({"applies_to": ["/AGENTS.md", "/gone.md"]})),
        )
        .write(
            "rules/kept.json",
            &rule("R.", &json!({"applies_to": ["/AGENTS.md"]})),
        );
    assert_eq!(
        applying(&board, "/AGENTS.md"),
        ["/rules/dangling", "/rules/kept"]
    );
}

#[test]
fn a_rule_with_a_malformed_pattern_is_named_in_warnings_and_the_other_rules_are_listed() {
    let board = board();
    board
        .write("docs/a.md", "A.\n")
        .write(
            "rules/broken.json",
            &rule("R.", &json!({"paths": ["docs/[a.md"]})),
        )
        .write(
            "rules/kept.json",
            &rule("R.", &json!({"paths": ["docs/[a]*"]})),
        );
    let output = board.call("rules.for-path", &["--path", "/docs/a.md"]);
    assert_eq!(output["rules"][0]["rule"], "/rules/kept");
    assert_eq!(output["rules"].as_array().unwrap().len(), 1);
    assert_eq!(output["warnings"][0]["rule"], "/rules/broken", "{output}");
}

#[test]
fn a_mounted_boards_rule_matches_its_patterns_and_references_from_its_own_root() {
    let board = board();
    let team = rule(
        "Team.",
        &json!({"paths": ["repos/app/*.rs"], "applies_to": ["/repos/app/AGENTS.md"]}),
    );
    let (repository, commit) = super::repository(
        &["rules"],
        &[
            ("rules/team.json", team),
            ("repos/app/AGENTS.md", "Rules.\n".to_owned()),
            ("repos/app/main.rs", "fn main() {}\n".to_owned()),
        ],
    );
    mount(&board, "boards/team.json", &repository, commit);
    assert_eq!(
        applying(&board, "/boards/team/repos/app/main.rs"),
        ["/boards/team/rules/team"]
    );
    assert_eq!(
        applying(&board, "/boards/team/repos/app/AGENTS.md"),
        ["/boards/team/rules/team"]
    );
    // From the root, or from a folder above or inside the team's board, the
    // team's pattern names another place.
    for elsewhere in [
        "/repos/app/main.rs",
        "/boards/repos/app/main.rs",
        "/boards/team/rules/repos/app/main.rs",
    ] {
        assert_eq!(applying(&board, elsewhere), Vec::<String>::new());
    }
}

/// Protected paths such as `.board/*`, `/effects/*`, and a mounted board's
/// `.board/*` or `effects/*` still match rules without failing plugin reach.
#[test]
fn protected_paths_match_rules_without_failing_plugin_reach() {
    let board = board();
    board
        .write(
            "rules/root_board.json",
            &rule("Keep config.", &json!({"paths": [".board/*"]})),
        )
        .write(
            "rules/sub_board.json",
            &rule(
                "Keep sub config.",
                &json!({"paths": ["repos/sub/.board/*"]}),
            ),
        )
        .write(
            "rules/effects.json",
            &rule("Watch effects.", &json!({"paths": ["effects/*"]})),
        )
        .write(
            "rules/sub_effects.json",
            &rule(
                "Watch sub effects.",
                &json!({"paths": ["repos/sub/effects/*"]}),
            ),
        );
    let (repository, commit) = super::repository(&["rules"], &[]);
    mount(&board, "repos/sub.json", &repository, commit);
    assert_eq!(
        applying(&board, "/.board/board.json"),
        ["/rules/root_board"]
    );
    assert_eq!(
        applying(&board, "/repos/sub/.board/board.json"),
        ["/rules/sub_board"]
    );
    assert_eq!(applying(&board, "/effects/pending/a"), ["/rules/effects"]);
    assert_eq!(
        applying(&board, "/repos/sub/effects/a"),
        ["/rules/sub_effects"]
    );
}

/// The repository's own board holds a copy of each schema the plugin
/// ships, byte for byte, so `board check` in a Board checkout validates its
/// rules.
#[test]
fn the_repositorys_own_board_holds_the_shipped_rules_schemas() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (path, _) in shipped("rules") {
        let within = path.strip_prefix(".board/").unwrap();
        let shipped = std::fs::read(root.join("plugins/rules").join(within)).unwrap();
        let copy = std::fs::read(root.join(&path)).unwrap();
        assert!(
            copy == shipped,
            "{path} differs from plugins/rules/{within}"
        );
    }
}

#[test]
fn personal_rule_overrides_and_waivers_replace_or_suppress_mounted_rules() {
    let board = board();
    let style = rule("Repo style.", &json!({"paths": ["src/*.rs"]}));
    let strict = rule("Repo strict.", &json!({"paths": ["src/*.rs"]}));
    let (repo, commit) = super::repository(
        &["rules"],
        &[
            ("rules/style.json", style),
            ("rules/strict.json", strict),
            ("src/lib.rs", "pub fn a() {}\n".to_owned()),
            ("README.md", "# Foo\n".to_owned()),
        ],
    );
    mount(&board, "repos/foo.json", &repo, commit);

    // Before personal overlay/waiver, both mounted rules apply to src/lib.rs.
    assert_eq!(
        applying(&board, "/repos/foo/src/lib.rs"),
        ["/repos/foo/rules/strict", "/repos/foo/rules/style"]
    );

    // Personal replacement override omits `paths`/`applies_to` and inherits the mounted rule's scope.
    board
        .write(
            "rules/my-style.json",
            &rule(
                "Personal style.",
                &json!({"overrides": "/repos/foo/rules/style"}),
            ),
        )
        // Personal waiver omits `requirement` and suppresses the mounted rule completely.
        .write(
            "rules/waive-strict.json",
            &json!({
                "$type": "rules/rule/v2",
                "purpose": "Waived locally.",
                "overrides": "/repos/foo/rules/strict",
                "waive": true,
            })
            .to_string(),
        );

    assert_eq!(
        board.checked("/rules/"),
        BTreeMap::from([
            ("/rules/my-style".to_owned(), None),
            ("/rules/waive-strict".to_owned(), None),
        ])
    );

    let output = board.call("rules.for-path", &["--path", "/repos/foo/src/lib.rs"]);
    let found = output["rules"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{output}");
    assert_eq!(found[0]["rule"], "/rules/my-style");
    assert_eq!(found[0]["requirement"], "Personal style.");

    // Inherited `paths: ["src/*.rs"]` does not match README.md.
    assert_eq!(
        applying(&board, "/repos/foo/README.md"),
        Vec::<String>::new()
    );
}

#[test]
fn waive_without_overrides_is_rejected_even_with_requirement_present() {
    let board = board();
    board
        .write("src/lib.rs", "pub fn a() {}\n")
        .write("README.md", "# Readme\n")
        .write(
            "rules/bad-waive.json",
            &json!({
                "$type": "rules/rule/v2",
                "purpose": "Invalid waiver without overrides.",
                "requirement": "Should still be rejected.",
                "paths": ["src/*.rs"],
                "waive": true,
            })
            .to_string(),
        )
        .write(
            "rules/wrong-override-type.json",
            &rule("Wrong target.", &json!({"overrides": "/README.md"})),
        );

    let checked = board.checked("/rules/");
    assert_eq!(
        checked.get("/rules/bad-waive").and_then(Option::as_deref),
        Some("board::record::invalid"),
        "{checked:?}"
    );
    assert_eq!(
        checked
            .get("/rules/wrong-override-type")
            .and_then(Option::as_deref),
        Some("board::ref::wrong_type"),
        "{checked:?}"
    );
    assert_eq!(applying(&board, "/src/lib.rs"), Vec::<String>::new());
}

#[test]
fn personal_rule_overriding_another_root_rule_suppresses_original_without_duplicates() {
    let board = board();
    board
        .write("src/lib.rs", "pub fn a() {}\n")
        .write(
            "rules/base.json",
            &rule("Base rule.", &json!({"paths": ["src/*.rs"]})),
        )
        .write(
            "rules/override.json",
            &rule("Override rule.", &json!({"overrides": "/rules/base"})),
        );

    assert_eq!(
        board.checked("/rules/"),
        BTreeMap::from([
            ("/rules/base".to_owned(), None),
            ("/rules/override".to_owned(), None),
        ])
    );

    let output = board.call("rules.for-path", &["--path", "/src/lib.rs"]);
    let found = output["rules"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{output}");
    assert_eq!(found[0]["rule"], "/rules/override");
    assert_eq!(found[0]["requirement"], "Override rule.");

    // Waiving a root rule suppresses it completely too.
    board.write(
        "rules/override.json",
        &json!({
            "$type": "rules/rule/v2",
            "purpose": "Waive base rule.",
            "overrides": "/rules/base",
            "waive": true,
        })
        .to_string(),
    );
    assert_eq!(applying(&board, "/src/lib.rs"), Vec::<String>::new());
}
