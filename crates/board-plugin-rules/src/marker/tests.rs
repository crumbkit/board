//! Where a marker counts. The marker word is built with `concat!`, so this
//! file holds no marker of its own for `rules check` to find.

use super::*;

/// The word a marker starts with, split so this file quotes no marker.
const OWED: &str = concat!("owed", ":");

fn marker(line: usize, rule: &str, next: Option<&str>) -> Marker {
    Marker {
        line,
        rule: rule.to_owned(),
        next: next.map(str::to_owned),
    }
}

#[test]
fn a_comment_naming_a_rule_path_and_a_next_step_is_a_marker() {
    let text = format!("fn a() {{}}\n    // {OWED} /rules/a/b - track reads under the lock\n");
    assert_eq!(
        markers(&text, Syntax::Code),
        [marker(2, "/rules/a/b", Some("track reads under the lock"))]
    );
}

#[test]
fn the_same_text_with_no_comment_opener_is_not_a_marker() {
    let text = format!("let note = {OWED} /rules/a/b - track reads under the lock;\n");
    assert_eq!(markers(&text, Syntax::Code), []);
}

#[test]
fn each_comment_opener_counts_and_a_block_comment_s_closer_is_not_the_next_step() {
    let text = format!(
        "# {OWED} /rules/a - one\n/* {OWED} /rules/b - two */\n * {OWED} /rules/c - three\n\
         -- {OWED} /rules/d - four\n; {OWED} /rules/e - five\n//! {OWED} /rules/f - six\n"
    );
    let found: Vec<(String, Option<String>)> = (markers(&text, Syntax::Code).into_iter())
        .map(|marker| (marker.rule, marker.next))
        .collect();
    let expected: Vec<(String, Option<String>)> = [
        ("/rules/a", "one"),
        ("/rules/b", "two"),
        ("/rules/c", "three"),
        ("/rules/d", "four"),
        ("/rules/e", "five"),
        ("/rules/f", "six"),
    ]
    .iter()
    .map(|(rule, next)| ((*rule).to_owned(), Some((*next).to_owned())))
    .collect();
    assert_eq!(found, expected);
}

#[test]
fn a_marker_with_no_next_step_names_its_rule_and_no_step() {
    let text = format!("// {OWED} /rules/a/b\n");
    assert_eq!(
        markers(&text, Syntax::Code),
        [marker(1, "/rules/a/b", None)]
    );
}

#[test]
fn a_placeholder_that_names_no_path_from_the_root_is_not_a_marker() {
    let text = format!("// {OWED} <rule path> - <next step>\n");
    assert_eq!(markers(&text, Syntax::Code), []);
}

#[test]
fn markdown_prose_that_quotes_a_marker_is_not_a_marker() {
    let text =
        format!("A marker reads `// {OWED} /rules/a/b - next`.\n# {OWED} /rules/a/b - next\n");
    assert_eq!(markers(&text, Syntax::Markup), []);
}

#[test]
fn an_html_comment_marker_in_markdown_is_a_marker() {
    let text = format!(
        "# Title\n<!-- {OWED} /rules/a/b - drop this section -->\n<!--\n  {OWED} /rules/c - two\n-->\n"
    );
    assert_eq!(
        markers(&text, Syntax::Markup),
        [
            marker(2, "/rules/a/b", Some("drop this section")),
            marker(4, "/rules/c", Some("two")),
        ]
    );
}

#[test]
fn json_and_lock_files_have_no_syntax_and_toml_rust_and_markdown_do() {
    assert_eq!(syntax("/repos/a/released.json"), None);
    assert_eq!(syntax("/repos/a/Cargo.lock"), None);
    assert_eq!(syntax("/repos/a/.gitignore"), None);
    assert_eq!(syntax("/repos/a/Cargo.toml"), Some(Syntax::Code));
    assert_eq!(syntax("/repos/a/src/put.rs"), Some(Syntax::Code));
    assert_eq!(syntax("/repos/a/Dockerfile"), Some(Syntax::Code));
    assert_eq!(syntax("/repos/a/README.md"), Some(Syntax::Markup));
}

#[test]
fn an_html_comment_marker_quoted_in_markdown_inline_code_is_not_a_marker() {
    let text = format!(
        "Write `<!-- {OWED} /rules/a/b - next -->` above the section.\n\
         Quote `<!--` and then\n  {OWED} /rules/c - two\n"
    );
    assert_eq!(markers(&text, Syntax::Markup), []);
}

#[test]
fn an_html_comment_marker_in_a_markdown_fenced_block_is_not_a_marker() {
    let text = format!(
        "```html\n<!-- {OWED} /rules/a/b - next -->\n<!--\n```\n  {OWED} /rules/c - two\n\
         <!-- {OWED} /rules/d - counted -->\n"
    );
    assert_eq!(
        markers(&text, Syntax::Markup),
        [marker(6, "/rules/d", Some("counted"))]
    );
}

#[test]
fn an_erlang_file_is_never_scanned_and_a_rust_file_is() {
    assert_eq!(syntax("/repos/a/src/server.erl"), None);
    assert_eq!(syntax("/repos/a/src/server.rs"), Some(Syntax::Code));
}

#[test]
fn an_adoption_line_adopts_markers_and_names_no_rule() {
    let code = format!("fn a() {{}}\n# {OWED} adopted\n");
    let found = markers(&code, Syntax::Code);
    assert_eq!(found, [marker(2, "adopted", None)]);
    assert!(found[0].adopts());
    let markup = format!("Prose `{OWED} adopted`.\n<!-- {OWED} adopted -->\n");
    let found = markers(&markup, Syntax::Markup);
    assert_eq!(found, [marker(2, "adopted", None)]);
    assert!(found[0].adopts());
}

#[test]
fn a_marker_naming_a_rule_does_not_adopt_and_neither_does_a_longer_word() {
    let text = format!("# {OWED} /rules/a/b - next\n# {OWED} adoptedly\n");
    let found = markers(&text, Syntax::Code);
    assert_eq!(found, [marker(1, "/rules/a/b", Some("next"))]);
    assert!(!found[0].adopts());
}
