//! Walking every board reachable through mounts with a cache that keeps
//! each source's list of pointers and its decision.

use std::collections::HashMap;

use board_model::Digest;

use super::*;
use crate::{Cache, GitError, Held, Probed, Reached, TreeRow, TreeRows};

/// The facts of a source: the physical paths that hold a pointer, and a
/// marker for each path the facts leave out ([`unknown`]).
type Facts = HashSet<String>;

/// A cache in memory. A mounted source holds a pointer at each physical
/// path in `pointing`, its facts leave out each path in `unknown`, and
/// every decision is kept or none is.
#[derive(Default)]
struct Memory {
    trees: HashMap<ObjectId, Vec<TreeRow>>,
    pointers: HashMap<Digest, Vec<Held>>,
    kept: bool,
    pointing: Facts,
    unknown: Facts,
    probes: HashMap<Digest, Result<Probed, Code>>,
}

/// The fact that marks `path` as one the facts leave out.
fn unknown(path: &str) -> String {
    format!("?{path}")
}

impl Cache for Memory {
    type Error = GitError;
    type Facts = Facts;

    fn has_tree(&mut self, tree: ObjectId) -> bool {
        self.trees.contains_key(&tree)
    }

    fn put_tree(&mut self, tree: &TreeRows) -> Result<(), GitError> {
        self.trees.insert(tree.id, tree.rows.clone());
        Ok(())
    }

    fn rows(&mut self, tree: ObjectId) -> Option<Vec<TreeRow>> {
        self.trees.get(&tree).cloned()
    }

    fn facts(
        &mut self,
        _: &Repository,
        _: &Source,
        _: &LogicalPath,
        entries: &[Entry],
    ) -> Result<Facts, GitError> {
        let pointing = |entry: &&Entry| self.pointing.contains(&entry.path);
        let left_out = (entries.iter())
            .filter(|entry| self.unknown.contains(&entry.path))
            .map(|entry| unknown(&entry.path));
        Ok(entries
            .iter()
            .filter(pointing)
            .map(|entry| entry.path.clone())
            .chain(left_out)
            .collect())
    }

    fn is_pointer(facts: &Facts, path: &str) -> bool {
        facts.contains(path)
    }

    fn complete(facts: &Facts, entries: &[Entry]) -> bool {
        !(entries.iter()).any(|entry| facts.contains(&unknown(&entry.path)))
    }

    fn pointers(&mut self, scan: &Digest) -> Option<Vec<Held>> {
        self.pointers.get(scan).cloned()
    }

    fn put_pointers(&mut self, scan: &Digest, held: &[Held]) -> Result<(), GitError> {
        self.pointers.insert(*scan, held.to_vec());
        Ok(())
    }

    fn kept(&mut self, _: &Digest) -> bool {
        self.kept
    }

    fn probe(&mut self, stamp: &Digest) -> Option<Result<Probed, Code>> {
        self.probes.get(stamp).cloned()
    }

    fn put_probe(&mut self, stamp: &Digest, probed: &Result<Probed, Code>) -> Result<(), GitError> {
        self.probes.insert(*stamp, probed.clone());
        Ok(())
    }
}

/// A board whose working tree mounts, at `/m`, a library that holds `p.json`.
fn mounting() -> (Scenario, Scenario) {
    let library = Scenario::new();
    let commit = library.commit(&[("p.json", "{}")]);
    let board = Scenario::new();
    let mount = format!(
        r#"{{"$type": "board/mount/v1", "repo": "{}", "follow": "main", "commit": "{commit}"}}"#,
        library.path()
    );
    board.write("m.json", Item::File(&mount));
    (board, library)
}

/// Walks the mounts of `board`'s working tree as the build `test`.
fn walk_mounts(board: &Scenario, cache: &mut Memory, skip_kept: bool) -> Reached<Facts> {
    let entries = board.open().walk(&Source::WorkingTree).unwrap();
    let facts = Facts::from(["m.json".to_owned()]);
    (board.repositories())
        .walk_mounts(&entries, &facts, cache, ("test", skip_kept), None)
        .unwrap()
}

#[test]
fn a_walk_that_skips_kept_sources_walks_a_listed_source_only_when_its_decision_is_not_kept() {
    let (board, _library) = mounting();
    let mut cache = Memory::default();
    let first = walk_mounts(&board, &mut cache, true);
    assert!(
        first.sources[0].walked.is_some(),
        "an unlisted source is walked"
    );
    for (kept, walked) in [(true, false), (false, true)] {
        cache.kept = kept;
        let reached = walk_mounts(&board, &mut cache, true);
        assert_eq!(reached.sources[0].kept, kept);
        assert_eq!(reached.sources[0].walked.is_some(), walked, "kept: {kept}");
    }
}

#[test]
fn a_source_whose_pointer_cannot_be_read_keeps_no_pointer_list_and_no_key_and_its_readable_twin_keeps_both()
 {
    for (lost, kept) in [(true, false), (false, true)] {
        let (board, library) = mounting();
        if lost {
            let hex = library.blob("{}").to_string();
            let object = format!(".git/objects/{}/{}", &hex[..2], &hex[2..]);
            library.write(&object, Item::Deleted);
        }
        let mut cache = Memory::default();
        cache.pointing.insert("p.json".to_owned());
        let reached = walk_mounts(&board, &mut cache, false);
        assert_eq!(reached.sources[0].key.is_some(), kept, "lost: {lost}");
        let listed = cache.pointers.contains_key(&reached.sources[0].scan);
        assert_eq!(listed, kept, "lost: {lost}");
    }
}

#[test]
fn a_second_walk_opens_no_mounted_repository_and_finds_what_the_first_found() {
    let (board, _library) = mounting();
    let mut cache = Memory::default();
    let first = walk_mounts(&board, &mut cache, false);
    // A kept decision, so the second walk need not walk the source.
    cache.kept = true;
    let repositories = board.repositories();
    let entries = board.open().walk(&Source::WorkingTree).unwrap();
    let facts = Facts::from(["m.json".to_owned()]);
    let second =
        (repositories.walk_mounts(&entries, &facts, &mut cache, ("test", true), None)).unwrap();
    assert_eq!(repositories.opened(), 0);
    assert_eq!(second.points, first.points);
    assert_eq!(second.sources[0].repository, first.sources[0].repository);
}

#[test]
fn a_walk_reaches_a_mount_read_at_a_checkout_at_that_commit_and_its_twin_at_its_pin() {
    let (board, library) = mounting();
    let pinned = library.head().unwrap().id;
    let head = library.commit(&[("p.json", "{}"), ("q.json", "{}")]);
    let entries = board.open().walk(&Source::WorkingTree).unwrap();
    let facts = Facts::from(["m.json".to_owned()]);
    for (checkout, reached) in [(Some(head), head), (None, pinned)] {
        let mut repositories = board.repositories();
        if let Some(head) = checkout {
            repositories.read_at(crate::Checkout {
                pointer: "m.json".to_owned(),
                commit: head,
            });
        }
        let walked = (repositories.walk_mounts(
            &entries,
            &facts,
            &mut Memory::default(),
            ("test", false),
            None,
        ))
        .unwrap();
        let commits: Vec<ObjectId> = walked
            .sources
            .iter()
            .map(|mounted| mounted.commit)
            .collect();
        assert_eq!(commits, [reached], "{checkout:?}");
        assert_eq!(walked.points[0].target, Ok(reached));
    }
}

/// A mount of the repository at `repo` at `commit`.
fn mount_of(repo: &str, commit: ObjectId) -> String {
    format!(
        r#"{{"$type": "board/mount/v1", "repo": "{repo}", "follow": "main", "commit": "{commit}"}}"#
    )
}

/// A linked worktree of `main`, as `git worktree add --detach` lays it out,
/// at `linked` in another repository's working tree, checked out at `commit`.
/// It returns that repository, which must outlive the worktree, and the
/// worktree's path.
fn linked_worktree(main: &Scenario, commit: ObjectId) -> (Scenario, String) {
    let host = Scenario::new();
    let linked = format!("{}/linked", host.path());
    let git_dir = format!("{}/.git/worktrees/linked", main.path());
    main.write(
        ".git/worktrees/linked/HEAD",
        Item::File(&format!("{commit}\n")),
    )
    .write(".git/worktrees/linked/commondir", Item::File("../..\n"))
    .write(
        ".git/worktrees/linked/gitdir",
        Item::File(&format!("{linked}/.git\n")),
    );
    host.write("linked/.git", Item::File(&format!("gitdir: {git_dir}\n")));
    (host, linked)
}

/// `scenario` with `url` as its `origin`.
fn originating(scenario: &Scenario, url: &str) {
    let remote = format!("[remote \"origin\"]\n\turl = {url}\n");
    scenario.write(".git/config", Item::Appended(&remote));
}

/// A board R that mounts B at `/b` and C at `/c`, where C's one commit holds
/// `peer.json`, the pointer `peer` gives the commit B was mounted at.
struct Triangle {
    board: Scenario,
    b: (Scenario, ObjectId),
    c: (Scenario, ObjectId),
}

impl Triangle {
    fn new(peer: impl FnOnce(&Scenario, &Scenario, ObjectId) -> String) -> Self {
        let board = Scenario::new();
        let b = Scenario::new();
        let b_commit = b.commit(&[("b.json", "{}")]);
        let c = Scenario::new();
        let pointer = peer(&board, &b, b_commit);
        let c_commit = c.commit(&[("c.json", "{}"), ("peer.json", &pointer)]);
        board
            .write("r.json", Item::File("{}"))
            .write("b.json", Item::File(&mount_of(&b.path(), b_commit)))
            .write("c.json", Item::File(&mount_of(&c.path(), c_commit)));
        Self {
            board,
            b: (b, b_commit),
            c: (c, c_commit),
        }
    }

    /// The walk, and how many repositories it opened from disk.
    fn walk(&self) -> (Reached<Facts>, usize) {
        let mut cache = Memory {
            pointing: Facts::from(["peer.json".to_owned()]),
            ..Memory::default()
        };
        let entries = self.board.open().walk(&Source::WorkingTree).unwrap();
        let facts = Facts::from(["b.json".to_owned(), "c.json".to_owned()]);
        let repositories = self.board.repositories();
        let reached = repositories
            .walk_mounts(&entries, &facts, &mut cache, ("test", false), None)
            .unwrap();
        (reached, repositories.opened())
    }
}

/// Each walked source's commit, by route.
fn routes(reached: &Reached<Facts>) -> Vec<(String, ObjectId)> {
    let mut routes: Vec<(String, ObjectId)> = (reached.sources.iter())
        .map(|mounted| (mounted.route.to_string(), mounted.commit))
        .collect();
    routes.sort();
    routes
}

/// What the pointer `peer.json` in the commit `c` reaches.
fn peer(reached: &Reached<Facts>, c: ObjectId) -> Result<ObjectId, Code> {
    let at =
        |point: &&crate::MountPoint| point.source == Source::Commit(c) && point.path == "peer.json";
    reached.points.iter().find(at).unwrap().target
}

#[test]
fn a_mount_of_a_linked_worktree_of_the_root_is_a_cycle_and_a_second_mount_of_a_sibling_is_walked() {
    let mut _host = None;
    let refused = Triangle::new(|board, _, _| {
        let r_commit = board.commit(&[("r.json", "{}")]);
        let (host, worktree) = linked_worktree(board, r_commit);
        _host = Some(host);
        mount_of(&worktree, r_commit)
    });
    let (reached, opened) = refused.walk();
    let (b, c) = (refused.b.1, refused.c.1);
    assert_eq!(
        routes(&reached),
        [("/b".to_owned(), b), ("/c".to_owned(), c)],
        "the root's records appear once, from its working tree"
    );
    assert_eq!(peer(&reached, c), Err(Code::MountCycle));
    assert_eq!(opened, 3, "B, C and the linked worktree, each once");

    let admitted = Triangle::new(|_, b, _| mount_of(&b.path(), b.commit(&[("b2.json", "{}")])));
    let (reached, opened) = admitted.walk();
    let (b, c) = (admitted.b.1, admitted.c.1);
    let again = peer(&reached, c).unwrap();
    assert_ne!(again, b);
    assert_eq!(
        routes(&reached),
        [
            ("/b".to_owned(), b),
            ("/c".to_owned(), c),
            ("/c/peer".to_owned(), again)
        ],
        "B beside C is not above it"
    );
    assert_eq!(opened, 2, "B and C, each once");
}

#[test]
fn a_mount_of_a_clone_of_the_root_with_its_origin_is_a_cycle_and_one_with_another_origin_is_walked()
{
    let origin = "https://github.com/example-org/r.git";
    for (url, cycle) in [
        ("git@github.com:example-org/r", true),
        ("https://github.com/example-org/other.git", false),
    ] {
        let mut _clone = None;
        let triangle = Triangle::new(|board, _, _| {
            originating(board, origin);
            let clone = Scenario::new();
            originating(&clone, url);
            let commit = clone.commit(&[("r.json", "{}")]);
            let pointer = mount_of(&clone.path(), commit);
            _clone = Some(clone);
            pointer
        });
        let (reached, _) = triangle.walk();
        let c = triangle.c.1;
        assert_eq!(
            peer(&reached, c).is_err_and(|code| code == Code::MountCycle),
            cycle,
            "{url}"
        );
        assert_eq!(reached.sources.len(), if cycle { 2 } else { 3 }, "{url}");
    }
}

#[test]
fn two_boards_that_mount_each_other_at_successive_commits_are_each_walked_once() {
    let (a, b) = (Scenario::new(), Scenario::new());
    let b1 = b.commit(&[("b.json", "{}")]);
    let a1 = a.commit(&[("a.json", "{}"), ("peer.json", &mount_of(&b.path(), b1))]);
    let b2 = b.commit(&[("b.json", "{}"), ("peer.json", &mount_of(&a.path(), a1))]);
    a.write("a.json", Item::File("{}"))
        .write("peer.json", Item::File(&mount_of(&b.path(), b2)));
    let mut cache = Memory {
        pointing: Facts::from(["peer.json".to_owned()]),
        ..Memory::default()
    };
    let entries = a.open().walk(&Source::WorkingTree).unwrap();
    let facts = Facts::from(["peer.json".to_owned()]);
    let reached = (a.repositories())
        .walk_mounts(&entries, &facts, &mut cache, ("test", false), None)
        .unwrap();
    assert_eq!(routes(&reached), [("/peer".to_owned(), b2)]);
    assert_eq!(peer(&reached, b2), Err(Code::MountCycle));
}

#[test]
fn repositories_whose_relative_origins_name_different_directories_are_two_and_the_same_one_is_one()
{
    let (first, second) = (Scenario::new(), Scenario::new());
    let (a, b, c) = (
        Scenario::within(&first),
        Scenario::within(&first),
        Scenario::within(&second),
    );
    for scenario in [&a, &b, &c] {
        originating(scenario, "../upstream");
    }
    let identity = |scenario: &Scenario| scenario.open().identity();
    assert!(identity(&a).same(&identity(&b)), "both name first/upstream");
    assert!(!identity(&a).same(&identity(&c)), "c names second/upstream");
}

/// A pointer another process rewrites between the walk and the read of its
/// bytes is a mount at its new pin, not a missing mount: a notes repo that
/// each of several concurrent `notes add` calls re-pins would otherwise
/// vanish from the others' listings while it is rewritten.
#[test]
fn a_pointer_rewritten_after_the_walk_is_a_mount_at_its_new_pin() {
    let (board, library) = mounting();
    let entries = board.open().walk(&Source::WorkingTree).unwrap();
    let newer = library.commit(&[("p.json", "{}"), ("q.json", "{}")]);
    board.write("m.json", Item::File(&mount_of(&library.path(), newer)));
    let facts = Facts::from(["m.json".to_owned()]);
    let reached = (board.repositories())
        .walk_mounts(
            &entries,
            &facts,
            &mut Memory::default(),
            ("test", false),
            None,
        )
        .unwrap();
    assert_eq!(routes(&reached), [("/m".to_owned(), newer)]);
}

/// The working tree's mount pointers are read from the list the cache keeps
/// for their paths and blobs: with the file gone after the walk, a second
/// walk still finds the mount the first one read.
#[test]
fn a_warm_run_reads_no_mount_record_whose_blob_is_unchanged() {
    let (board, library) = mounting();
    let commit = library.head().unwrap().id;
    let entries = board.open().walk(&Source::WorkingTree).unwrap();
    let facts = Facts::from(["m.json".to_owned()]);
    let mut cache = Memory::default();
    let walk = |cache: &mut Memory| {
        (board.repositories())
            .walk_mounts(&entries, &facts, cache, ("test", false), None)
            .unwrap()
    };
    assert_eq!(routes(&walk(&mut cache)), [("/m".to_owned(), commit)]);
    board.write("m.json", Item::Deleted);
    assert_eq!(routes(&walk(&mut cache)), [("/m".to_owned(), commit)]);
}

/// The twin: a pointer whose blob changed is read again, and the walk
/// reaches the commit it now pins.
#[test]
fn a_rewritten_mount_record_is_read_again_and_its_new_commit_used() {
    let (board, library) = mounting();
    let facts = Facts::from(["m.json".to_owned()]);
    let mut cache = Memory::default();
    let walk = |cache: &mut Memory| {
        let entries = board.open().walk(&Source::WorkingTree).unwrap();
        (board.repositories())
            .walk_mounts(&entries, &facts, cache, ("test", false), None)
            .unwrap()
    };
    let first = library.head().unwrap().id;
    assert_eq!(routes(&walk(&mut cache)), [("/m".to_owned(), first)]);
    let newer = library.commit(&[("p.json", "{}"), ("q.json", "{}")]);
    board.write("m.json", Item::File(&mount_of(&library.path(), newer)));
    assert_eq!(routes(&walk(&mut cache)), [("/m".to_owned(), newer)]);
}

/// A board whose working tree mounts one library twice, at `/m` and `/n`,
/// at two of its commits.
fn mounting_twice() -> (Scenario, Scenario) {
    let (board, library) = mounting();
    let newer = library.commit(&[("p.json", "{}"), ("q.json", "{}")]);
    board.write("n.json", Item::File(&mount_of(&library.path(), newer)));
    (board, library)
}

/// Walks the mounts of `board`, whose pointers are `m.json` and `n.json`,
/// with fresh repositories, skipping each source whose decision `cache`
/// keeps: the walk and how many repositories it stamped and opened.
fn walk_twice_mounted(board: &Scenario, cache: &mut Memory) -> (Reached<Facts>, usize, usize) {
    let entries = board.open().walk(&Source::WorkingTree).unwrap();
    let facts = Facts::from(["m.json".to_owned(), "n.json".to_owned()]);
    let repositories = board.repositories();
    let reached =
        (repositories.walk_mounts(&entries, &facts, cache, ("test", true), None)).unwrap();
    (reached, repositories.stamped(), repositories.opened())
}

#[test]
fn one_run_stamps_each_mounted_repository_once() {
    let (board, _library) = mounting_twice();
    let (reached, stamped, _) = walk_twice_mounted(&board, &mut Memory::default());
    assert_eq!(reached.sources.len(), 2);
    assert_eq!(stamped, 1, "two mounts of one repository");
}

/// The twin: what one run stamped is not kept for the next, so a config
/// edit between runs opens the repository again.
#[test]
fn a_config_edit_between_runs_opens_the_repository_again() {
    let (board, library) = mounting_twice();
    let mut cache = Memory {
        kept: true,
        ..Memory::default()
    };
    walk_twice_mounted(&board, &mut cache);
    let (_, _, opened) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened, 0, "nothing changed");
    originating(&library, "https://example.com/library.git");
    let (reached, _, opened) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened, 1, "its config edited");
    assert_eq!(reached.sources.len(), 2);
}

/// A source listed under the key that holds its repository's objects, and
/// walked again while that repository still lacks the blob the facts left
/// out, keeps the objects stamp and that key, so its decision is kept
/// under them.
#[test]
fn a_source_walked_again_while_its_repository_still_lacks_a_blob_keeps_its_objects_key() {
    let (board, library) = mounting();
    let lacking = library.commit(&[("p.json", "{}"), ("q.json", "lost")]);
    board.write("m.json", Item::File(&mount_of(&library.path(), lacking)));
    let hex = library.blob("lost").to_string();
    library.write(
        &format!(".git/objects/{}/{}", &hex[..2], &hex[2..]),
        Item::Deleted,
    );
    let mut cache = Memory {
        unknown: Facts::from(["q.json".to_owned()]),
        ..Memory::default()
    };
    let first = walk_mounts(&board, &mut cache, false);
    assert!(first.sources[0].walked.is_some(), "nothing listed yet");
    let second = walk_mounts(&board, &mut cache, false);
    let mounted = &second.sources[0];
    assert!(mounted.walked.is_some(), "walked again");
    assert!(mounted.objects.is_some(), "the blob is still lacking");
    assert!(mounted.lacking.is_some(), "the blob is still lacking");
}

/// A board whose working tree mounts, at `/m`, the git directory of a
/// library that holds `p.json`. The git directory holds no `.git` entry,
/// so its stamp reads it as a bare repository.
fn mounting_a_git_directory() -> (Scenario, Scenario) {
    let library = Scenario::new();
    let commit = library.commit(&[("p.json", "{}")]);
    let board = Scenario::new();
    let repo = format!("{}/.git", library.path());
    board.write("m.json", Item::File(&mount_of(&repo, commit)));
    (board, library)
}

/// A mount that names a git directory is stamped as a bare repository, so
/// a second run opens it no more; one whose git directory holds a `.git`
/// that cannot be read is opened again, since what that file says is not
/// known.
#[test]
fn a_second_run_opens_no_mounted_git_directory_and_one_holding_an_unreadable_git_file_again() {
    for unreadable in [false, true] {
        let (board, library) = mounting_a_git_directory();
        if unreadable {
            library.write(".git/.git", Item::Unreadable("gitdir: elsewhere\n"));
        }
        let mut cache = Memory {
            kept: true,
            ..Memory::default()
        };
        let (first, _, _) = walk_twice_mounted(&board, &mut cache);
        assert_eq!(first.sources.len(), 1, "unreadable: {unreadable}");
        let (_, _, opened) = walk_twice_mounted(&board, &mut cache);
        assert_eq!(opened, usize::from(unreadable), "unreadable: {unreadable}");
    }
}

/// A repository whose `commondir` names its common directory in bytes that
/// are not UTF-8, which git reads and the stamp cannot, is opened again by
/// a second run. macOS refuses such a name, so the test runs on Linux only.
#[cfg(target_os = "linux")]
#[test]
fn a_second_run_opens_a_repository_whose_commondir_the_stamp_cannot_read_again() {
    use std::os::unix::ffi::OsStrExt as _;
    let (board, library) = mounting_twice();
    let name = std::ffi::OsStr::from_bytes(b"common\xff");
    std::os::unix::fs::symlink(".", library.workdir().join(".git").join(name)).unwrap();
    library.write(".git/commondir", Item::Bytes(b"common\xff\n"));
    let mut cache = Memory {
        kept: true,
        ..Memory::default()
    };
    let (first, _, _) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(first.sources.len(), 2, "git reads the repository");
    let (_, _, opened) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened, 1);
}

#[test]
fn negative_probe_caches_missing_commit_and_invalidates_when_commit_appears() {
    let library = Scenario::new();
    let _first = library.commit(&[("a.json", "{}")]);
    let other = Scenario::new();
    let missing_commit = other.commit(&[("p.json", "{}")]);
    let board = Scenario::new();
    board.write(
        "m.json",
        Item::File(&mount_of(&library.path(), missing_commit)),
    );
    let mut cache = Memory {
        kept: true,
        ..Memory::default()
    };
    let (first, _, opened_first) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened_first, 1);
    assert_eq!(first.points[0].target, Err(Code::MountCommitMissing));

    let (second, _, opened_second) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened_second, 0, "negative probe hit avoids reopening");
    assert_eq!(second.points[0].target, Err(Code::MountCommitMissing));

    // Fetch missing_commit into library; pack or loose object changes stamp.
    let status = std::process::Command::new("git")
        .args(["-C", &library.path(), "fetch", "-q", &other.path(), "HEAD"])
        .status()
        .unwrap();
    assert!(status.success());

    let (third, _, opened_third) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(
        opened_third, 1,
        "negative probe invalidated once commit fetched"
    );
    assert_eq!(third.points[0].target, Ok(missing_commit));
}

#[test]
fn negative_probe_caches_missing_repo_and_invalidates_when_repo_appears() {
    let parent = tempfile::tempdir().unwrap();
    let target = parent.path().join("absent-repo");
    let source = Scenario::new();
    let commit = source.commit(&[("p.json", "{}")]);
    let board = Scenario::new();
    board.write(
        "m.json",
        Item::File(&mount_of(&target.to_string_lossy(), commit)),
    );
    let mut cache = Memory {
        kept: true,
        ..Memory::default()
    };
    let (first, _, _) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(first.points[0].target, Err(Code::MountRepoMissing));
    assert_eq!(cache.probes.len(), 1, "missing repo probe cached");

    let (second, _, opened_second) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened_second, 0);
    assert_eq!(second.points[0].target, Err(Code::MountRepoMissing));

    let status = std::process::Command::new("git")
        .args(["clone", "-q", &source.path(), &target.to_string_lossy()])
        .status()
        .unwrap();
    assert!(status.success());

    let (third, _, opened_third) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(
        opened_third, 1,
        "negative probe invalidated once repo created"
    );
    assert_eq!(third.points[0].target, Ok(commit));
}

#[test]
fn negative_probe_does_not_cache_missing_commit_when_alternates_exist() {
    let alternate = Scenario::new();
    let _alt_init = alternate.commit(&[("alt.json", "{}")]);
    let library = Scenario::new();
    let _lib_init = library.commit(&[("a.json", "{}")]);
    let alt_objects = format!("{}/.git/objects\n", alternate.path());
    library.write(".git/objects/info/alternates", Item::File(&alt_objects));

    let other = Scenario::new();
    let missing_commit = other.commit(&[("p.json", "{}")]);
    let board = Scenario::new();
    board.write(
        "m.json",
        Item::File(&mount_of(&library.path(), missing_commit)),
    );
    let mut cache = Memory {
        kept: true,
        ..Memory::default()
    };

    let (first, _, opened_first) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened_first, 1);
    assert_eq!(first.points[0].target, Err(Code::MountCommitMissing));
    assert!(
        cache.probes.is_empty(),
        "MountCommitMissing must not be cached when objects/info/alternates exists"
    );

    let (second, _, opened_second) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(
        opened_second, 1,
        "re-opened instead of returning stale miss"
    );
    assert_eq!(second.points[0].target, Err(Code::MountCommitMissing));

    // Fetch missing_commit into the alternate store ONLY; library's own
    // objects/pack and objects/info/alternates do not change.
    let status = std::process::Command::new("git")
        .args([
            "-C",
            &alternate.path(),
            "fetch",
            "-q",
            &other.path(),
            "HEAD",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let (third, _, opened_third) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened_third, 1);
    assert_eq!(
        third.points[0].target,
        Ok(missing_commit),
        "commit fetched into alternate store is found immediately"
    );
}

#[test]
fn negative_probe_does_not_cache_missing_repo_when_dot_git_exists_without_head() {
    let library = Scenario::new();
    let commit = library.commit(&[("p.json", "{}")]);
    let head_path = library.workdir().join(".git/HEAD");
    let head_bytes = std::fs::read(&head_path).unwrap();
    std::fs::remove_file(&head_path).unwrap();

    let board = Scenario::new();
    board.write("m.json", Item::File(&mount_of(&library.path(), commit)));
    let mut cache = Memory {
        kept: true,
        ..Memory::default()
    };

    let (first, _, _) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(first.points[0].target, Err(Code::MountRepoMissing));
    assert!(
        cache.probes.is_empty(),
        "MountRepoMissing must not be cached when .git already exists"
    );

    // Restore .git/HEAD without touching .git/config or .git's inode.
    std::fs::write(&head_path, head_bytes).unwrap();

    let (second, _, opened_second) = walk_twice_mounted(&board, &mut cache);
    assert_eq!(opened_second, 1);
    assert_eq!(
        second.points[0].target,
        Ok(commit),
        "repo becomes readable once .git/HEAD is restored"
    );
}
