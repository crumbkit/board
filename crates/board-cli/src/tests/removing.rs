//! `board rm` of a record that other records still name.

use super::*;

/// The board, with an identity to commit as.
fn identified() -> Scenario {
    let scenario = board();
    scenario.identified();
    scenario
}

/// The board, with a task naming its project in a typed reference field.
fn named() -> Scenario {
    let scenario = identified();
    scenario.write(
        "tasks/a.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "a", "project": "/projects/p"}"#),
    );
    scenario
}

#[test]
fn rm_of_a_record_a_typed_field_names_is_refused_naming_the_referrer_and_its_twin_leaves_it_dangling()
 {
    let scenario = named();
    let directory = scenario.workdir();
    let refused = board_in(directory, &["rm", "/projects/p"]);
    assert_eq!(
        (refused.code, refused.error.as_deref()),
        (1, Some("board::rm::referenced"))
    );
    assert_eq!(
        text(&refused.stderr),
        "error: rm removed nothing: /projects/p is named by 1 record it does not remove: \
         /tasks/a at /project\n\
         \x20 help:  `board refs /projects/p` lists every record that names it; put each without \
         the reference or with a new target and run rm again, or run rm again with \
         `--leave-dangling` to remove it anyway, after which board check reports each reference \
         as `board::ref::dangling`\n\
         \x20 code:  board::rm::referenced\n"
    );
    let failure = json(&board_in(directory, &["--json", "rm", "/projects/p"]));
    assert_eq!(failure["code"], "board::rm::referenced");
    assert_eq!(failure["fields"]["path"], "/projects/p");
    assert!(directory.join("projects/p.json").exists());

    let removed = board_in(directory, &["rm", "/projects/p", "--leave-dangling"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    assert_eq!(text(&removed.stderr), "");
    assert!(!directory.join("projects/p.json").exists());
    let checked = json(&board_in(directory, &["--json", "check", "/tasks/a"]));
    assert_eq!(
        checked["data"][0]["code"], "board::ref::dangling",
        "{checked}"
    );
}

#[test]
fn rm_of_a_record_only_a_markdown_link_names_removes_it_and_warns_naming_the_link() {
    let scenario = identified();
    let directory = scenario.workdir();
    scenario.write("notes/n.md", Item::File("See [p](/projects/p)."));
    let removed = board_in(directory, &["rm", "/projects/p"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    assert_eq!(
        text(&removed.stderr),
        "warning: board::rm::referenced_softly: /projects/p is listed by /notes/n.md at /projects/p\n"
    );
    assert!(!directory.join("projects/p.json").exists());

    scenario.write(
        "projects/q.json",
        Item::File(r#"{"$type": "lr/project/v1"}"#),
    );
    scenario.write("notes/n.md", Item::File("See [q](/projects/q)."));
    let report = json(&board_in(directory, &["--json", "rm", "/projects/q"]));
    assert_eq!(
        report["data"]["warnings"],
        json!([{
            "at": ["/projects/q"],
            "code": "board::rm::referenced_softly",
            "path": "/projects/q",
            "referrer": "/notes/n.md",
        }]),
        "{report}"
    );
}

#[test]
fn rm_of_a_record_nothing_names_removes_it_with_no_warning() {
    let scenario = identified();
    let removed = board_in(scenario.workdir(), &["--json", "rm", "/projects/p"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    assert_eq!(text(&removed.stderr), "");
    assert_eq!(json(&removed)["data"].get("warnings"), None);
}
