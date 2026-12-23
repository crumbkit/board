//! How many files git's index tracks, read from its header, which decides
//! how long a run waits for a busy index (docs/architecture/index.md).

use super::*;

/// The 12-byte header of a git index that tracks `count` files: its
/// signature, version 2 and the entry count, each number big-endian.
fn header(count: u32) -> Vec<u8> {
    let mut bytes = b"DIRC".to_vec();
    bytes.extend_from_slice(&2_u32.to_be_bytes());
    bytes.extend_from_slice(&count.to_be_bytes());
    bytes
}

#[test]
fn the_tracked_count_is_the_entry_count_of_the_index_git_writes() {
    let scenario = Scenario::new();
    let commit = scenario.commit(&[("a.json", "{}"), ("d/b.json", "[]"), ("c.md", "c")]);
    scenario.track(commit);
    assert_eq!(scenario.index().len(), 3);
    assert_eq!(scenario.open().tracked_files(), 3);
}

#[test]
fn the_tracked_count_is_read_from_the_header_alone() {
    let scenario = Scenario::new();
    scenario.commit(&[("a.json", "{}")]);
    scenario.write(".git/index", Item::Bytes(&header(55_130)));
    assert_eq!(scenario.open().tracked_files(), 55_130);
}

#[test]
fn a_repository_without_an_index_or_with_one_git_cannot_read_tracks_nothing() {
    let scenario = Scenario::new();
    scenario.commit(&[("a.json", "{}")]);
    assert!(!scenario.workdir().join(".git/index").exists());
    assert_eq!(scenario.open().tracked_files(), 0);
    scenario.write(".git/index", Item::File("not an index"));
    assert_eq!(scenario.open().tracked_files(), 0);
    scenario.write(".git/index", Item::Bytes(b"DIRC\0\0"));
    assert_eq!(scenario.open().tracked_files(), 0);
}

#[test]
fn a_linked_worktree_counts_the_index_in_its_own_git_directory() {
    let scenario = Scenario::new();
    let pinned = scenario.commit(&[("x.json", "1")]);
    // A linked worktree as `git worktree add --detach` lays it out: its
    // `.git` is a file naming a git directory inside the main one, which
    // holds the worktree's own index.
    let linked = format!("{}/linked", scenario.path());
    let git_dir = format!("{}/.git/worktrees/linked", scenario.path());
    scenario
        .write(".git/index", Item::Bytes(&header(7)))
        .write(
            ".git/worktrees/linked/HEAD",
            Item::File(&format!("{pinned}\n")),
        )
        .write(".git/worktrees/linked/commondir", Item::File("../..\n"))
        .write(
            ".git/worktrees/linked/gitdir",
            Item::File(&format!("{linked}/.git\n")),
        )
        .write(".git/worktrees/linked/index", Item::Bytes(&header(48_000)))
        .write("linked/.git", Item::File(&format!("gitdir: {git_dir}\n")))
        .write("linked/x.json", Item::File("1"));
    let repository = Repository::open(std::path::Path::new(&linked)).unwrap();
    assert_eq!(repository.tracked_files(), 48_000);
    assert_eq!(scenario.open().tracked_files(), 7);
}
