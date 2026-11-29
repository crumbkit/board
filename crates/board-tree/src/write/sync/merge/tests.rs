use board_model::{Mount, ObjectId, TYPES_DIRECTORY};
use gix::object::tree::EntryKind;

use super::*;
use crate::git::{Repository, model_id};

struct Fixture {
    _directory: tempfile::TempDir,
    repository: Repository,
}

impl Fixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        gix::init(directory.path()).unwrap();
        let repository = Repository::open(directory.path()).unwrap();
        Self {
            _directory: directory,
            repository,
        }
    }

    /// A tree of the given files, each a plain blob.
    fn tree(&self, files: &[(&str, &str)]) -> gix::ObjectId {
        let git = self.repository.git();
        let mut editor = git.edit_tree(git.empty_tree().id).unwrap();
        for (path, content) in files {
            let blob = git.write_blob(content.as_bytes()).unwrap().detach();
            editor.upsert(*path, EntryKind::Blob, blob).unwrap();
        }
        editor.write().unwrap().detach()
    }

    fn blob(&self, content: &str) -> ObjectId {
        let id = self
            .repository
            .git()
            .write_blob(content.as_bytes())
            .unwrap()
            .detach();
        model_id(&id)
    }

    fn merge(
        &self,
        base: &[(&str, &str)],
        local: &[(&str, &str)],
        remote: &[(&str, &str)],
    ) -> (Merged, Vec<(String, String)>) {
        self.merge_with(base, local, remote, &|_, _, _| Ancestry::DoesNot)
    }

    fn merge_with(
        &self,
        base: &[(&str, &str)],
        local: &[(&str, &str)],
        remote: &[(&str, &str)],
        descends: &dyn Fn(&Mount, ObjectId, ObjectId) -> Ancestry,
    ) -> (Merged, Vec<(String, String)>) {
        let merged = merge_trees(
            &self.repository,
            Some(self.tree(base)),
            self.tree(local),
            self.tree(remote),
            descends,
        )
        .unwrap();
        // As a sync that writes the merge settles it.
        let tree = settle_kept(&self.repository, merged.tree).unwrap();
        let files = self.files(tree);
        (merged, files)
    }

    /// Every file beneath `tree` with its content, in path order.
    fn files(&self, tree: ObjectId) -> Vec<(String, String)> {
        let git = self.repository.git();
        let mut found = Vec::new();
        let mut pending = vec![(String::new(), self.repository.gix_id(tree).unwrap())];
        while let Some((prefix, id)) = pending.pop() {
            let tree = git.find_tree(id).unwrap();
            for entry in tree.decode().unwrap().entries {
                let path = format!("{prefix}{}", entry.filename);
                if entry.mode.is_tree() {
                    pending.push((format!("{path}/"), entry.oid.to_owned()));
                } else {
                    let blob = git.find_blob(entry.oid).unwrap();
                    found.push((path, String::from_utf8(blob.data.clone()).unwrap()));
                }
            }
        }
        found.sort();
        found
    }
}

fn file(path: &str, content: &str) -> (String, String) {
    (path.to_owned(), content.to_owned())
}

const OLD: &str = "1111111111111111111111111111111111111111";
const LOCAL: &str = "2222222222222222222222222222222222222222";
const REMOTE: &str = "3333333333333333333333333333333333333333";

fn pin(commit: &str) -> String {
    format!(
        r#"{{"$type": "board/mount/v1", "repo": "../other", "follow": "main", "commit": "{commit}"}}"#
    )
}

fn ancestry(descends: bool) -> Ancestry {
    if descends {
        Ancestry::Descends
    } else {
        Ancestry::DoesNot
    }
}

fn id(hex: &str) -> ObjectId {
    ObjectId::from_hex(hex).unwrap()
}

#[test]
fn a_change_on_one_side_is_taken_without_a_conflict() {
    let fixture = Fixture::new();
    let base = [("a.json", "1"), ("b.json", "1")];
    let local = [("a.json", "2"), ("b.json", "1")];
    let remote = [("a.json", "1"), ("b.json", "3"), ("c.json", "new")];
    let (merged, files) = fixture.merge(&base, &local, &remote);
    assert_eq!(
        files,
        [
            file("a.json", "2"),
            file("b.json", "3"),
            file("c.json", "new")
        ]
    );
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(merged.pins, Vec::new());
}

#[test]
fn a_deletion_on_one_side_is_taken_when_the_other_left_the_file_alone() {
    let fixture = Fixture::new();
    let base = [("a.json", "1"), ("b.json", "1")];
    let (merged, files) = fixture.merge(&base, &[("b.json", "1")], &base);
    assert_eq!(files, [file("b.json", "1")]);
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn the_same_change_on_both_sides_is_taken_without_a_conflict() {
    let fixture = Fixture::new();
    let base = [("a.json", "1"), ("gone.json", "1")];
    let both = [("a.json", "2"), ("added.json", "x")];
    let (merged, files) = fixture.merge(&base, &both, &both);
    assert_eq!(files, [file("a.json", "2"), file("added.json", "x")]);
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn a_file_both_sides_edited_differently_takes_the_remote_and_records_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("a.json", "1")],
        &[("a.json", "local")],
        &[("a.json", "remote")],
    );
    assert_eq!(files, [file("a.json", "remote")]);
    assert_eq!(
        merged.conflicts,
        [Conflict {
            path: "a.json".to_owned(),
            base: Some(fixture.blob("1")),
            kind: ConflictKind::BothChanged {
                local: fixture.blob("local"),
                remote: fixture.blob("remote"),
            },
        }]
    );
}

#[test]
fn a_file_both_sides_added_differently_takes_the_remote_and_records_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(&[], &[("a.json", "local")], &[("a.json", "remote")]);
    assert_eq!(files, [file("a.json", "remote")]);
    assert_eq!(merged.conflicts.len(), 1);
    assert!(matches!(
        merged.conflicts[0].kind,
        ConflictKind::BothChanged { .. }
    ));
    assert_eq!(merged.conflicts[0].base, None);
}

#[test]
fn a_conflict_deep_in_a_directory_names_the_whole_path_and_siblings_still_merge() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("d/e/a.json", "1"), ("d/b.json", "1")],
        &[("d/e/a.json", "local"), ("d/b.json", "1")],
        &[("d/e/a.json", "remote"), ("d/b.json", "2")],
    );
    assert_eq!(files, [file("d/b.json", "2"), file("d/e/a.json", "remote")]);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.conflicts[0].path, "d/e/a.json");
}

#[test]
fn an_edit_wins_over_a_delete_from_the_local_side_and_records_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(&[("a.json", "1")], &[("a.json", "edited")], &[]);
    assert_eq!(files, [file("a.json", "edited")]);
    assert_eq!(
        merged.conflicts,
        [Conflict {
            path: "a.json".to_owned(),
            base: Some(fixture.blob("1")),
            kind: ConflictKind::EditDelete {
                edited: fixture.blob("edited"),
                by: Side::Local,
            },
        }]
    );
}

#[test]
fn an_edit_wins_over_a_delete_from_the_remote_side_and_records_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(&[("a.json", "1")], &[], &[("a.json", "edited")]);
    assert_eq!(files, [file("a.json", "edited")]);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(
        merged.conflicts[0].kind,
        ConflictKind::EditDelete {
            edited: fixture.blob("edited"),
            by: Side::Remote
        }
    );
}

#[test]
fn a_file_against_a_directory_takes_the_remote_and_records_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(&[], &[("a", "file")], &[("a/b.json", "inside")]);
    assert_eq!(files, [file("a/b.json", "inside")]);
    assert_eq!(
        merged.conflicts,
        [Conflict {
            path: "a".to_owned(),
            base: None,
            kind: ConflictKind::FileDirectory {
                file: fixture.blob("file"),
                by: Side::Local,
            },
        }]
    );
}

#[test]
fn a_directory_against_a_file_takes_the_remote_file() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(&[], &[("a/b.json", "inside")], &[("a", "file")]);
    assert_eq!(files, [file("a", "file")]);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(
        merged.conflicts[0].kind,
        ConflictKind::FileDirectory {
            file: fixture.blob("file"),
            by: Side::Remote
        }
    );
}

#[test]
fn two_sides_adding_different_files_to_one_directory_keep_both_without_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(&[], &[("d/a.json", "1")], &[("d/b.json", "2")]);
    assert_eq!(files, [file("d/a.json", "1"), file("d/b.json", "2")]);
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn a_pin_the_remote_moved_forward_of_the_local_one_takes_the_remote_pin() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge_with(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(LOCAL))],
        &[("mount.json", &pin(REMOTE))],
        &|_, candidate, of| ancestry(candidate == id(REMOTE) && of == id(LOCAL)),
    );
    assert_eq!(files, [file("mount.json", &pin(REMOTE))]);
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(
        merged.pins,
        [PinResolution {
            path: "mount.json".to_owned(),
            local: id(LOCAL),
            remote: id(REMOTE),
            taken: Side::Remote,
            basis: PinBasis::Descendant,
        }]
    );
}

#[test]
fn a_pin_the_local_side_moved_forward_of_the_remote_one_keeps_the_local_pin() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge_with(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(LOCAL))],
        &[("mount.json", &pin(REMOTE))],
        &|_, candidate, of| ancestry(candidate == id(LOCAL) && of == id(REMOTE)),
    );
    assert_eq!(files, [file("mount.json", &pin(LOCAL))]);
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(merged.pins[0].taken, Side::Local);
}

#[test]
fn two_pins_with_neither_descending_from_the_other_take_the_remote_pin_without_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(LOCAL))],
        &[("mount.json", &pin(REMOTE))],
    );
    assert_eq!(files, [file("mount.json", &pin(REMOTE))]);
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(merged.pins[0].taken, Side::Remote);
}

#[test]
fn a_mount_pointer_that_changed_more_than_its_pin_is_an_ordinary_conflict() {
    let fixture = Fixture::new();
    let other = pin(LOCAL).replace("../other", "../elsewhere");
    let (merged, files) = fixture.merge_with(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &other)],
        &[("mount.json", &pin(REMOTE))],
        &|_, _, _| Ancestry::Descends,
    );
    assert_eq!(files, [file("mount.json", &pin(REMOTE))]);
    assert_eq!(merged.pins, Vec::new());
    assert_eq!(merged.conflicts.len(), 1);
    assert!(matches!(
        merged.conflicts[0].kind,
        ConflictKind::BothChanged { .. }
    ));
}

#[test]
fn a_pin_moved_on_one_side_only_is_taken_and_never_asks_about_ancestry() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge_with(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(REMOTE))],
        &|_, _, _| panic!("one side moved, so nothing to compare"),
    );
    assert_eq!(files, [file("mount.json", &pin(REMOTE))]);
    assert_eq!(merged.pins, Vec::new());
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn two_schemas_for_one_type_take_the_remote_and_are_flagged() {
    let fixture = Fixture::new();
    let path = format!("{TYPES_DIRECTORY}acme/thing/v1.schema.json");
    let (merged, files) = fixture.merge(
        &[],
        &[(&path, "{\"local\":1}")],
        &[(&path, "{\"remote\":1}")],
    );
    assert_eq!(files, [file(&path, "{\"remote\":1}")]);
    assert_eq!(
        merged.schemas,
        [SchemaClash {
            path: path.clone(),
            local: fixture.blob("{\"local\":1}"),
            remote: fixture.blob("{\"remote\":1}"),
        }]
    );
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.conflicts[0].path, path);
}

#[test]
fn two_ordinary_files_differing_are_never_flagged_as_schemas() {
    let fixture = Fixture::new();
    let (merged, _) = fixture.merge(&[], &[("a.json", "1")], &[("a.json", "2")]);
    assert_eq!(merged.schemas, Vec::new());
}

#[test]
fn a_merge_writes_no_ref_and_leaves_both_inputs_unchanged() {
    let fixture = Fixture::new();
    let (local, remote) = (
        fixture.tree(&[("a.json", "1")]),
        fixture.tree(&[("a.json", "2")]),
    );
    let merged = merge_trees(&fixture.repository, None, local, remote, &|_, _, _| {
        Ancestry::DoesNot
    })
    .unwrap();
    assert_ne!(merged.tree, model_id(&local));
    assert_eq!(fixture.files(model_id(&local)), [file("a.json", "1")]);
    assert!(fixture.repository.head().unwrap().is_none());
}

#[test]
fn a_merge_that_leaves_nothing_is_the_empty_tree() {
    let fixture = Fixture::new();
    let base = [("a.json", "1")];
    let (merged, files) = fixture.merge(&base, &[], &[]);
    assert_eq!(files, Vec::new());
    assert_eq!(
        merged.tree,
        model_id(&fixture.repository.git().empty_tree().id)
    );
}

#[test]
fn a_pin_whose_ancestry_cannot_be_read_takes_the_remote_pin_and_records_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge_with(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(LOCAL))],
        &[("mount.json", &pin(REMOTE))],
        &|_, _, _| Ancestry::Unknown,
    );
    assert_eq!(files, [file("mount.json", &pin(REMOTE))]);
    assert_eq!(merged.pins[0].taken, Side::Remote);
    assert_eq!(merged.pins[0].basis, PinBasis::Unknown);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.conflicts[0].path, "mount.json");
    assert_eq!(
        merged.conflicts[0].kind,
        ConflictKind::BothChanged {
            local: fixture.blob(&pin(LOCAL)),
            remote: fixture.blob(&pin(REMOTE)),
        }
    );
}

#[test]
fn a_pin_with_unrelated_ancestry_takes_the_remote_and_says_unrelated() {
    let fixture = Fixture::new();
    let (merged, _) = fixture.merge(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(LOCAL))],
        &[("mount.json", &pin(REMOTE))],
    );
    assert_eq!(merged.pins[0].taken, Side::Remote);
    assert_eq!(merged.pins[0].basis, PinBasis::Unrelated);
}

#[test]
fn a_pin_unknown_only_in_the_second_question_still_takes_the_remote_pin_and_records_a_conflict() {
    let fixture = Fixture::new();
    let (merged, _) = fixture.merge_with(
        &[("mount.json", &pin(OLD))],
        &[("mount.json", &pin(LOCAL))],
        &[("mount.json", &pin(REMOTE))],
        &|_, candidate, _| {
            if candidate == id(REMOTE) {
                Ancestry::DoesNot
            } else {
                Ancestry::Unknown
            }
        },
    );
    assert_eq!(merged.pins[0].taken, Side::Remote);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.pins[0].basis, PinBasis::Unknown);
}

#[test]
fn a_file_one_side_deleted_and_the_other_replaced_with_a_directory_becomes_the_directory() {
    let fixture = Fixture::new();
    let base = [("a", "file")];
    let directory = [("a/b.json", "inside")];
    for (local, remote) in [(&directory[..], &[][..]), (&[][..], &directory[..])] {
        let (merged, files) = fixture.merge(&base, local, remote);
        assert_eq!(files, [file("a/b.json", "inside")]);
        assert_eq!(merged.conflicts, Vec::new());
    }
}

#[test]
fn a_directory_one_side_replaced_with_a_file_and_the_other_deleted_keeps_the_file_as_a_conflict() {
    let fixture = Fixture::new();
    let base = [("a/b.json", "inside")];
    for (local, remote) in [
        (&[("a", "file")][..], &[][..]),
        (&[][..], &[("a", "file")][..]),
    ] {
        let (merged, files) = fixture.merge(&base, local, remote);
        assert_eq!(files, [file("a", "file")]);
        assert_eq!(merged.conflicts.len(), 1);
        assert!(matches!(
            merged.conflicts[0].kind,
            ConflictKind::EditDelete { .. }
        ));
        assert_eq!(merged.conflicts[0].path, "a");
    }
}

#[test]
fn a_directory_one_side_deleted_and_the_other_edited_inside_keeps_the_edit_as_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("d/a.json", "1"), ("d/b.json", "1")],
        &[("d/a.json", "edited"), ("d/b.json", "1")],
        &[],
    );
    assert_eq!(files, [file("d/a.json", "edited")]);
    assert_eq!(merged.conflicts.len(), 1);
    assert!(matches!(
        merged.conflicts[0].kind,
        ConflictKind::EditDelete { .. }
    ));
    assert_eq!(merged.conflicts[0].path, "d/a.json");
}

#[test]
fn an_executable_bit_set_on_both_sides_or_on_one_is_not_a_conflict() {
    let fixture = Fixture::new();
    let git = fixture.repository.git();
    let blob = git.write_blob(b"#!/bin/sh").unwrap().detach();
    let tree = |kind: EntryKind| {
        let mut editor = git.edit_tree(git.empty_tree().id).unwrap();
        editor.upsert("run", kind, blob).unwrap();
        editor.write().unwrap().detach()
    };
    let (plain, executable) = (tree(EntryKind::Blob), tree(EntryKind::BlobExecutable));
    let merged = merge_trees(
        &fixture.repository,
        Some(plain),
        plain,
        executable,
        &|_, _, _| Ancestry::DoesNot,
    )
    .unwrap();
    assert_eq!(merged.tree, model_id(&executable));
    // Both sides changed the same blob differently in mode only.
    let other = fixture.tree(&[("run", "#!/bin/sh")]);
    let merged = merge_trees(&fixture.repository, None, other, executable, &|_, _, _| {
        Ancestry::DoesNot
    })
    .unwrap();
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(merged.tree, model_id(&executable));
}

#[test]
fn a_submodule_entry_is_never_read_as_a_blob_and_conflicts_without_blob_ids() {
    let fixture = Fixture::new();
    let git = fixture.repository.git();
    let tree = |oid: &str| {
        let mut editor = git.edit_tree(git.empty_tree().id).unwrap();
        let oid = gix::ObjectId::from_hex(oid.as_bytes()).unwrap();
        editor.upsert("sub.json", EntryKind::Commit, oid).unwrap();
        editor.write().unwrap().detach()
    };
    let merged = merge_trees(
        &fixture.repository,
        None,
        tree(LOCAL),
        tree(REMOTE),
        &|_, _, _| panic!("a submodule is no pin"),
    )
    .unwrap();
    assert_eq!(merged.pins, Vec::new());
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(
        merged.conflicts[0].kind,
        ConflictKind::BothChanged {
            local: model_id(&gix::ObjectId::from_hex(LOCAL.as_bytes()).unwrap()),
            remote: model_id(&gix::ObjectId::from_hex(REMOTE.as_bytes()).unwrap()),
        }
    );
}

#[test]
fn a_repo_record_whose_checkout_commit_moved_is_a_pin() {
    let fixture = Fixture::new();
    let record = |commit: &str| {
        format!(
            r#"{{"$type": "board/repo/v1", "remote": "crumbkit/board", "checkout": {{"repo": "~/src/board", "follow": "origin/main", "commit": "{commit}"}}}}"#
        )
    };
    let (merged, files) = fixture.merge_with(
        &[("repo.json", &record(OLD))],
        &[("repo.json", &record(LOCAL))],
        &[("repo.json", &record(REMOTE))],
        &|_, candidate, _| ancestry(candidate == id(REMOTE)),
    );
    assert_eq!(files, [file("repo.json", &record(REMOTE))]);
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(merged.pins.len(), 1);
}

#[test]
fn both_sides_adding_the_same_pin_path_with_different_commits_resolve_as_pins() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge_with(
        &[],
        &[("mount.json", &pin(LOCAL))],
        &[("mount.json", &pin(REMOTE))],
        &|_, candidate, _| ancestry(candidate == id(LOCAL)),
    );
    assert_eq!(files, [file("mount.json", &pin(LOCAL))]);
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(merged.pins[0].taken, Side::Local);
}

#[test]
fn a_pointer_at_a_path_that_cannot_hold_one_is_an_ordinary_conflict() {
    let fixture = Fixture::new();
    let (merged, _) = fixture.merge(
        &[],
        &[("mount.txt", &pin(LOCAL))],
        &[("mount.txt", &pin(REMOTE))],
    );
    assert_eq!(merged.pins, Vec::new());
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn two_appends_at_the_end_of_a_text_file_keep_both_remote_first_without_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("daily.md", "a\nb\n")],
        &[("daily.md", "a\nb\nagent\n")],
        &[("daily.md", "a\nb\nphone\n")],
    );
    assert_eq!(files, [file("daily.md", "a\nb\nphone\nagent\n")]);
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn two_insertions_at_one_point_inside_a_text_file_keep_both_remote_first() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("n.md", "a\nb\nc\n")],
        &[("n.md", "a\nagent\nb\nc\nlocal tail\n")],
        &[("n.md", "a\nphone 1\nphone 2\nb\nc\n")],
    );
    assert_eq!(
        files,
        [file(
            "n.md",
            "a\nphone 1\nphone 2\nagent\nb\nc\nlocal tail\n"
        )]
    );
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn two_sides_creating_one_note_without_frontmatter_keep_both_texts_remote_first() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(&[], &[("n.md", "agent\n")], &[("n.md", "phone\n")]);
    assert_eq!(files, [file("n.md", "phone\nagent\n")]);
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn a_path_one_side_added_with_frontmatter_and_the_other_without_takes_the_remote_and_records_it() {
    let fixture = Fixture::new();
    let with = "---\ntitle: A\n---\nOne.\n";
    let (merged, files) = fixture.merge(&[], &[("n.md", "plain\n")], &[("n.md", with)]);
    assert_eq!(files, [file("n.md", with)]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn an_insertion_beside_a_deletion_of_the_neighbouring_lines_takes_the_remote_and_records_it() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("n.md", "a\nb\nc\n")],
        &[("n.md", "a\nb\nlocal\nc\n")],
        &[("n.md", "a\nc\n")],
    );
    assert_eq!(files, [file("n.md", "a\nc\n")]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn an_insertion_at_the_point_where_the_other_side_replaced_a_line_is_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("n.md", "a\nb\nc\n")],
        &[("n.md", "a\nb\nlocal\nc\n")],
        &[("n.md", "a\nb\nremote\n")],
    );
    assert_eq!(files, [file("n.md", "a\nb\nremote\n")]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn an_insertion_together_with_an_overlapping_edit_elsewhere_is_still_a_conflict() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("n.md", "a\nb\nc\nd\ne\nf\ng\n")],
        &[("n.md", "a\nB local\nc\nd\ne\nf\ng\nagent\n")],
        &[("n.md", "a\nB remote\nc\nd\ne\nf\ng\nphone\n")],
    );
    assert_eq!(files, [file("n.md", "a\nB remote\nc\nd\ne\nf\ng\nphone\n")]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn a_gitattributes_file_both_sides_appended_to_takes_the_remote_and_records_it() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[(".gitattributes", "a\n")],
        &[(".gitattributes", "a\nlocal\n")],
        &[(".gitattributes", "a\nremote\n")],
    );
    assert_eq!(files, [file(".gitattributes", "a\nremote\n")]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn two_conflict_records_at_one_path_take_the_remote_one_without_a_new_record() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[],
        &[("conflicts/abc.json", "local record")],
        &[("conflicts/abc.json", "remote record")],
    );
    assert_eq!(files, [file("conflicts/abc.json", "remote record")]);
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn a_conflict_record_one_side_changed_and_the_other_deleted_is_kept_without_a_new_record() {
    let fixture = Fixture::new();
    let base = [("conflicts/abc.json", "old"), ("a.json", "1")];
    let (merged, files) = fixture.merge(
        &base,
        &[("conflicts/abc.json", "new"), ("a.json", "1")],
        &[("a.json", "1")],
    );
    assert_eq!(
        files,
        [file("a.json", "1"), file("conflicts/abc.json", "new")]
    );
    assert_eq!(merged.conflicts, Vec::new());
    let (merged, files) = fixture.merge(
        &base,
        &[("a.json", "1")],
        &[("conflicts/abc.json", "new"), ("a.json", "1")],
    );
    assert_eq!(
        files,
        [file("a.json", "1"), file("conflicts/abc.json", "new")]
    );
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn an_insertion_both_sides_made_identically_stays_once_beside_other_insertions() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("n.md", "a\nb\nc\nd\ne\nf\n")],
        &[("n.md", "a\nSAME\nb\nc\nd\ne\nf\nagent\n")],
        &[("n.md", "a\nSAME\nb\nc\nd\ne\nf\nphone\n")],
    );
    assert_eq!(
        files,
        [file("n.md", "a\nSAME\nb\nc\nd\ne\nf\nphone\nagent\n")]
    );
    assert_eq!(merged.conflicts, Vec::new());
}

const TASK: &str = "---\n$type: tasks/task/v2\ntitle: Call the bank\n---\nBody.\n";

#[test]
fn two_sides_adding_one_frontmatter_field_at_one_point_keep_the_remote_frontmatter_and_record_it() {
    let fixture = Fixture::new();
    let local = "---\n$type: tasks/task/v2\ntitle: Call the bank\nparent: a\n---\nBody.\n";
    let remote = "---\n$type: tasks/task/v2\ntitle: Call the bank\nparent: b\n---\nBody.\n";
    let (merged, files) = fixture.merge(&[("t.md", TASK)], &[("t.md", local)], &[("t.md", remote)]);
    assert_eq!(files, [file("t.md", remote)]);
    assert_eq!(merged.conflicts.len(), 1);
    assert_eq!(merged.conflicts[0].path, "t.md");
}

#[test]
fn two_sides_creating_one_task_file_keep_one_frontmatter_block_and_record_it() {
    let fixture = Fixture::new();
    let local = "---\n$type: tasks/task/v2\ntitle: A\n---\nOne.\n";
    let remote = "---\n$type: tasks/task/v2\ntitle: B\n---\nTwo.\n";
    let (merged, files) = fixture.merge(&[], &[("t.md", local)], &[("t.md", remote)]);
    assert_eq!(files, [file("t.md", remote)]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn a_body_edit_on_one_side_and_a_frontmatter_edit_on_the_other_merge_cleanly() {
    let fixture = Fixture::new();
    let local = "---\n$type: tasks/task/v2\ntitle: Call the bank\n---\nBody.\nMore.\n";
    let remote = "---\n$type: tasks/task/v2\ntitle: Call the bank\nstatus: done\n---\nBody.\n";
    let (merged, files) = fixture.merge(&[("t.md", TASK)], &[("t.md", local)], &[("t.md", remote)]);
    assert_eq!(
        files,
        [file(
            "t.md",
            "---\n$type: tasks/task/v2\ntitle: Call the bank\nstatus: done\n---\nBody.\nMore.\n"
        )]
    );
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn separate_frontmatter_fields_changed_on_both_sides_are_not_joined_line_by_line() {
    let fixture = Fixture::new();
    let base = "---\na: 1\nb: 2\nc: 3\nd: 4\ne: 5\n---\nBody.\n";
    let local = "---\na: 9\nb: 2\nc: 3\nd: 4\ne: 5\n---\nBody.\n";
    let remote = "---\na: 1\nb: 2\nc: 3\nd: 4\ne: 9\n---\nBody.\n";
    let (merged, files) = fixture.merge(&[("t.md", base)], &[("t.md", local)], &[("t.md", remote)]);
    assert_eq!(files, [file("t.md", remote)]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn a_frontmatter_clash_keeps_the_locals_body_changes_beside_the_remote_frontmatter() {
    let fixture = Fixture::new();
    let local = "---\n$type: tasks/task/v2\ntitle: L\n---\nBody.\nMore.\n";
    let remote = "---\n$type: tasks/task/v2\ntitle: R\n---\nBody.\n";
    let (merged, files) = fixture.merge(&[("t.md", TASK)], &[("t.md", local)], &[("t.md", remote)]);
    assert_eq!(
        files,
        [file(
            "t.md",
            "---\n$type: tasks/task/v2\ntitle: R\n---\nBody.\nMore.\n"
        )]
    );
    assert_eq!(merged.conflicts.len(), 1);
}

/// The record of a conflict at `a.json` between blobs `a` and `b` that
/// says it kept `kept`.
fn record(kept: Side, a: &str, b: &str) -> String {
    let fixture_id = |text: &str| {
        let hash = gix::objs::compute_hash(
            gix::hash::Kind::Sha1,
            gix::object::Kind::Blob,
            text.as_bytes(),
        )
        .unwrap();
        model_id(&hash)
    };
    let version = |text: &str| board_model::Version {
        blob: Some(fixture_id(text)),
        commit: id(OLD),
        author: "A <a@example.com>".to_owned(),
    };
    board_model::canonical_json(
        &board_model::Conflict {
            path: "a.json".to_owned(),
            kind: board_model::ConflictKind::BothChanged,
            kept,
            base: None,
            local: version(a),
            remote: version(b),
        }
        .to_value(),
    )
    .into_bytes()
    .into_iter()
    .map(char::from)
    .collect()
}

#[test]
fn a_conflict_record_that_names_the_side_the_merged_file_does_not_hold_is_corrected() {
    let fixture = Fixture::new();
    // The record the remote brought says the remote's `b` was kept, but
    // only the local side changed the file, so the merge holds `a`.
    let stale = record(Side::Remote, "a", "b");
    let (merged, files) = fixture.merge(
        &[("a.json", "b")],
        &[("a.json", "a"), ("conflicts/x.json", "other")],
        &[("a.json", "b"), ("conflicts/x.json", &stale)],
    );
    assert_eq!(merged.conflicts, Vec::new());
    assert_eq!(files[0], file("a.json", "a"));
    assert_eq!(
        files[1],
        file("conflicts/x.json", &record(Side::Local, "a", "b"))
    );
}

/// [`record`] with `held` as its top-level `$id`, as a board whose ids
/// are on writes it.
fn record_with_id(kept: Side, a: &str, b: &str, held: &serde_json::Value) -> String {
    let mut value = board_model::parse_json(record(kept, a, b).as_bytes()).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .insert(board_model::ID_KEY.to_owned(), held.clone());
    board_model::canonical_json(&value)
        .into_bytes()
        .into_iter()
        .map(char::from)
        .collect()
}

/// The merged `conflicts/x.json` after merging a stale record that says the
/// remote's `b` was kept, when only the local side changed the file to `a`.
fn settled(stale: &str) -> String {
    settled_drawing(stale, None)
}

/// [`settled`], with the repository giving each record it writes an id
/// from `draw`.
fn settled_drawing(stale: &str, draw: Option<crate::IdDraw>) -> String {
    let mut fixture = Fixture::new();
    fixture.repository.give_ids(draw);
    let (_, files) = fixture.merge(
        &[("a.json", "b")],
        &[("a.json", "a"), ("conflicts/x.json", "other")],
        &[("a.json", "b"), ("conflicts/x.json", stale)],
    );
    assert_eq!(files[1].0, "conflicts/x.json");
    files[1].1.clone()
}

#[test]
fn a_stale_conflict_record_holding_an_id_is_corrected_and_keeps_the_same_id() {
    let held = serde_json::json!("01h8xgjwbwbkphmq0aqfj1kzy6");
    let corrected = settled(&record_with_id(Side::Remote, "a", "b", &held));
    assert_eq!(corrected, record_with_id(Side::Local, "a", "b", &held));
    // Its twin without an id is corrected as before ids.
    let plain = settled(&record(Side::Remote, "a", "b"));
    assert_eq!(plain, record(Side::Local, "a", "b"));
}

#[test]
fn a_stale_conflict_record_holding_a_malformed_id_is_corrected_and_keeps_that_value() {
    for held in [
        serde_json::json!(3),
        serde_json::json!("not-an-id"),
        serde_json::json!({"id": "01h8xgjwbwbkphmq0aqfj1kzy6"}),
    ] {
        let corrected = settled(&record_with_id(Side::Remote, "a", "b", &held));
        assert_eq!(
            corrected,
            record_with_id(Side::Local, "a", "b", &held),
            "{held}"
        );
    }
}

/// A draw that always gives `id`.
fn fixed(id: &str) -> crate::IdDraw {
    let id: board_model::RecordId = id.parse().unwrap();
    crate::IdDraw::new(move || Some(id.clone()))
}

#[test]
fn a_stale_conflict_record_without_an_id_is_corrected_and_given_a_fresh_one_when_ids_are_drawn() {
    let drawn = "02h8xgjwbwbkphmq0aqfj1kzy6";
    let corrected = settled_drawing(&record(Side::Remote, "a", "b"), Some(fixed(drawn)));
    assert_eq!(
        corrected,
        record_with_id(Side::Local, "a", "b", &serde_json::json!(drawn))
    );
    // A draw that gives none corrects it as before ids.
    let none = crate::IdDraw::new(|| None);
    let plain = settled_drawing(&record(Side::Remote, "a", "b"), Some(none));
    assert_eq!(plain, record(Side::Local, "a", "b"));
}

#[test]
fn a_stale_conflict_record_holding_an_id_keeps_it_when_ids_are_drawn() {
    let held = serde_json::json!("01h8xgjwbwbkphmq0aqfj1kzy6");
    let corrected = settled_drawing(
        &record_with_id(Side::Remote, "a", "b", &held),
        Some(fixed("02h8xgjwbwbkphmq0aqfj1kzy6")),
    );
    assert_eq!(corrected, record_with_id(Side::Local, "a", "b", &held));
}

/// A guard: it passes without the draw too, and fails if settling
/// rewrites a record whose `kept` is already right.
#[test]
fn a_settled_conflict_record_without_an_id_gets_none_when_ids_are_drawn() {
    let mut fixture = Fixture::new();
    fixture
        .repository
        .give_ids(Some(fixed("02h8xgjwbwbkphmq0aqfj1kzy6")));
    let right = record(Side::Remote, "a", "b");
    let (_, files) = fixture.merge(
        &[],
        &[("a.json", "b")],
        &[("a.json", "b"), ("conflicts/x.json", &right)],
    );
    assert_eq!(files[1], file("conflicts/x.json", &right));
}

#[test]
fn a_conflict_record_holding_an_id_that_names_the_side_the_merged_file_holds_is_left_alone() {
    let fixture = Fixture::new();
    let held = serde_json::json!("01h8xgjwbwbkphmq0aqfj1kzy6");
    let right = record_with_id(Side::Remote, "a", "b", &held);
    let (_, files) = fixture.merge(
        &[],
        &[("a.json", "b")],
        &[("a.json", "b"), ("conflicts/x.json", &right)],
    );
    assert_eq!(files[1], file("conflicts/x.json", &right));
}

#[test]
fn a_conflict_record_that_names_the_side_the_merged_file_holds_is_left_alone() {
    let fixture = Fixture::new();
    let right = record(Side::Remote, "a", "b");
    let (_, files) = fixture.merge(
        &[],
        &[("a.json", "b")],
        &[("a.json", "b"), ("conflicts/x.json", &right)],
    );
    assert_eq!(files[1], file("conflicts/x.json", &right));
}

#[test]
fn a_closing_fence_with_no_newline_keeps_a_newline_before_the_merged_body() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("t.md", "---\na: 1\n---")],
        &[("t.md", "---\na: 1\n---\nBody\n")],
        &[("t.md", "---\na: 2\n---")],
    );
    assert_eq!(files, [file("t.md", "---\na: 2\n---\nBody\n")]);
    // The local frontmatter differs from the base only by the newline after
    // its closing fence, so only the remote changed it.
    assert_eq!(merged.conflicts.len(), 0);
}

#[test]
fn a_frontmatter_after_a_byte_order_mark_is_merged_whole() {
    let fixture = Fixture::new();
    let base = "\u{feff}---\n$type: x\ntitle: A\n---\nBody\n";
    let local = "\u{feff}---\n$type: x\ntitle: A\nparent: a\n---\nBody\n";
    let remote = "\u{feff}---\n$type: x\ntitle: A\nparent: b\n---\nBody\n";
    let (merged, files) = fixture.merge(&[("t.md", base)], &[("t.md", local)], &[("t.md", remote)]);
    assert_eq!(files, [file("t.md", remote)]);
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn a_frontmatter_closed_by_three_dots_is_split_from_its_body() {
    let fixture = Fixture::new();
    let base = "---\n$type: x\n...\nBody\n";
    let local = "---\n$type: x\nparent: a\n...\nBody\nMore\n";
    let remote = "---\n$type: x\nparent: b\n...\nBody\n";
    let (merged, files) = fixture.merge(&[("t.md", base)], &[("t.md", local)], &[("t.md", remote)]);
    assert_eq!(
        files,
        [file("t.md", "---\n$type: x\nparent: b\n...\nBody\nMore\n")]
    );
    assert_eq!(merged.conflicts.len(), 1);
}

#[test]
fn a_frontmatter_differing_only_by_the_newline_after_its_closing_fence_counts_as_unchanged() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("t.md", "---\na: 1\n---")],
        &[("t.md", "---\na: 1\n---\nBody\n")],
        &[("t.md", "---\na: 2\n---")],
    );
    assert_eq!(files, [file("t.md", "---\na: 2\n---\nBody\n")]);
    assert_eq!(merged.conflicts, Vec::new());
}

#[test]
fn the_newline_added_before_a_body_follows_the_line_ending_of_the_opening_fence() {
    let fixture = Fixture::new();
    let (merged, files) = fixture.merge(
        &[("t.md", "---\r\na: 1\r\n---")],
        &[("t.md", "---\r\na: 1\r\n---\r\nBody\r\n")],
        &[("t.md", "---\r\na: 2\r\n---")],
    );
    assert_eq!(files, [file("t.md", "---\r\na: 2\r\n---\r\nBody\r\n")]);
    assert_eq!(merged.conflicts, Vec::new());
}
