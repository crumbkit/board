//! `board check` with a `board/config/v3` `leave_out` list: a listed entry
//! is not listed, is counted in the summary and does not make the run fail;
//! `--left-out` names it; the list is refused where it does not belong; and
//! no output names the `mixed` bit the index keeps.

use super::*;

/// The test board with a `leave_out` list of `entries`, a Markdown file
/// under `docs/` whose link dangles, and its twin under `notes/`.
fn leaving(version: &str, entries: &Value) -> Scenario {
    let scenario = board();
    let config = json!({"$type": format!("board/config/{version}"), "leave_out": entries});
    scenario
        .write(".board/board.json", Item::File(&config.to_string()))
        .write("docs/gone.md", Item::File("# a\n\nSee [g](missing.md).\n"));
    scenario
}

fn dangling_in_docs() -> Value {
    json!([{"code": "board::ref::dangling", "paths": ["docs/*"]}])
}

#[test]
fn a_left_out_entry_is_counted_and_named_with_left_out_and_check_exits_0() {
    let scenario = leaving("v3", &dangling_in_docs());
    let plain = board_in(scenario.workdir(), &["check"]);
    assert_eq!(plain.code, 0, "{}", text(&plain.stderr));
    assert_eq!(
        text(&plain.stdout),
        "5 entries checked, 0 degraded, 1 left out by .board/board.json\n"
    );
    assert!(!text(&plain.stderr).contains("left out:"));
    let report = json(&board_in(scenario.workdir(), &["check", "--json"]));
    assert_eq!(report["summary"]["left_out"], 1);
    assert_eq!(report["summary"].get("left_out_entries"), None);
    let named = board_in(scenario.workdir(), &["check", "--left-out"]);
    assert_eq!(named.code, 0);
    assert!(
        text(&named.stderr).contains("left out: degraded board::ref::dangling docs/gone.md\n"),
        "{}",
        text(&named.stderr)
    );
    let named = board_in(scenario.workdir(), &["check", "--left-out", "--json"]);
    assert_eq!(named.code, 0);
    assert_eq!(
        json(&named)["summary"]["left_out_entries"],
        json!([{"path": "docs/gone.md", "code": "board::ref::dangling"}])
    );
}

#[test]
fn an_entry_outside_the_paths_still_fails_and_the_count_shows_beside_it() {
    let scenario = leaving("v3", &dangling_in_docs());
    scenario.write("notes/gone.md", Item::File("# b\n\nSee [g](missing.md).\n"));
    let output = board_in(scenario.workdir(), &["check"]);
    assert_eq!(output.code, 1);
    let printed = text(&output.stdout);
    assert!(
        printed.starts_with("6 entries checked, 1 degraded, 1 left out by .board/board.json\n"),
        "{printed}"
    );
    assert!(
        printed.contains("degraded board::ref::dangling /notes/gone.md "),
        "{printed}"
    );
    assert!(!printed.contains("/docs/gone.md"), "{printed}");
}

#[test]
fn no_printed_or_json_output_names_the_mixed_bit() {
    let scenario = leaving("v3", &dangling_in_docs());
    // A task whose project is a task fails on a wrong type, and its link
    // dangles too, so the index keeps it as failing on two codes.
    scenario.write(
        "docs/two-codes.md",
        Item::File("---\n$type: lr/task/v1\ntitle: t\nproject: /docs/task\n---\n[g](missing.md)\n"),
    );
    scenario.write(
        "docs/task.json",
        Item::File(r#"{"$type": "lr/task/v1", "title": "t"}"#),
    );
    for arguments in [
        &["check"][..],
        &["check", "--json"],
        &["check", "--healthy", "--left-out"],
        &["check", "--healthy", "--left-out", "--json"],
    ] {
        let output = board_in(scenario.workdir(), arguments);
        assert_eq!(output.code, 1, "{arguments:?}");
        let printed = text(&output.stdout) + &text(&output.stderr);
        assert!(!printed.contains("mixed"), "{arguments:?}: {printed}");
    }
}

#[test]
fn leave_out_before_v3_or_without_paths_is_refused_naming_v3_and_its_v3_twin_is_read() {
    let hint = Code::ConfigInvalid.hint(&Fields::default());
    assert!(
        hint.contains("`v3`") && hint.contains("`leave_out`"),
        "{hint}"
    );
    let no_paths = json!([{"code": "board::ref::dangling"}]);
    let empty = json!([{"code": "board::ref::dangling", "paths": []}]);
    let unknown = json!([{"code": "board::ref::nope", "paths": ["docs/*"]}]);
    for (version, entries) in [
        ("v1", dangling_in_docs()),
        ("v2", dangling_in_docs()),
        ("v3", no_paths),
        ("v3", empty),
        ("v3", unknown),
    ] {
        let scenario = leaving(version, &entries);
        let refused = board_in(scenario.workdir(), &["check"]);
        let stderr = text(&refused.stderr);
        assert_eq!(refused.code, 1, "{version} {entries}: {stderr}");
        assert!(
            stderr.contains("\n  code:  board::config::invalid\n"),
            "{version} {entries}: {stderr}"
        );
        let help = stderr.split("\n  help:  ").nth(1).unwrap_or_default();
        assert!(
            help.contains("`v3`") && help.contains("`leave_out`"),
            "{stderr}"
        );
    }
    let scenario = leaving("v3", &dangling_in_docs());
    assert_eq!(board_in(scenario.workdir(), &["check"]).code, 0);
}

#[test]
fn a_listed_code_at_a_listed_path_in_a_mounted_board_is_still_listed() {
    // A path of 4,090 bytes, within the limit in the library and over it as
    // a path from the root under `/repos/lib`, as check_mounted.rs builds.
    let segment = "a".repeat(200);
    let long = format!("{}/{}.md", [segment.as_str(); 20].join("/"), "b".repeat(67));
    let library = Scenario::new();
    let commit = library.commit(&[(long.as_str(), "text")]);
    let malformed = json!([{"code": "board::path::malformed", "paths": ["*"]}]);
    let scenario = leaving("v3", &malformed);
    let mount = json!({"$type": "board/mount/v1", "repo": library.path(), "follow": "main", "commit": commit.to_string()});
    scenario
        .write("repos/lib.json", Item::File(&mount.to_string()))
        // The root board's own malformed path is left out.
        .write("zz/.json", Item::File("{"));
    let output = board_in(scenario.workdir(), &["check", "--left-out", "--json"]);
    assert_eq!(output.code, 1, "{}", text(&output.stderr));
    let report = json(&output);
    let rows = report["data"].as_array().unwrap();
    let mounted = rows.iter().find(|row| row["path"] == long.as_str());
    assert_eq!(
        mounted.map(|row| row["code"].clone()),
        Some(json!("board::path::malformed")),
        "{report}"
    );
    assert_eq!(
        report["summary"]["left_out_entries"],
        json!([{"path": "zz/.json", "code": "board::path::malformed"}])
    );
}
