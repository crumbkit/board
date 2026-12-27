//! A repository's own config cannot turn off the checks that keep Board's
//! writes out of git's directory. `core.protectHFS` and `core.protectNTFS`
//! decide which spellings of `.git` gix refuses in a tree it builds, such
//! as `.g\u{200c}it`, which HFS+ opens as `.git`, or `GIT~1`, NTFS's short
//! name for it. A put and a sync refuse every spelling whatever the
//! config says.

use std::time::Duration;

use gix::objs::tree::EntryKind;

use super::modes::git;
use super::*;
use crate::{Deadline, GIT_DEADLINE, SyncError};

/// The config lines that turn off gix's and git's HFS+ and NTFS checks.
const PROTECTIONS_OFF: &str = "[core]\n\tprotectHFS = false\n\tprotectNTFS = false\n";

/// Names that git's directory opens as on HFS+ or NTFS.
const GIT_SPELLINGS: [&str; 3] = [".GIT", ".g\u{200c}it", "GIT~1"];

#[test]
fn a_config_that_turns_path_protections_off_still_refuses_a_put_into_git() {
    let scenario = Scenario::new();
    scenario
        .write(".git/config", Item::Appended(PROTECTIONS_OFF))
        .write("tasks/a.json", Item::File("{}"));
    let repository = scenario.repositories();
    for name in GIT_SPELLINGS {
        let mut snapshot = repository.snapshot().unwrap();
        let at = path(&format!("/{name}/x"));
        let error = snapshot.target(&at, false).unwrap_err();
        assert!(
            matches!(error, WriteError::InGit { .. }),
            "{name}: {error:?}"
        );
        assert_eq!(error.code(), Code::PathMalformed, "{name}");
        assert_eq!(
            error.to_string(),
            format!("/{name}/x cannot be written: {name}/x.json would be in git's own directory")
        );
        assert_eq!(error.fields(), board_model::Fields::at(&at), "{name}");
    }
}

#[test]
fn a_config_that_turns_path_protections_off_still_refuses_a_fetched_tree_into_git() {
    for name in GIT_SPELLINGS {
        let remote = Scenario::new();
        remote.commit(&[("a.json", "{}")]);
        let clone = Scenario::clone_of(&remote);
        remote.write(".git/config", Item::Appended(PROTECTIONS_OFF));
        clone.write(".git/config", Item::Appended(PROTECTIONS_OFF));
        let before = clone.head().unwrap().id;
        plant(&remote, name);
        let refused = clone
            .open()
            .sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
            .unwrap_err();
        assert!(
            matches!(
                &refused,
                SyncError::Failed {
                    operation: "fetch",
                    stderr,
                    ..
                } if String::from_utf8_lossy(stderr).contains("hasDotgit")
            ),
            "{name}: {refused:?}"
        );
        assert_eq!(clone.head().unwrap().id, before, "{name}");
        assert!(!clone.workdir().join(".git/x").exists(), "{name}");
        assert!(!clone.workdir().join(name).join("x").exists(), "{name}");
    }
}

#[test]
fn a_sync_refuses_a_write_into_git() {
    for name in GIT_SPELLINGS {
        let remote = Scenario::new();
        remote.commit(&[("a.json", "{}")]);
        let clone = Scenario::clone_of(&remote);
        let before = clone.head().unwrap().id;
        plant(&remote, name);
        git(&clone, &["fetch", "--quiet", "origin"]);
        let refused = sync(&clone).unwrap_err();
        assert_eq!(refused.code(), Code::PathMalformed, "{name}");
        match refused {
            SyncError::InGit { path } => assert_eq!(path, format!("{name}/x")),
            other => panic!("{name}: expected a refusal, got {other:?}"),
        }
        assert_eq!(clone.head().unwrap().id, before, "{name}");
        assert!(!clone.workdir().join(".git/x").exists(), "{name}");
        assert!(!clone.workdir().join(name).join("x").exists(), "{name}");
    }
}

#[test]
fn a_sync_refuses_a_path_with_a_dot_dot_segment() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let before = clone.head().unwrap().id;
    plant_files(&remote, &[("d/../x", EntryKind::Blob, b"planted\n")]);
    git(&clone, &["fetch", "--quiet", "origin"]);
    let refused = sync(&clone).unwrap_err();
    assert_eq!(refused.code(), Code::PathMalformed);
    match refused {
        SyncError::InGit { path } => assert_eq!(path, "d/../x"),
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(clone.head().unwrap().id, before);
    assert!(!clone.workdir().join("x").exists());
    assert!(!clone.workdir().join("d").exists());
}

/// A clone that an older Board synced to a commit holding `.GIT/config`
/// holds it in HEAD, the index and the working tree. When the remote
/// removes it, a sync moves HEAD and drops it from the index, and leaves
/// the file and `.git/config` alone.
#[test]
fn a_clone_already_synced_to_a_path_in_git_follows_its_removal() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    let config = std::fs::read(clone.workdir().join(".git/config")).unwrap();
    plant_files(&remote, &[(".GIT/config", EntryKind::Blob, &config)]);
    git(&clone, &["fetch", "--quiet", "origin"]);
    git(
        &clone,
        &["update-ref", "refs/heads/main", "refs/remotes/origin/main"],
    );
    stage_unchecked(&clone, ".GIT/config", &config);
    clone.write(".GIT/config", Item::File(str::from_utf8(&config).unwrap()));
    assert!(clone.index().contains_key(".GIT/config"));
    let removed = remote.commit(&[("a.json", "{}")]);
    git(&clone, &["fetch", "--quiet", "origin"]);
    let synced = sync(&clone).unwrap();
    assert_eq!(synced.new, removed);
    assert_eq!(clone.head().unwrap().id, removed);
    assert!(!clone.index().contains_key(".GIT/config"));
    let after = std::fs::read(clone.workdir().join(".git/config")).unwrap();
    assert_eq!(after, config);
    assert!(clone.workdir().join(".GIT/config").exists());
}

#[test]
fn a_sync_of_ordinary_paths_still_moves_head() {
    let remote = Scenario::new();
    remote.commit(&[("a.json", "{}")]);
    let clone = Scenario::clone_of(&remote);
    plant(&remote, "d");
    let fetched = remote.head().unwrap().id;
    git(&clone, &["fetch", "--quiet", "origin"]);
    let synced = sync(&clone).unwrap();
    assert_eq!(synced.new, fetched);
    assert_eq!(clone.head().unwrap().id, fetched);
    assert!(clone.workdir().join("d/x").exists());
}

/// Adds `bytes` at `path` to `clone`'s index, as an older Board's sync
/// did, without the path checks of git and gix's tree-to-index code.
fn stage_unchecked(clone: &Scenario, path: &str, bytes: &[u8]) {
    use gix::index::entry::{Flags, Mode, Stat};
    let git = gix::open(clone.workdir()).unwrap();
    let blob = git.write_blob(bytes).unwrap().detach();
    let mut index = git.open_index().unwrap();
    index.dangerously_push_entry(
        Stat::default(),
        blob,
        Flags::empty(),
        Mode::FILE,
        path.into(),
    );
    index.sort_entries();
    index.write(gix::index::write::Options::default()).unwrap();
}

fn sync(clone: &Scenario) -> Result<crate::Synced, SyncError> {
    (clone.open()).sync(false, Deadline::after(GIT_DEADLINE), Duration::ZERO)
}

/// Commits on `remote` a tree that holds `a.json` and the file `x` in a
/// directory called `name`.
fn plant(remote: &Scenario, name: &str) {
    plant_files(
        remote,
        &[(&format!("{name}/x"), EntryKind::Blob, b"planted\n")],
    );
}

/// Commits on `remote` a tree that holds `a.json` and each of `files`, a
/// `/`-separated path with its kind and bytes. The tree is written object
/// by object, since gix's tree editor refuses a name such as `.GIT`.
fn plant_files(remote: &Scenario, files: &[(&str, EntryKind, &[u8])]) {
    let git = gix::open(remote.workdir()).unwrap();
    let mut all = vec![("a.json", EntryKind::Blob, b"{}".as_slice())];
    all.extend_from_slice(files);
    let root = tree_of(&git, &all);
    let parent = git.head_id().unwrap().detach();
    let signature = gix::actor::SignatureRef {
        name: "scenario".into(),
        email: "scenario@example.com".into(),
        time: "0 +0000",
    };
    git.commit_as(signature, signature, "HEAD", "plant", root, [parent])
        .unwrap();
}

/// Writes the tree of `files`, each path relative to it, and gives its id.
fn tree_of(git: &gix::Repository, files: &[(&str, EntryKind, &[u8])]) -> gix::ObjectId {
    use gix::objs::tree::Entry;
    let mut entries = Vec::new();
    let mut directories = std::collections::BTreeMap::<&str, Vec<_>>::new();
    for &(path, kind, bytes) in files {
        match path.split_once('/') {
            Some((directory, rest)) => directories
                .entry(directory)
                .or_default()
                .push((rest, kind, bytes)),
            None => entries.push(Entry {
                mode: kind.into(),
                filename: path.into(),
                oid: git.write_blob(bytes).unwrap().detach(),
            }),
        }
    }
    for (directory, files) in directories {
        entries.push(Entry {
            mode: EntryKind::Tree.into(),
            filename: directory.into(),
            oid: tree_of(git, &files),
        });
    }
    entries.sort();
    git.write_object(&gix::objs::Tree { entries })
        .unwrap()
        .detach()
}
