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
    let board = board();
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

#[test]
fn the_output_carries_the_requirement_purpose_summary_and_kind() {
    let board = board();
    board.write("AGENTS.md", "Rules.\n").write(
        "rules/agents.json",
        &rule(
            "Stay short.",
            &json!({"applies_to": ["/AGENTS.md"], "summary": "Short.", "kind": "obligation"}),
        ),
    );
    let output = board.call("rules.for-path", &["--path", "/AGENTS.md"]);
    assert_eq!(
        output,
        json!({
            "rules": [{
                "rule": "/rules/agents",
                "requirement": "Stay short.",
                "purpose": "A test.",
                "summary": "Short.",
                "kind": "obligation",
            }],
            "warnings": [],
        })
    );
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
