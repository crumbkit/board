//! `board sync` brings a clone up to date with the remote branch it
//! follows and pushes what it committed (docs/architecture/writes.md).

use super::*;

const PROJECT: &str = r#"{"$type": "lr/project/v1"}"#;

/// A remote holding the test board in one commit, accepting pushes, and
/// two clones of it with an identity to commit as.
pub(super) fn clones() -> (Scenario, Scenario, Scenario) {
    let remote = Scenario::new();
    remote.commit(&[
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", PROJECT),
    ]);
    remote.accepting_pushes();
    let clone = || {
        let clone = Scenario::clone_of(&remote);
        clone.identified();
        clone
    };
    let (a, b) = (clone(), clone());
    (remote, a, b)
}

#[test]
fn sync_prints_what_it_fetched_merged_and_pushed_and_where_head_moved() {
    let (remote, a, b) = clones();
    let put = |clone: &Scenario, at: &str| {
        let output = board_with(
            clone.workdir(),
            None,
            &["put", at, "--json"],
            PROJECT.as_bytes(),
        );
        json(&output)["data"]["commit"].as_str().unwrap().to_owned()
    };
    let base = remote.head().unwrap().id;
    let from_a = put(&a, "/projects/a");
    let from_b = put(&b, "/projects/b");
    assert_eq!(
        text(&board_in(a.workdir(), &["sync"]).stdout),
        format!("fetched origin/main {base}\npushed {from_a}\nHEAD is at {from_a} already\n")
    );
    let output = board_in(b.workdir(), &["sync", "--json"]);
    let data = &json(&output)["data"];
    let merged = data["new"].as_str().unwrap().to_owned();
    assert_eq!(
        *data,
        json!({
            "remote": "origin",
            "branch": "main",
            "fetched": from_a,
            "old": from_b,
            "new": merged,
            "merged": true,
            "conflicts": [],
            "pins": [],
            "failing": [],
            "pushed": true,
            "attempts": 1,
            "kept": [],
        })
    );
    assert_eq!(remote.head().unwrap().id.to_string(), merged);
    let output = board_in(a.workdir(), &["sync"]);
    assert_eq!(
        text(&output.stdout),
        format!("fetched origin/main {merged}\nmoved HEAD {from_a} -> {merged}\n")
    );
    assert!(a.workdir().join("projects/b.json").exists());
}

#[test]
fn a_refused_push_ends_with_gits_reason_and_the_fetch_failure_carries_gits_stderr() {
    let (remote, a, _) = clones();
    remote.write(
        ".git/hooks/pre-receive",
        Item::Executable("#!/bin/sh\nexit 1\n"),
    );
    board_with(
        a.workdir(),
        None,
        &["put", "/projects/a"],
        PROJECT.as_bytes(),
    );
    let output = board_in(a.workdir(), &["sync"]);
    assert_eq!(output.code, 1);
    let stderr = text(&output.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines[0],
        "error: the remote refused the push 3 times, the last time with [remote rejected] (pre-receive hook declined)"
    );
    assert_eq!(lines[2], "  code:  board::sync::gave_up", "{stderr}");
    assert!(lines[1].contains("`board sync --no-push`"), "{stderr}");
    a.unreachable_origin();
    let output = board_in(a.workdir(), &["sync", "--json"]);
    let failure = json(&output);
    assert_eq!(failure["code"], "board::sync::failed");
    assert!(
        failure["fields"]["stderr"]
            .as_str()
            .unwrap()
            .contains("/nowhere/at/all"),
        "{failure}"
    );
}

/// A pre-push hook edits `projects/p.json` while the sync pushes. The push
/// follows the working-tree move, so the edit is an ordinary uncommitted
/// edit: the sync exits 0 and keeps nothing.
#[test]
fn sync_leaves_a_file_edited_during_the_push_as_an_ordinary_edit_and_exits_0() {
    for json_output in [true, false] {
        let (remote, a, _) = clones();
        a.write(
            ".git/config",
            Item::Appended("[core]\n\thooksPath = .git/hooks\n"),
        )
        .write(
            ".git/hooks/pre-push",
            Item::Executable("#!/bin/sh\necho edited > projects/p.json\n"),
        );
        board_with(
            a.workdir(),
            None,
            &["put", "/projects/a"],
            PROJECT.as_bytes(),
        );
        remote.commit(&[
            (".board/board.json", CONFIG),
            (
                ".board/types/lr/project/v1.schema.json",
                r#"{"type": "object"}"#,
            ),
            ("projects/p.json", r#"{"$type": "lr/project/v1", "x": 1}"#),
        ]);
        let arguments: &[&str] = if json_output {
            &["sync", "--json"]
        } else {
            &["sync"]
        };
        let output = board_in(a.workdir(), arguments);
        assert_eq!(output.code, 0, "{}", text(&output.stderr));
        if json_output {
            assert_eq!(json(&output)["data"]["kept"], json!([]));
        } else {
            assert!(!text(&output.stdout).contains("kept"));
        }
        let edited = std::fs::read_to_string(a.workdir().join("projects/p.json")).unwrap();
        assert_eq!(edited, "edited\n");
    }
}

/// A sync that a git merge in progress stops, with the code and the hint
/// that names the way out, before anything changes.
#[test]
fn sync_stops_during_a_git_merge_and_goes_on_once_it_is_aborted() {
    let (remote, a, _) = clones();
    let dir = a.workdir();
    a.write(".git/MERGE_HEAD", Item::File("x\n"));
    let before = a.head().unwrap().id;
    remote.commit(&[
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", PROJECT),
        ("projects/r.json", PROJECT),
    ]);
    for flags in [&["sync"][..], &["sync", "--accept-rewrite"][..]] {
        let output = board_in(dir, flags);
        assert_eq!(output.code, 1);
        let stderr = text(&output.stderr);
        assert!(stderr.contains("code:  board::sync::merging"), "{stderr}");
        assert!(stderr.contains("git merge --abort"), "{stderr}");
        assert_eq!(a.head().unwrap().id, before);
    }
    a.write(".git/MERGE_HEAD", Item::Deleted);
    assert_eq!(board_in(dir, &["sync", "--no-push"]).code, 0);
}

/// A rewritten remote stops the sync with its code every time until a
/// person accepts the rewrite, and a shallow clone is not helped by that.
#[test]
fn sync_stops_for_a_rewritten_remote_until_accepted_and_for_a_shallow_clone_always() {
    let (remote, a, _) = clones();
    let before = a.head().unwrap().id;
    remote.write(".git/refs/heads/main", Item::Deleted);
    let rewritten = remote.commit(&[
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", r#"{"$type": "lr/project/v1", "x": 2}"#),
    ]);
    for _ in 0..2 {
        let output = board_in(a.workdir(), &["sync", "--json"]);
        assert_eq!(output.code, 1);
        assert_eq!(json(&output)["code"], "board::sync::rewound");
        assert!(
            json(&output)["recovery"]["text"]
                .as_str()
                .unwrap()
                .contains("--accept-rewrite")
        );
        assert_eq!(a.head().unwrap().id, before);
    }
    a.write(".git/shallow", Item::File(&format!("{before}\n")));
    let output = board_in(a.workdir(), &["sync", "--accept-rewrite", "--json"]);
    assert_eq!(json(&output)["code"], "board::sync::shallow");
    a.write(".git/shallow", Item::Deleted);
    let output = board_in(
        a.workdir(),
        &["sync", "--accept-rewrite", "--no-push", "--json"],
    );
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(json(&output)["data"]["fetched"], rewritten.to_string());
}

/// The flag's help says what accepting a rewrite does to the commits the
/// rewrite removed.
#[test]
fn the_accept_rewrite_help_says_removed_commits_are_pushed_again_and_a_deliberate_rewrite_needs_a_fresh_clone()
 {
    let (_remote, a, _) = clones();
    let output = board_in(a.workdir(), &["sync", "--help"]);
    let help = text(&output.stdout).replace('\n', " ");
    let help: String = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(help.contains("pushed again"), "{help}");
    assert!(help.contains("fresh clone"), "{help}");
}

/// When this clone edited a file and the remote deleted it, the merge keeps
/// the local edit, and the report says so in both forms.
#[test]
fn sync_reports_the_local_version_kept_when_the_remote_deleted_a_file_this_clone_edited() {
    for json_output in [true, false] {
        let (remote, a, _) = clones();
        board_with(
            a.workdir(),
            None,
            &["put", "/projects/p"],
            br#"{"$type": "lr/project/v1", "x": 1}"#,
        );
        remote.commit(&[
            (".board/board.json", CONFIG),
            (
                ".board/types/lr/project/v1.schema.json",
                r#"{"type": "object"}"#,
            ),
        ]);
        if json_output {
            let output = board_in(a.workdir(), &["sync", "--no-push", "--json"]);
            let conflicts = &json(&output)["data"]["conflicts"];
            assert_eq!(conflicts[0]["kind"], "edit_delete", "{conflicts}");
            assert_eq!(conflicts[0]["kept"], "local", "{conflicts}");
        } else {
            let report = text(&board_in(a.workdir(), &["sync", "--no-push"]).stdout);
            assert!(report.contains("the local version is kept"), "{report}");
            assert!(!report.contains("the remote's version is kept"), "{report}");
        }
    }
}

/// A repository with no commit that accepts pushes, standing in for a new
/// empty remote, and a clone of it, as `git clone` leaves one, whose first
/// commit holds the test board.
pub(super) fn empty_remote() -> (Scenario, Scenario) {
    let remote = Scenario::new();
    remote.accepting_pushes();
    let clone = Scenario::new();
    let config = format!(
        "[remote \"origin\"]\n\turl = {}\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n\
         [branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n",
        remote.path()
    );
    clone.write(".git/config", Item::Appended(&config));
    clone.identified();
    let files = [
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", PROJECT),
    ];
    let first = clone.commit(&files);
    for (path, text) in files {
        clone.write(path, Item::File(text));
    }
    clone.track(first);
    (remote, clone)
}

#[test]
fn the_first_sync_of_a_clone_of_an_empty_remote_prints_that_it_pushed_the_new_branch() {
    let (remote, clone) = empty_remote();
    let first = clone.head().unwrap().id;
    let output = board_in(clone.workdir(), &["sync", "--no-push", "--json"]);
    assert_eq!(output.code, 1);
    assert_eq!(json(&output)["code"], "board::sync::no_branch");
    let output = board_in(clone.workdir(), &["sync"]);
    assert_eq!(output.code, 0, "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        format!("fetched origin/main {first}\npushed {first}\nHEAD is at {first} already\n")
    );
    assert_eq!(remote.head().unwrap().id, first);
}

/// The remote of `clones` with one more commit that changes `projects/p.json`
/// to `value`, so a clone that changed it too conflicts.
fn remote_changes_p(remote: &Scenario, value: u32) -> ObjectId {
    remote.commit(&[
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        (
            "projects/p.json",
            &format!(r#"{{"$type": "lr/project/v1", "x": {value}}}"#),
        ),
    ])
}

/// `board sync --guarded --branch main --no-push --json` in `clone`.
fn guarded(clone: &Scenario) -> Output {
    let arguments = [
        "sync",
        "--guarded",
        "--branch",
        "main",
        "--no-push",
        "--json",
    ];
    board_in(clone.workdir(), &arguments)
}

#[test]
fn a_guarded_sync_refuses_a_conflict_moving_nothing_and_its_twin_without_one_merges_and_pushes_nothing()
 {
    let (remote, a, _) = clones();
    let theirs = remote_changes_p(&remote, 1);
    board_with(
        a.workdir(),
        None,
        &["put", "/projects/p"],
        br#"{"$type": "lr/project/v1", "x": 2}"#,
    );
    let mine = a.head().unwrap().id;
    let output = guarded(&a);
    assert_eq!(output.code, 1, "{}", text(&output.stdout));
    assert_eq!(json(&output)["code"], "board::sync::conflicted");
    assert_eq!(a.head().unwrap().id, mine);
    assert!(!a.workdir().join(".board/conflicts").exists());
    // The twin: the clone's commit touches another file, so it merges.
    let (remote, a, _) = clones();
    let theirs_twin = remote_changes_p(&remote, 1);
    board_with(
        a.workdir(),
        None,
        &["put", "/projects/a"],
        PROJECT.as_bytes(),
    );
    let output = guarded(&a);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    let data = &json(&output)["data"];
    assert_eq!(data["fetched"], theirs_twin.to_string());
    assert_eq!(data["merged"], true);
    assert_eq!(data["pushed"], false);
    assert_eq!(remote.head().unwrap().id, theirs_twin);
    assert_eq!(a.head().unwrap().id.to_string(), data["new"]);
    let _ = theirs;
}

#[test]
fn a_guarded_sync_refuses_another_branch_before_it_fetches_and_its_twin_on_the_branch_syncs() {
    let (remote, a, _) = clones();
    let theirs = remote_changes_p(&remote, 1);
    let head = a.head().unwrap().id;
    a.write(".git/HEAD", Item::File("ref: refs/heads/other\n"));
    a.write(".git/refs/heads/other", Item::File(&format!("{head}\n")));
    let output = guarded(&a);
    assert_eq!(json(&output)["code"], "board::sync::other_branch");
    let tracking = std::fs::read_to_string(a.workdir().join(".git/refs/remotes/origin/main"));
    assert_ne!(tracking.unwrap().trim(), theirs.to_string());
    a.write(".git/HEAD", Item::File("ref: refs/heads/main\n"));
    let output = guarded(&a);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    assert_eq!(json(&output)["data"]["new"], theirs.to_string());
}

#[test]
fn a_guarded_sync_refuses_a_staged_change_and_leaves_it_and_its_twin_syncs() {
    let (remote, a, _) = clones();
    let theirs = remote.commit(&[
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", PROJECT),
        ("projects/q.json", PROJECT),
    ]);
    let before = a.head().unwrap().id;
    let staged = a.commit(&[
        (".board/board.json", CONFIG),
        (
            ".board/types/lr/project/v1.schema.json",
            r#"{"type": "object"}"#,
        ),
        ("projects/p.json", r#"{"$type": "lr/project/v1", "x": 9}"#),
    ]);
    a.track(staged);
    a.write(".git/refs/heads/main", Item::File(&format!("{before}\n")));
    let index = a.index();
    let output = guarded(&a);
    assert_eq!(json(&output)["code"], "board::sync::staged");
    assert_eq!(a.index(), index);
    assert_eq!(a.head().unwrap().id, before);
    a.track(before);
    let output = guarded(&a);
    assert_eq!(output.code, 0, "{}", text(&output.stdout));
    assert_eq!(json(&output)["data"]["new"], theirs.to_string());
}

#[test]
fn guarded_needs_a_branch_and_a_branch_needs_guarded_and_both_together_are_admitted() {
    let (_remote, a, _) = clones();
    for arguments in [
        &["sync", "--guarded", "--no-push"][..],
        &["sync", "--branch", "main", "--no-push"][..],
        &["sync", "--guarded", "--branch", "main", "--accept-rewrite"][..],
    ] {
        let output = board_in(a.workdir(), arguments);
        assert_eq!(output.code, 2, "{arguments:?}: {}", text(&output.stderr));
    }
    assert_eq!(guarded(&a).code, 0);
}

#[test]
fn unless_fetched_within_skips_a_fresh_fetch_and_conflicts_with_guarded_and_accept_rewrite() {
    let (remote, a, _) = clones();
    let base = remote.head().unwrap().id.to_string();
    let within = ["sync", "--json", "--unless-fetched-within", "30"];
    let first = json(&board_in(a.workdir(), &within));
    assert_eq!(first["data"]["attempts"], 1, "{first}");
    let again = json(&board_in(a.workdir(), &within));
    assert_eq!(
        (&again["data"]["attempts"], &again["data"]["new"]),
        (&json!(0), &json!(base)),
        "{again}"
    );
    let plain = json(&board_in(a.workdir(), &["sync", "--json"]));
    assert_eq!(plain["data"]["attempts"], 1, "{plain}");
    for arguments in [
        &["sync", "--unless-fetched-within", "30", "--accept-rewrite"][..],
        &[
            "sync",
            "--unless-fetched-within",
            "30",
            "--guarded",
            "--branch",
            "main",
        ][..],
    ] {
        let output = board_in(a.workdir(), arguments);
        assert_eq!(output.code, 2, "{arguments:?}: {}", text(&output.stderr));
    }
}
