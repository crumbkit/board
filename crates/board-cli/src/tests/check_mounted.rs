//! `board check` counts a mounted board's file whose path is too long from
//! the root under the mount point's folder, and says why it is malformed.

use super::*;

/// A path of 4,090 bytes in a library, which is within the limit there and
/// over it as a path from the root under `/repos/lib`.
fn long_path() -> String {
    let segment = "a".repeat(200);
    let path = format!("{}/{}.md", [segment.as_str(); 20].join("/"), "b".repeat(67));
    assert_eq!(path.len(), 4090);
    path
}

#[test]
fn a_check_counts_a_too_long_path_in_a_mounted_board_under_the_mount_point() {
    let long = long_path();
    let library = Scenario::new();
    let commit = library.commit(&[(long.as_str(), "text")]);
    let scenario = board();
    let mount = json!({"$type": "board/mount/v1", "repo": library.path(), "follow": "main", "commit": commit.to_string()});
    scenario
        .write("repos/lib.json", Item::File(&mount.to_string()))
        // The twin: a malformed path of the root board counts as before.
        .write("zz/.json", Item::File("{"));
    let cut = board_in(scenario.workdir(), &["check", "--limit", "1"]);
    assert_eq!(cut.code, 1, "{}", text(&cut.stderr));
    let printed = text(&cut.stdout);
    let first = printed.lines().next().unwrap();
    assert!(first.ends_with(" 2 degraded (/repos 1, /zz 1)"), "{first}");
    let report = json(&board_in(scenario.workdir(), &["check", "--json"]));
    assert_eq!(report["summary"]["folders"], json!({"/repos": 1, "/zz": 1}));
    let rows = report["data"].as_array().unwrap();
    let row = |path: &str| rows.iter().find(|row| row["path"] == path).unwrap();
    let mounted = row(&long);
    assert_eq!(mounted["code"], "board::path::malformed");
    assert_eq!(mounted["logical"], Value::Null);
    let reason = "is over 4096 bytes as a path from the root";
    assert_eq!(mounted["reason"], reason);
    assert_eq!(mounted["pointer"], Value::Null);
    assert_eq!(mounted["failures"], 1);
    let plain = Code::PathMalformed.hint(&Fields::default());
    assert_eq!(mounted["hint"], plain);
    let root = row("zz/.json");
    assert_eq!(root["code"], "board::path::malformed");
    assert_eq!(root.get("reason"), None);
    let whole = text(&board_in(scenario.workdir(), &["check"]).stdout);
    assert!(
        whole.contains(&format!("{long} {reason}\n")),
        "the text line gives the reason: {whole}"
    );
}
