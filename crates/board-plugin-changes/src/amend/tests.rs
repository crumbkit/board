use super::{Section, with_section};

const PLAN: &str = "# T\n\n## Problem\n\nIt hangs.\n";

#[test]
fn a_section_the_text_lacks_is_appended_under_its_own_heading() {
    assert_eq!(
        with_section(PLAN, Section::Proves, "It stops."),
        Some(format!("{PLAN}\n## What the tests prove\n\nIt stops.\n"))
    );
}

#[test]
fn a_text_with_no_final_newline_gets_one_before_the_appended_section() {
    assert_eq!(
        with_section("# T", Section::DoesNotProve, " Retries. \n"),
        Some("# T\n\n## What the tests do not prove\n\nRetries.\n".to_owned())
    );
}

#[test]
fn an_empty_heading_is_filled_in_place_and_every_other_line_is_kept() {
    let text = format!("{PLAN}\n## What the tests prove\n\n## Notes\n\nN.\n");
    assert_eq!(
        with_section(&text, Section::Proves, "It stops."),
        Some(format!(
            "{PLAN}\n## What the tests prove\n\nIt stops.\n\n## Notes\n\nN.\n"
        ))
    );
}

#[test]
fn a_heading_that_holds_text_is_refused_and_an_empty_one_is_filled() {
    let held = format!("{PLAN}\n### what the tests prove\n\nIt stops.\n");
    assert_eq!(with_section(&held, Section::Proves, "More."), None);
    let empty = format!("{PLAN}\n### what the tests prove\n");
    assert_eq!(
        with_section(&empty, Section::Proves, "More."),
        Some(format!("{PLAN}\n### what the tests prove\n\nMore.\n"))
    );
}

#[test]
fn a_heading_inside_a_code_fence_is_not_filled_and_the_section_is_appended() {
    let text = format!("{PLAN}\n```\n## What the tests prove\n```\n");
    assert_eq!(
        with_section(&text, Section::Proves, "It stops."),
        Some(format!("{text}\n## What the tests prove\n\nIt stops.\n"))
    );
}

/// The owner's answer /projects/board/answers/20261129T0312Z-a922 keeps his
/// approval for added test, doc and CHANGELOG paths; each line of that rule
/// has a path on both sides.
#[test]
fn test_doc_and_changelog_paths_keep_the_approval_and_every_other_path_does_not() {
    use super::kind::Kind::{self, Changelog, Doc, Other, Test};
    let cases = [
        ("tests/a.rs", Test),
        ("crates/x/tests/a.rs", Test),
        ("crates/x/src/amend/tests.rs", Test),
        ("src/foo_test.go", Test),
        ("src/test_foo.py", Test),
        ("src/a.test.ts", Test),
        ("spec/a.rb", Test),
        ("docs/x.rs", Doc),
        ("docs/guide.md", Doc),
        ("README.md", Doc),
        ("NOTES.MD", Doc),
        ("plugins/changes/README.md", Doc),
        ("CHANGELOG.md", Changelog),
        ("crates/x/CHANGELOG", Changelog),
        ("src/testing.rs", Other),
        ("src/main.rs", Other),
        ("src/contest.rs", Other),
        ("Docs/x.rs", Other),
        ("Tests/a.rs", Other),
        // Files that run the gates or configure CI, whatever their name.
        ("bin/test", Other),
        ("scripts/test.sh", Other),
        (".github/workflows/test.yml", Other),
        (".github/workflows/ci.yml", Other),
        (".config/nextest.toml", Other),
        // Markdown that instructs agents, in any directory.
        ("plugins/changes/SKILL.md", Other),
        ("skills/x/skill.MD", Other),
        (
            "plugins/runs/skills/apply-standard/sample-standard.md",
            Other,
        ),
        (".claude/commands/ship.md", Other),
        ("STANDARDS.md", Other),
        ("AGENTS.md", Other),
        ("CLAUDE.md", Other),
        ("tests/AGENTS.md", Other),
        ("crates/x/tests/CLAUDE.md", Other),
        ("docs/CLAUDE.md", Other),
        ("docs/skills/x/SKILL.md", Other),
        // Scripts and configuration, wherever they sit, and CI directories
        // at the root.
        ("ci/test.sh", Other),
        ("tools/test.sh", Other),
        ("test.sh", Other),
        ("tests.yml", Other),
        ("tests/run.sh", Other),
        ("test.config.ts", Other),
        (".forgejo/workflows/test.yml", Other),
        (".gitea/workflows/test.yml", Other),
        (".woodpecker/test.yml", Other),
        (".woodpecker/tests.rs", Other),
        ("src/test", Other),
        ("src/test.txt", Other),
        // A glob in any segment may reach any of those, so it is another
        // path.
        ("[s]kills/x/notes.md", Other),
        (".claud?/commands/ship.md", Other),
        ("*/notes.md", Other),
        ("docs/**/guide.md", Other),
        ("*/tests/a.rs", Other),
        ("docs/**", Other),
        ("docs/*", Other),
        ("crates/x/tests/**", Other),
        ("src/test_*", Other),
        ("src/*_test.rs", Other),
        ("src/*.md", Other),
        ("tests/../src/main.rs", Other),
        ("**", Other),
    ];
    for (path, kind) in cases {
        assert_eq!(
            Kind::of("/repos/x", &format!("/repos/x/{path}")),
            kind,
            "{path}"
        );
    }
    assert_eq!(Kind::of("/repos/x", "/repos/y/tests/a.rs"), Other);
    assert_eq!(Kind::of("/repos/x", "/repos/xy/tests/a.rs"), Other);
    assert!(Test.keeps_approval() && Doc.keeps_approval() && Changelog.keeps_approval());
    assert!(!Other.keeps_approval());
}
