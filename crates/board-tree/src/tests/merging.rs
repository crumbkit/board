//! Syncing a clone that has commits of its own: the merge a sync makes of
//! them with the remote's, the record of each conflict, and how two moved
//! mount pins resolve (docs/architecture/writes.md, Sync).

use std::time::Duration;

use board_model::{Conflict, ConflictKind, ObjectId, Side};

use super::*;
use crate::{Deadline, GIT_DEADLINE, PinBasis, Synced};

/// Commits `files` in `clone`, writes them to its working tree and stages
/// them, as a put would have.
fn commit_here(clone: &Scenario, files: &[(&str, &str)]) -> ObjectId {
    let before: Vec<String> = clone.head().unwrap().files.into_keys().collect();
    let id = clone.commit(files);
    for path in before {
        if !files.iter().any(|(kept, _)| *kept == path) {
            clone.write(&path, Item::Deleted);
        }
    }
    for (path, text) in files {
        clone.write(path, Item::File(text));
    }
    clone.track(id);
    id
}

fn sync(clone: &Scenario, push: bool) -> Synced {
    clone
        .open()
        .sync(push, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap()
}

/// A remote and two clones of it, all able to commit.
fn pair(files: &[(&str, &str)]) -> (Scenario, Scenario, Scenario) {
    let remote = Scenario::new();
    remote.identified().accepting_pushes();
    remote.commit(files);
    let one = Scenario::clone_of(&remote);
    let two = Scenario::clone_of(&remote);
    one.identified();
    two.identified();
    (remote, one, two)
}

fn records(clone: &Scenario) -> Vec<Conflict> {
    clone
        .head()
        .unwrap()
        .files
        .iter()
        .filter(|(path, _)| path.starts_with("conflicts/"))
        .map(|(_, bytes)| Conflict::from_value(&serde_json::from_slice(bytes).unwrap()).unwrap())
        .collect()
}

fn text(clone: &Scenario, path: &str) -> String {
    String::from_utf8(clone.head().unwrap().files[path].clone()).unwrap()
}

#[test]
fn two_clones_that_edit_one_file_merge_to_the_remote_version_and_record_one_conflict() {
    let (_remote, one, two) = pair(&[("a.json", "0")]);
    let first = commit_here(&one, &[("a.json", "1")]);
    let second = commit_here(&two, &[("a.json", "2")]);
    assert!(!sync(&one, true).merged);
    let synced = sync(&two, true);
    assert!(synced.merged);
    assert_eq!(synced.conflicts.len(), 1);
    assert_eq!(synced.conflicts[0].path, "a.json");
    assert_eq!(synced.conflicts[0].kind, ConflictKind::BothChanged);
    assert!(synced.pushed);
    let head = two.head().unwrap();
    assert_eq!(head.parents, [second, first]);
    assert_eq!(text(&two, "a.json"), "1");
    assert_eq!(
        std::fs::read_to_string(two.workdir().join("a.json")).unwrap(),
        "1"
    );
    let history: Vec<ObjectId> = two.history().into_iter().map(|(id, _)| id).collect();
    assert!(history.contains(&first) && history.contains(&second));
    let found = records(&two);
    assert_eq!(found.len(), 1);
    let record = &found[0];
    assert_eq!(record.path, "a.json");
    assert_eq!(record.kind, ConflictKind::BothChanged);
    assert_eq!(record.kept, Side::Remote);
    assert_eq!(record.base, Some(two.blob("0")));
    assert_eq!(record.local.blob, Some(two.blob("2")));
    assert_eq!(record.local.commit, second);
    assert_eq!(record.remote.blob, Some(two.blob("1")));
    assert_eq!(record.remote.commit, first);
    assert_eq!(record.remote.author, "scenario <scenario@example.com>");
    assert_eq!(
        synced.conflicts[0].record,
        format!("conflicts/{}", record_name(&two))
    );
    // The first clone fast-forwards to the merge, which holds the same record.
    let again = sync(&one, false);
    assert!(!again.merged);
    assert_eq!(one.head().unwrap().id, head.id);
    assert_eq!(records(&one).len(), 1);
}

fn record_name(clone: &Scenario) -> String {
    clone
        .head()
        .unwrap()
        .files
        .keys()
        .find_map(|path| path.strip_prefix("conflicts/"))
        .unwrap()
        .to_owned()
}

#[test]
fn a_merge_without_conflicts_keeps_the_local_commit_ids_and_writes_no_record() {
    let (_remote, one, two) = pair(&[("a.json", "0")]);
    let theirs = commit_here(&one, &[("a.json", "0"), ("b.json", "1")]);
    sync(&one, true);
    let ours = commit_here(&two, &[("a.json", "5")]);
    let synced = sync(&two, false);
    assert!(synced.merged);
    assert_eq!(synced.conflicts, Vec::new());
    let head = two.head().unwrap();
    assert_eq!(head.parents, [ours, theirs]);
    assert_eq!(head.files["a.json"], b"5");
    assert_eq!(head.files["b.json"], b"1");
    assert_eq!(records(&two).len(), 0);
    assert_eq!(
        std::fs::read_to_string(two.workdir().join("b.json")).unwrap(),
        "1"
    );
    assert_eq!(two.index().len(), 2);
}

#[test]
fn a_clone_with_nothing_new_fast_forwards_to_the_remote() {
    let (_remote, one, two) = pair(&[("a.json", "0")]);
    let tip = commit_here(&one, &[("a.json", "1")]);
    sync(&one, true);
    let synced = sync(&two, false);
    assert!(!synced.merged);
    assert_eq!(synced.new, tip);
    assert_eq!(two.head().unwrap().id, tip);
    assert_eq!(text(&two, "a.json"), "1");
}

#[test]
fn a_remote_with_nothing_new_leaves_the_head_alone() {
    let (_remote, _one, two) = pair(&[("a.json", "0")]);
    let ours = commit_here(&two, &[("a.json", "5")]);
    let synced = sync(&two, true);
    assert!(!synced.merged);
    assert_eq!(synced.new, ours);
    assert!(synced.pushed);
    assert_eq!(two.head().unwrap().id, ours);
}

#[test]
fn a_file_one_side_edited_and_the_other_deleted_keeps_the_edit_and_records_it() {
    let (_remote, one, two) = pair(&[("a.json", "0"), ("b.json", "0")]);
    commit_here(&one, &[("b.json", "0")]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "9"), ("b.json", "0")]);
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts.len(), 1);
    assert_eq!(synced.conflicts[0].kind, ConflictKind::EditDelete);
    assert_eq!(text(&two, "a.json"), "9");
    let found = records(&two);
    assert_eq!(found[0].kept, Side::Local);
    assert_eq!(found[0].remote.blob, None);
}

/// A mounted repository with three commits in a line, and a pointer file for
/// each as a mount pin of it.
struct Mounted {
    repo: Scenario,
    commits: [ObjectId; 3],
}

impl Mounted {
    fn new() -> Self {
        let repo = Scenario::new();
        let commits = [
            repo.commit(&[("f", "0")]),
            repo.commit(&[("f", "1")]),
            repo.commit(&[("f", "2")]),
        ];
        Self { repo, commits }
    }

    fn pin(&self, commit: ObjectId) -> String {
        board_scenario::seed::mount_of(&self.repo.path(), commit)
    }
}

/// Syncs a clone whose mount pin moved to `local` against a remote whose
/// moved to `remote`, from `base`, and gives the pin the clone ends with.
fn pins(base: &str, local: &str, remote: &str) -> (Synced, String) {
    let (_remote, one, two) = pair(&[("mount.json", base)]);
    commit_here(&one, &[("mount.json", remote)]);
    sync(&one, true);
    commit_here(&two, &[("mount.json", local)]);
    let synced = sync(&two, false);
    let pin = text(&two, "mount.json");
    (synced, pin)
}

#[test]
fn two_moved_pins_take_the_one_that_descends_from_the_other_without_a_record() {
    let mounted = Mounted::new();
    let [old, middle, new] = mounted.commits;
    let (synced, pin) = pins(&mounted.pin(old), &mounted.pin(middle), &mounted.pin(new));
    assert_eq!(pin, mounted.pin(new));
    assert_eq!(synced.conflicts, Vec::new());
    assert_eq!(synced.pins.len(), 1);
    assert_eq!(synced.pins[0].basis, PinBasis::Descendant);
    let (synced, pin) = pins(&mounted.pin(old), &mounted.pin(new), &mounted.pin(middle));
    assert_eq!(pin, mounted.pin(new));
    assert_eq!(synced.conflicts, Vec::new());
}

#[test]
fn two_moved_pins_where_a_commit_is_missing_take_the_remote_pin_without_a_conflict_record() {
    let mounted = Mounted::new();
    let [old, middle, _] = mounted.commits;
    let missing = ObjectId::from_hex(&"ab".repeat(20)).unwrap();
    let (synced, pin) = pins(
        &mounted.pin(old),
        &mounted.pin(middle),
        &mounted.pin(missing),
    );
    assert_eq!(pin, mounted.pin(missing));
    assert_eq!(synced.pins[0].basis, PinBasis::Unknown);
    assert_eq!(synced.conflicts, Vec::new());
    // Guarded sync still refuses an unsettled unknown pin.
    let (_remote, one, two) = pair(&[("mount.json", &mounted.pin(old))]);
    commit_here(&one, &[("mount.json", &mounted.pin(missing))]);
    sync(&one, true);
    let local = commit_here(&two, &[("mount.json", &mounted.pin(middle))]);
    two.track(local);
    let refused = guarded(&two).unwrap_err();
    assert_eq!(refused.code(), board_model::Code::SyncConflicted);
}

#[test]
fn a_pin_merged_without_its_commits_never_moves_back_on_the_clone_that_pushed_it() {
    let mounted = Mounted::new();
    let [old, middle, _] = mounted.commits;
    let missing = ObjectId::from_hex(&"ab".repeat(20)).unwrap();
    let (_remote, one, two) = pair(&[("mount.json", &mounted.pin(old))]);
    commit_here(&one, &[("mount.json", &mounted.pin(missing))]);
    sync(&one, true);
    commit_here(&two, &[("mount.json", &mounted.pin(middle))]);
    assert!(sync(&two, true).pushed);
    sync(&one, true);
    assert_eq!(text(&one, "mount.json"), mounted.pin(missing));
}

#[test]
fn two_clones_creating_one_task_file_end_with_one_frontmatter_block_and_a_record() {
    let (_remote, one, two) = pair(&[("a.json", "0")]);
    let file = |title: &str| format!("---\n$type: tasks/task/v2\ntitle: {title}\n---\n");
    commit_here(&one, &[("a.json", "0"), ("t.md", &file("one"))]);
    commit_here(&two, &[("a.json", "0"), ("t.md", &file("two"))]);
    sync(&one, true);
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts.len(), 1);
    assert_eq!(text(&two, "t.md"), file("one"));
}

#[test]
fn local_records_that_fail_a_schema_the_remote_changed_are_reported() {
    let schema = |max: u32| {
        format!(r#"{{"type":"object","properties":{{"n":{{"type":"integer","maximum":{max}}}}}}}"#)
    };
    let record = |n: u32| format!(r#"{{"$type":"t/x/v1","n":{n}}}"#);
    let (_remote, one, two) = pair(&[
        (".board/types/t/x/v1.schema.json", &schema(100)),
        ("r.json", &record(1)),
    ]);
    commit_here(
        &one,
        &[
            (".board/types/t/x/v1.schema.json", &schema(5)),
            ("r.json", &record(1)),
        ],
    );
    sync(&one, true);
    commit_here(
        &two,
        &[
            (".board/types/t/x/v1.schema.json", &schema(200)),
            ("r.json", &record(50)),
        ],
    );
    let synced = sync(&two, false);
    assert_eq!(synced.failing, ["r.json"]);
}

/// A schema for `t/x/v1` that denies unknown fields and caps `n` at `max`.
fn closed_schema(max: u32) -> String {
    format!(
        r#"{{"type":"object","additionalProperties":false,"properties":{{"$type":{{"type":"string"}},"n":{{"type":"integer","maximum":{max}}}}}}}"#
    )
}

/// A `t/x/v1` record holding `n`.
fn closed_record(n: u32) -> String {
    format!(r#"{{"$type":"t/x/v1","n":{n}}}"#)
}

/// Two clones that each change the closed schema of `r.json`'s type, the
/// first to cap `n` at 5 and push, the second to cap it at 200 and write
/// `r.json` holding `n`. The second is left unsynced.
fn clashing_schemas(n: u32) -> (Scenario, Scenario, Scenario) {
    let (remote, one, two) = pair(&[
        (".board/types/t/x/v1.schema.json", &closed_schema(100)),
        ("r.json", &closed_record(1)),
    ]);
    commit_here(
        &one,
        &[
            (".board/types/t/x/v1.schema.json", &closed_schema(5)),
            ("r.json", &closed_record(1)),
        ],
    );
    sync(&one, true);
    let local = commit_here(
        &two,
        &[
            (".board/types/t/x/v1.schema.json", &closed_schema(200)),
            ("r.json", &closed_record(n)),
        ],
    );
    two.track(local);
    (remote, one, two)
}

/// Syncs `clone` guarded on `main`, so that it refuses on any conflict.
fn guarded(clone: &Scenario) -> Result<Synced, crate::SyncError> {
    let mut push = |_: &crate::Pushing| crate::BeforePush::Push;
    let mut guard = crate::Guard {
        branch: "main".to_owned(),
        before_push: &mut push,
    };
    clone.open().sync_in(
        crate::SyncMode::Guarded(&mut guard),
        false,
        Deadline::after(GIT_DEADLINE),
        Duration::ZERO,
    )
}

#[test]
fn a_local_record_that_meets_a_closed_schema_both_sides_changed_is_not_failing() {
    let (_remote, _one, two) = clashing_schemas(3);
    // The schema clash is a conflict of its own, so a guarded sync
    // refuses naming the schema and never the record.
    let refused = guarded(&two).unwrap_err();
    assert_eq!(
        refused.code(),
        board_model::Code::SyncConflicted,
        "{refused}"
    );
    let crate::SyncError::Conflicted { paths, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(paths, &[".board/types/t/x/v1.schema.json"]);
    let synced = sync(&two, false);
    assert!(synced.merged);
    assert_eq!(synced.failing, Vec::<String>::new());
}

#[test]
fn a_local_record_that_breaks_a_closed_schema_both_sides_changed_is_failing() {
    let (_remote, _one, two) = clashing_schemas(50);
    let refused = guarded(&two).unwrap_err();
    assert_eq!(
        refused.code(),
        board_model::Code::SyncConflicted,
        "{refused}"
    );
    let crate::SyncError::Conflicted { paths, .. } = &refused else {
        panic!("{refused:?}");
    };
    assert_eq!(paths, &[".board/types/t/x/v1.schema.json", "r.json"]);
    let synced = sync(&two, false);
    assert_eq!(synced.failing, ["r.json"]);
}

#[test]
fn a_text_file_both_sides_changed_in_different_places_keeps_both_changes_without_a_record() {
    let (_remote, one, two) = pair(&[("daily.md", "a\nb\nc\nd\ne\nf\ng\n")]);
    commit_here(&one, &[("daily.md", "a\nb\nc\nd\ne\nf\ng\nphone\n")]);
    sync(&one, true);
    commit_here(&two, &[("daily.md", "agent\na\nb\nc\nd\ne\nf\ng\n")]);
    let synced = sync(&two, false);
    assert!(synced.merged);
    assert_eq!(synced.conflicts, Vec::new());
    assert_eq!(records(&two).len(), 0);
    let merged = "agent\na\nb\nc\nd\ne\nf\ng\nphone\n";
    assert_eq!(text(&two, "daily.md"), merged);
    assert_eq!(
        std::fs::read_to_string(two.workdir().join("daily.md")).unwrap(),
        merged
    );
}

#[test]
fn a_text_file_both_sides_changed_on_one_line_takes_the_remote_and_records_it() {
    let (_remote, one, two) = pair(&[("daily.md", "a\nb\nc\n")]);
    commit_here(&one, &[("daily.md", "a\nphone\nc\n")]);
    sync(&one, true);
    commit_here(&two, &[("daily.md", "a\nagent\nc\n")]);
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts.len(), 1);
    assert_eq!(text(&two, "daily.md"), "a\nphone\nc\n");
    assert_eq!(records(&two).len(), 1);
}

fn record_files(clone: &Scenario) -> std::collections::BTreeMap<String, String> {
    (clone.head().unwrap().files.into_iter())
        .filter(|(path, _)| path.starts_with("conflicts/"))
        .map(|(path, bytes)| (path, String::from_utf8(bytes).unwrap()))
        .collect()
}

#[test]
fn a_later_conflict_at_an_already_conflicted_path_replaces_the_earlier_record() {
    let (_remote, one, two) = pair(&[("a.json", "0")]);
    commit_here(&one, &[("a.json", "1")]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "2")]);
    sync(&two, true);
    let earlier = record_files(&two);
    assert_eq!(earlier.len(), 1);
    sync(&one, false);
    let (name, record) = earlier.iter().next().unwrap();
    commit_here(&one, &[("a.json", "3"), (name, record)]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "4"), (name, record)]);
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts.len(), 1);
    let found = record_files(&two);
    assert_eq!(found.len(), 1, "{:?}", found.keys());
    assert!(!found.contains_key(name));
    assert!(found.contains_key(synced.conflicts[0].record.as_str()));
}

#[test]
fn a_clean_mount_pin_resolution_removes_a_prior_conflict_receipt_for_that_pin() {
    let mounted = Mounted::new();
    let [old, middle, new] = mounted.commits;
    let (_remote, one, two) = pair(&[("mount.json", &mounted.pin(old))]);
    let old_receipt = board_model::canonical_json(
        &Conflict {
            path: "mount.json".to_owned(),
            kind: ConflictKind::BothChanged,
            kept: Side::Remote,
            base: Some(one.blob(&mounted.pin(old))),
            local: board_model::Version {
                blob: Some(one.blob(&mounted.pin(middle))),
                commit: old,
                author: "A <a@example.com>".to_owned(),
            },
            remote: board_model::Version {
                blob: Some(one.blob(&mounted.pin(new))),
                commit: new,
                author: "B <b@example.com>".to_owned(),
            },
        }
        .to_value(),
    );
    commit_here(
        &one,
        &[
            ("mount.json", &mounted.pin(new)),
            ("conflicts/oldpin.json", old_receipt.as_str()),
        ],
    );
    sync(&one, true);
    commit_here(
        &two,
        &[
            ("mount.json", &mounted.pin(middle)),
            ("conflicts/oldpin.json", old_receipt.as_str()),
        ],
    );
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts, Vec::new());
    assert_eq!(synced.pins.len(), 1);
    assert_eq!(synced.pins[0].basis, PinBasis::Descendant);
    assert!(record_files(&two).is_empty());
    assert!(!two.workdir().join("conflicts/oldpin.json").exists());
}

#[test]
fn a_clean_merge_or_stale_target_removes_prior_conflict_receipts_and_keeps_unrelated_or_malformed_ones()
 {
    let (_remote, one, two) = pair(&[("a.json", "0"), ("b.json", "0"), ("c.json", "0")]);
    // Conflict on a.json and b.json.
    commit_here(&one, &[("a.json", "1"), ("b.json", "1"), ("c.json", "0")]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "2"), ("b.json", "2"), ("c.json", "0")]);
    sync(&two, true);
    sync(&one, false);
    let existing = record_files(&two);
    assert_eq!(existing.len(), 2);
    let (a_rec, a_body) = existing
        .iter()
        .find(|(_, body)| body.contains("\"a.json\""))
        .unwrap();
    let (b_rec, b_body) = existing
        .iter()
        .find(|(_, body)| body.contains("\"b.json\""))
        .unwrap();

    // Clone one edits a.json to a brand new resolved value ("resolved"),
    // leaves b.json untouched, deletes c.json (adding a stale receipt for it),
    // and adds a malformed file + a non-conflict JSON file under conflicts/.
    let stale_c = board_model::canonical_json(
        &Conflict {
            path: "c.json".to_owned(),
            kind: ConflictKind::EditDelete,
            kept: Side::Local,
            base: Some(one.blob("0")),
            local: board_model::Version {
                blob: Some(one.blob("0")),
                commit: one.head().unwrap().id,
                author: "A <a@example.com>".to_owned(),
            },
            remote: board_model::Version {
                blob: None,
                commit: one.head().unwrap().id,
                author: "B <b@example.com>".to_owned(),
            },
        }
        .to_value(),
    );
    let non_conflict = r#"{"$type": "other/note/v1", "path": "a.json"}"#;
    commit_here(
        &one,
        &[
            ("a.json", "resolved"),
            ("b.json", "1"),
            (a_rec.as_str(), a_body.as_str()),
            (b_rec.as_str(), b_body.as_str()),
            ("conflicts/stale-c.json", stale_c.as_str()),
            ("conflicts/malformed.json", "not json {"),
            ("conflicts/other.json", non_conflict),
        ],
    );
    sync(&one, true);
    commit_here(
        &two,
        &[
            ("a.json", "1"),
            ("b.json", "1"),
            ("d.json", "added"),
            (a_rec.as_str(), a_body.as_str()),
            (b_rec.as_str(), b_body.as_str()),
        ],
    );
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts, Vec::new());
    let after = record_files(&two);
    // a_rec was resolved and stale-c was deleted cleanly -> both removed.
    assert!(!after.contains_key(a_rec), "{after:?}");
    assert!(!after.contains_key("conflicts/stale-c.json"), "{after:?}");
    // b_rec is still unresolved (b.json untouched and still holds remote.blob "1") -> kept.
    assert!(after.contains_key(b_rec), "{after:?}");
    // Malformed and non-conflict files under conflicts/ are never deleted.
    assert_eq!(
        after.get("conflicts/malformed.json").map(String::as_str),
        Some("not json {")
    );
    assert_eq!(
        after.get("conflicts/other.json").map(String::as_str),
        Some(non_conflict)
    );
}

#[test]
fn resolving_a_conflict_by_restoring_the_local_blob_removes_the_receipt_on_next_merge() {
    let (_remote, one, two) = pair(&[("a.json", "0"), ("b.json", "0")]);
    commit_here(&one, &[("a.json", "1"), ("b.json", "0")]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "2"), ("b.json", "0")]);
    sync(&two, true);
    sync(&one, false);
    let (a_rec, a_body) = only_record(&two);
    // Clone one resolves by restoring the local blob "2" (which still matches local.blob).
    commit_here(
        &one,
        &[
            ("a.json", "2"),
            ("b.json", "0"),
            (a_rec.as_str(), a_body.as_str()),
        ],
    );
    sync(&one, true);
    // Clone two edits an unrelated file and merges.
    commit_here(
        &two,
        &[
            ("a.json", "1"),
            ("b.json", "changed"),
            (a_rec.as_str(), a_body.as_str()),
        ],
    );
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts, Vec::new());
    assert_eq!(text(&two, "a.json"), "2");
    assert!(record_files(&two).is_empty());
}

#[test]
fn a_clean_text_merge_removes_a_prior_conflict_receipt_for_that_file() {
    let (_remote, one, two) = pair(&[("daily.md", "a\nb\nc\nd\ne\nf\ng\n")]);
    commit_here(&one, &[("daily.md", "a\nremote\nc\nd\ne\nf\ng\n")]);
    sync(&one, true);
    commit_here(&two, &[("daily.md", "a\nlocal\nc\nd\ne\nf\ng\n")]);
    sync(&two, true);
    sync(&one, false);
    let (rec, body) = only_record(&two);
    // Both sides now edit non-overlapping ends so the text merges cleanly.
    commit_here(
        &one,
        &[
            ("daily.md", "a\nremote\nc\nd\ne\nf\ng\nphone\n"),
            (rec.as_str(), body.as_str()),
        ],
    );
    sync(&one, true);
    commit_here(
        &two,
        &[
            ("daily.md", "agent\na\nremote\nc\nd\ne\nf\ng\n"),
            (rec.as_str(), body.as_str()),
        ],
    );
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts, Vec::new());
    assert_eq!(
        text(&two, "daily.md"),
        "agent\na\nremote\nc\nd\ne\nf\ng\nphone\n"
    );
    assert!(record_files(&two).is_empty());
}

/// Two clones that edit `a.json`, the first pushed: the second is left
/// unsynced, about to record one conflict.
fn conflicting() -> (Scenario, Scenario, Scenario) {
    let (remote, one, two) = pair(&[("a.json", "0")]);
    commit_here(&one, &[("a.json", "1")]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "2")]);
    (remote, one, two)
}

/// The one conflict record `clone`'s HEAD holds: its path and its bytes.
fn only_record(clone: &Scenario) -> (String, String) {
    let found = record_files(clone);
    assert_eq!(found.len(), 1, "{:?}", found.keys());
    found.into_iter().next().unwrap()
}

#[test]
fn a_conflict_record_already_at_its_path_keeps_its_bytes() {
    let (_remote, _one, plain) = conflicting();
    sync(&plain, false);
    let (path, earlier) = only_record(&plain);

    let (_remote, one, two) = pair(&[("a.json", "0")]);
    commit_here(&one, &[("a.json", "1")]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "2"), (path.as_str(), earlier.as_str())]);
    let synced = sync(&two, false);
    assert_eq!(synced.conflicts.len(), 1);
    assert_eq!(synced.conflicts[0].record, path);
    assert_eq!(record_files(&two), [(path, earlier)].into_iter().collect());
}

#[test]
fn two_clones_that_make_the_same_conflict_record_never_conflict_about_it() {
    let remote = Scenario::new();
    remote.identified().accepting_pushes();
    remote.commit(&[("a.json", "0")]);
    let [one, two, three] = [(); 3].map(|()| Scenario::clone_of(&remote));
    for clone in [&one, &two, &three] {
        clone.identified();
    }
    commit_here(&one, &[("a.json", "1")]);
    sync(&one, true);
    commit_here(&two, &[("a.json", "2")]);
    // Another parent gives `three`'s commit another id, with the same file.
    commit_here(&three, &[("a.json", "0"), ("b.json", "1")]);
    commit_here(&three, &[("a.json", "2"), ("b.json", "1")]);
    sync(&two, true);
    let held = record_files(&two);
    assert_eq!(held.len(), 1);
    let synced = sync(&three, true);
    // The clone makes the record the other already pushed: that one stands.
    assert_eq!(record_files(&three), held);
    assert_eq!(synced.conflicts.len(), 1);
    assert!(held.contains_key(synced.conflicts[0].record.as_str()));
    // A fourth merge of the two clones' records finds no conflict in them.
    let again = sync(&two, true);
    assert_eq!(again.conflicts, Vec::new());
    assert_eq!(record_files(&two), held);
}

#[test]
fn merging_the_same_commits_twice_gives_the_same_conflict_record_bytes_and_name() {
    let remote = Scenario::new();
    remote.identified().accepting_pushes();
    remote.commit(&[("a.json", "0")]);
    let [one, two, three] = [(); 3].map(|()| Scenario::clone_of(&remote));
    for clone in [&one, &two, &three] {
        clone.identified();
    }
    commit_here(&one, &[("a.json", "1")]);
    sync(&one, true);
    // `two` and `three` commit the same tree on the same parent, so the
    // commit has one id.
    let ours = commit_here(&two, &[("a.json", "2")]);
    assert_eq!(commit_here(&three, &[("a.json", "2")]), ours);
    sync(&two, false);
    sync(&three, false);
    assert_eq!(record_files(&two), record_files(&three));
    assert_eq!(record_files(&two).len(), 1);
}

#[test]
fn two_appends_at_the_end_of_a_text_file_both_stay_remote_first_and_record_nothing() {
    let (_remote, one, two) = pair(&[("daily.md", "a\nb\n")]);
    commit_here(&one, &[("daily.md", "a\nb\nphone\n")]);
    sync(&one, true);
    commit_here(&two, &[("daily.md", "a\nb\nagent\n")]);
    let synced = sync(&two, true);
    assert!(synced.merged && synced.pushed);
    assert_eq!(synced.conflicts, Vec::new());
    assert_eq!(records(&two).len(), 0);
    assert_eq!(text(&two, "daily.md"), "a\nb\nphone\nagent\n");
    assert_eq!(
        std::fs::read_to_string(two.workdir().join("daily.md")).unwrap(),
        "a\nb\nphone\nagent\n"
    );
}

#[test]
fn the_same_conflict_with_the_sides_swapped_has_one_record_name() {
    // `second` is the clone that merges: its commit is the local side.
    let merged_with = |local: &str, remote: &str| {
        let (_remote, first, second) = pair(&[("a.json", "0")]);
        commit_here(&first, &[("a.json", remote)]);
        sync(&first, true);
        commit_here(&second, &[("a.json", local)]);
        sync(&second, false);
        record_files(&second).into_keys().collect::<Vec<_>>()
    };
    let names = merged_with("1", "2");
    assert_eq!(names.len(), 1);
    assert_eq!(names, merged_with("2", "1"));
}

/// `.board/board.json` holding the board id `id` in `min_board`.
fn holding_id(id: &str) -> String {
    format!(
        r#"{{"$type": "board/config/v1", "min_board": {{"version": "0.0.0", "board_id": "{id}"}}}}"#
    )
}

const FIRST_ID: &str = "01h8xgjwbwbkphmq0aqfj1kzy6";
const SECOND_ID: &str = "02h8xgjwbwbkphmq0aqfj1kzy6";

/// Both clones draw an id before either pulls the other's: the second
/// sync would take the id pushed first in place of the one its clone
/// holds, so it is refused before HEAD moves, naming both ids.
#[test]
fn a_sync_that_would_change_the_board_id_its_clone_holds_is_refused_naming_both_and_moves_nothing()
{
    let (_remote, one, two) = pair(&[("a.json", "0")]);
    let first = holding_id(FIRST_ID);
    let second = holding_id(SECOND_ID);
    commit_here(&one, &[("a.json", "0"), (".board/board.json", &first)]);
    let held = commit_here(&two, &[("a.json", "0"), (".board/board.json", &second)]);
    two.track(held);
    assert!(sync(&one, true).pushed);
    let (index, tracking) = (two.index(), tracking_ref(&two));
    let refused = (two.open())
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert_eq!(refused.code(), board_model::Code::ConfigBoardIdChanged);
    let message = refused.to_string();
    assert!(
        message.contains(FIRST_ID) && message.contains(SECOND_ID),
        "{message}"
    );
    assert_eq!(two.head().unwrap().id, held);
    assert_eq!(two.index(), index);
    assert_eq!(tracking_ref(&two), tracking);
    assert_eq!(records(&two), Vec::<Conflict>::new());
    let on_disk = std::fs::read_to_string(two.workdir().join(".board/board.json")).unwrap();
    assert_eq!(on_disk, second);
}

/// The remote-tracking ref's file.
fn tracking_ref(clone: &Scenario) -> String {
    std::fs::read_to_string(clone.workdir().join(".git/refs/remotes/origin/main")).unwrap()
}

/// `.board/board.json` as a Board without board ids writes it: no id, and
/// `min_board` as `floor` and `plugins` as `plugins`, both JSON.
fn holding_no_id(floor: &str, plugins: &str) -> String {
    format!(r#"{{"$type": "board/config/v1", "min_board": {floor}, "plugins": {plugins}}}"#)
}

/// The settings of `clone`'s HEAD, as JSON.
fn settings(clone: &Scenario) -> serde_json::Value {
    serde_json::from_str(&text(clone, ".board/board.json")).unwrap()
}

/// A clone that holds an id meets a remote whose settings a clone on an
/// older Board changed before it pulled the id, such as by enabling a
/// plugin: the merge takes the remote's settings and keeps the held id in
/// them, as a clone with no id takes the remote's. `min_board` is the held
/// one when the remote left it as it was, and the remote's with the id
/// added when the remote changed it to an object.
#[test]
fn a_sync_that_brings_settings_with_no_board_id_keeps_the_id_its_clone_holds() {
    for (remote_floor, kept_floor) in [
        (
            r#""0.0.0""#,
            serde_json::json!({"version": "0.0.0", "board_id": SECOND_ID}),
        ),
        (
            r#"{"version": "0.1.0"}"#,
            serde_json::json!({"version": "0.1.0", "board_id": SECOND_ID}),
        ),
    ] {
        let base = holding_no_id(r#""0.0.0""#, "[]");
        let (_remote, one, two) = pair(&[("a.json", "0"), (".board/board.json", &base)]);
        let theirs = holding_no_id(remote_floor, r#"["tasks"]"#);
        commit_here(&one, &[("a.json", "0"), (".board/board.json", &theirs)]);
        let held = holding_id(SECOND_ID);
        commit_here(&two, &[("a.json", "1"), (".board/board.json", &held)]);
        assert!(sync(&one, true).pushed);
        let synced = sync(&two, true);
        assert!(synced.merged && synced.pushed);
        let kept = settings(&two);
        assert_eq!(kept["min_board"], kept_floor);
        assert_eq!(kept["plugins"], serde_json::json!(["tasks"]));
        assert_eq!(text(&two, "a.json"), "1");
        let on_disk = std::fs::read_to_string(two.workdir().join(".board/board.json")).unwrap();
        assert_eq!(on_disk, text(&two, ".board/board.json"));
        // The older clone then takes the id with the rest of the merge.
        sync(&one, false);
        assert_eq!(settings(&one)["min_board"]["board_id"], SECOND_ID);
    }
}

/// The twin: a remote whose settings change `min_board` to something other
/// than an object, and hold no id, is refused, as two ids are, and moves
/// nothing.
#[test]
fn a_sync_that_brings_settings_with_no_board_id_and_a_changed_text_floor_is_refused() {
    let base = holding_no_id(r#""0.0.0""#, "[]");
    let (_remote, one, two) = pair(&[("a.json", "0"), (".board/board.json", &base)]);
    let theirs = holding_no_id(r#""0.1.0""#, r#"["tasks"]"#);
    commit_here(&one, &[("a.json", "0"), (".board/board.json", &theirs)]);
    let mine = holding_id(SECOND_ID);
    let held = commit_here(&two, &[("a.json", "1"), (".board/board.json", &mine)]);
    two.track(held);
    assert!(sync(&one, true).pushed);
    let (index, tracking) = (two.index(), tracking_ref(&two));
    let refused = (two.open())
        .sync(true, Deadline::after(GIT_DEADLINE), Duration::ZERO)
        .unwrap_err();
    assert_eq!(refused.code(), board_model::Code::ConfigBoardIdChanged);
    assert!(refused.to_string().contains(SECOND_ID), "{refused}");
    assert_eq!(two.head().unwrap().id, held);
    assert_eq!(two.index(), index);
    assert_eq!(tracking_ref(&two), tracking);
    let on_disk = std::fs::read_to_string(two.workdir().join(".board/board.json")).unwrap();
    assert_eq!(on_disk, mine);
}

/// A guarded sync, which autosync runs, refuses any file both sides changed
/// before it looks at ids, so two clones that each changed the settings
/// meet `board::sync::conflicted`, whatever ids they hold, and nothing
/// moves.
#[test]
fn a_guarded_sync_where_both_clones_changed_the_settings_is_refused_as_a_conflict() {
    for theirs in [
        holding_id(FIRST_ID),
        holding_no_id(r#""0.0.0""#, r#"["tasks"]"#),
    ] {
        let base = holding_no_id(r#""0.0.0""#, "[]");
        let (_remote, one, two) = pair(&[("a.json", "0"), (".board/board.json", &base)]);
        commit_here(&one, &[("a.json", "0"), (".board/board.json", &theirs)]);
        let held = commit_here(
            &two,
            &[
                ("a.json", "0"),
                (".board/board.json", &holding_id(SECOND_ID)),
            ],
        );
        two.track(held);
        assert!(sync(&one, true).pushed);
        let mut push = |_: &crate::Pushing| crate::BeforePush::Push;
        let mut guard = crate::Guard {
            branch: "main".to_owned(),
            before_push: &mut push,
        };
        let refused = (two.open())
            .sync_in(
                crate::SyncMode::Guarded(&mut guard),
                true,
                Deadline::after(GIT_DEADLINE),
                Duration::ZERO,
            )
            .unwrap_err();
        assert_eq!(
            refused.code(),
            board_model::Code::SyncConflicted,
            "{refused}"
        );
        assert_eq!(two.head().unwrap().id, held);
    }
}

/// The twin: a clone that holds no id yet takes the first one the remote
/// holds, and one that holds the same id merges as any other file does.
#[test]
fn a_sync_that_brings_a_clone_its_first_board_id_or_the_one_it_holds_merges() {
    let (_remote, one, two) = pair(&[("a.json", "0")]);
    let first = holding_id(FIRST_ID);
    commit_here(&one, &[("a.json", "0"), (".board/board.json", &first)]);
    commit_here(&two, &[("a.json", "1")]);
    assert!(sync(&one, true).pushed);
    let synced = sync(&two, true);
    assert!(synced.merged);
    assert_eq!(text(&two, ".board/board.json"), first);
    commit_here(&two, &[("a.json", "2"), (".board/board.json", &first)]);
    commit_here(
        &one,
        &[
            ("a.json", "1"),
            ("b.json", "3"),
            (".board/board.json", &first),
        ],
    );
    assert!(sync(&one, true).pushed);
    assert!(sync(&two, true).merged);
    assert_eq!(text(&two, ".board/board.json"), first);
}
