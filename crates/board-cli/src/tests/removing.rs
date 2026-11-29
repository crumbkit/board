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

#[test]
fn rm_warns_of_twenty_referrers_of_a_path_then_counts_the_rest_and_the_json_lists_all() {
    let scenario = identified();
    let directory = scenario.workdir();
    for n in 0..23 {
        scenario.write(
            &format!("notes/n{n:02}.md"),
            Item::File("See [p](/projects/p)."),
        );
    }
    let removed = board_in(directory, &["rm", "/projects/p"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    let stderr = text(&removed.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 21, "{stderr}");
    assert_eq!(
        lines[0],
        "warning: board::rm::referenced_softly: /projects/p is listed by /notes/n00.md at /projects/p"
    );
    assert_eq!(
        lines[19],
        "warning: board::rm::referenced_softly: /projects/p is listed by /notes/n19.md at /projects/p"
    );
    assert_eq!(
        lines[20],
        "warning: board::rm::referenced_softly: /projects/p is listed by 3 more"
    );

    scenario.write(
        "projects/p.json",
        Item::File(r#"{"$type": "lr/project/v1"}"#),
    );
    let report = json(&board_in(directory, &["--json", "rm", "/projects/p"]));
    let warnings = report["data"]["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 23, "{report}");
    assert_eq!(warnings[22]["referrer"], "/notes/n22.md");
}

#[test]
fn rm_of_a_record_a_changes_surfaced_list_names_removes_it_and_warns_naming_the_pointer() {
    let scenario = identified();
    let directory = scenario.workdir();
    scenario
        .write(
            ".board/types/changes/change/v2.schema.json",
            Item::File(
                r#"{"type": "object", "properties": {"surfaced": {"type": "array", "items": {"type": "string", "format": "board-ref"}}}}"#,
            ),
        )
        .write(
            "changes/c.json",
            Item::File(r#"{"$type": "changes/change/v2", "surfaced": ["/projects/p"]}"#),
        );
    let removed = board_in(directory, &["rm", "/projects/p"]);
    assert_eq!(removed.code, 0, "{}", text(&removed.stderr));
    assert_eq!(
        text(&removed.stderr),
        "warning: board::rm::referenced_softly: /projects/p is listed by /changes/c at /surfaced/0\n"
    );
    assert!(!directory.join("projects/p.json").exists());
}
