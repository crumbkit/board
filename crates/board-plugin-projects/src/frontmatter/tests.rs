//! The frontmatter editor keeps every byte it does not set, replaces a key
//! written as a block list, adds a missing key last and removes one, and
//! the body reader finds what follows the block.

use serde_json::json;

use super::*;

#[test]
fn setting_a_key_keeps_every_other_byte_and_its_body() {
    let text = "---\n$type: tasks/task/v2\ntitle: Old  # a comment\nkind: project\n---\n\nBody.\n";
    let set = with_keys(
        text,
        &[("$type", Some(json!("tasks/task/v3"))), ("kind", None)],
    )
    .unwrap();
    assert_eq!(
        set,
        "---\n$type: \"tasks/task/v3\"\ntitle: Old  # a comment\n---\n\nBody.\n"
    );
}

#[test]
fn a_key_written_as_a_block_list_is_replaced_whole_and_a_missing_key_goes_last() {
    let text = "---\ntitle: A\ntasks:\n  - /tasks/a.md\n- /tasks/b.md\nstatus: active\n---\n";
    let set = with_keys(
        text,
        &[
            ("tasks", Some(json!(["/tasks/c.md"]))),
            ("reason", Some(json!("Waits"))),
        ],
    )
    .unwrap();
    assert_eq!(
        set,
        "---\ntitle: A\ntasks: [\"/tasks/c.md\"]\nstatus: active\nreason: \"Waits\"\n---\n"
    );
}

#[test]
fn text_without_a_closed_block_is_not_edited_and_its_body_is_the_whole_text() {
    assert_eq!(with_keys("# No block\n", &[("a", None)]), None);
    assert_eq!(with_keys("---\na: 1\n", &[("a", None)]), None);
    assert_eq!(body("# No block\n"), "# No block\n");
    assert_eq!(body("---\na: 1\n"), "");
    assert_eq!(body("---\na: 1\n...\nAfter.\n"), "After.\n");
}

#[test]
fn a_new_record_writes_each_field_as_json_on_its_own_line() {
    let text = record(
        &[
            ("$type", json!("projects/project/v1")),
            ("tasks", json!(["/t.md"])),
        ],
        "\nBrief.\n",
    );
    assert_eq!(
        text,
        "---\n$type: \"projects/project/v1\"\ntasks: [\"/t.md\"]\n---\n\nBrief.\n"
    );
}
