//! A repository's own config cannot turn off the checks that keep Board's
//! writes out of git's directory. `core.protectHFS` and `core.protectNTFS`
//! decide which spellings of `.git` gix refuses in a tree it builds, such
//! as `.g\u{200c}it`, which HFS+ opens as `.git`, or `GIT~1`, NTFS's short
//! name for it. A put checks every spelling whatever the config says, and a
//! sync's fetch runs git's object check, which refuses a fetched tree that
//! holds any of them.

use std::time::Duration;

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
        match snapshot.target(&path(&format!("/{name}/hooks/x")), false) {
            Err(WriteError::InGit { file, .. }) => {
                assert_eq!(file, format!("{name}/hooks/x.json"));
            }
            other => panic!("{name}: expected a refusal, got {other:?}"),
        }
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
                    ..
                }
            ),
            "{name}: {refused:?}"
        );
        assert_eq!(clone.head().unwrap().id, before, "{name}");
        assert!(!clone.workdir().join(".git/hooks/x").exists(), "{name}");
        assert!(
            !clone.workdir().join(name).join("hooks/x").exists(),
            "{name}"
        );
    }
}

/// Commits on `remote` a tree that holds `a.json` and the file `hooks/x`
/// in a directory called `name`. The tree is written object by object,
/// since gix's tree editor refuses such a name.
fn plant(remote: &Scenario, name: &str) {
    use gix::objs::tree::{Entry, EntryKind};
    let git = gix::open(remote.workdir()).unwrap();
    let blob = |bytes: &[u8]| git.write_blob(bytes).unwrap().detach();
    let tree = |mut entries: Vec<Entry>| {
        entries.sort();
        git.write_object(&gix::objs::Tree { entries })
            .unwrap()
            .detach()
    };
    let entry = |kind: EntryKind, filename: &str, oid| Entry {
        mode: kind.into(),
        filename: filename.into(),
        oid,
    };
    let hooks = tree(vec![entry(
        EntryKind::BlobExecutable,
        "x",
        blob(b"planted\n"),
    )]);
    let directory = tree(vec![entry(EntryKind::Tree, "hooks", hooks)]);
    let root = tree(vec![
        entry(EntryKind::Tree, name, directory),
        entry(EntryKind::Blob, "a.json", blob(b"{}")),
    ]);
    let parent = git.head_id().unwrap().detach();
    let signature = gix::actor::SignatureRef {
        name: "scenario".into(),
        email: "scenario@example.com".into(),
        time: "0 +0000",
    };
    git.commit_as(signature, signature, "HEAD", "plant", root, [parent])
        .unwrap();
}
