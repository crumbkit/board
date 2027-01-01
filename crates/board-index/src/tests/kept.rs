//! Kept decisions read back: by path, with their detail, and refused with
//! the index code when a value cannot be read.

use super::*;

/// One mounted entry, as a source's decision keeps it.
fn row(path: &str, code: Option<Code>) -> Resolved {
    Resolved {
        source: Source::Commit(blob(9)),
        path: path.to_owned(),
        logical: Some(format!("/vendor/{path}").parse().unwrap()),
        blob: Some(blob(1)),
        size: Some(2),
        role: Some(Role::Json),
        typed: None,
        schema: None,
        kind: Kind::Record,
        code,
        change: board_model::Change::Committed,
    }
}

/// The rows kept under one key after its one row's `column` is set to
/// `value` in the file, or the code and message reading them fails with.
fn kept_with(column: &str, value: &str) -> Result<Vec<KeptRow>, (Code, String)> {
    let cache = tempfile::tempdir().unwrap();
    let key = board_model::Digest::of(b"key");
    let open = || Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let writer = open().write().unwrap();
    let entry = row("tasks/a", Some(Code::RefDangling));
    writer
        .put_decision(&key, Place::WorkingTree, [(&entry, None)])
        .unwrap();
    writer.decide(Vec::new()).unwrap();
    let file = Connection::open(location(cache.path(), Path::new(ROOT))).unwrap();
    let sql = format!("UPDATE decided SET {column} = ?1");
    file.execute(&sql, [value]).unwrap();
    drop(file);
    let writer = open().write().unwrap();
    (writer.decision(&key)).map_err(|error| (error.code(), error.to_string()))
}

#[test]
fn a_kept_row_whose_logical_path_kind_code_or_change_cannot_be_read_fails_with_the_index_code_and_its_twin_reads()
 {
    let named = "/vendor/tasks/a (tasks/a in its source)";
    for (column, admitted, refused, path) in [
        ("logical", "/vendor/tasks/a", "no/slash", "tasks/a"),
        ("kind", "record", "recorded", named),
        ("code", "board::ref::dangling", "board::ref::lost", named),
        ("change", "uncommitted", "changed", named),
    ] {
        let rows = kept_with(column, admitted).unwrap();
        let expected = KeptRow {
            path: "tasks/a".to_owned(),
            logical: Some("/vendor/tasks/a".parse().unwrap()),
            kind: Kind::Record,
            code: Some(Code::RefDangling),
            detail: None,
            change: if column == "change" {
                board_model::Change::Uncommitted
            } else {
                board_model::Change::Committed
            },
        };
        assert_eq!(rows, [expected], "{column}");
        assert_eq!(
            kept_with(column, refused),
            Err((
                Code::IndexFailed,
                format!("the index keeps {column} {refused:?} for {path}, which cannot be read")
            )),
            "{column}"
        );
    }
}

#[test]
fn kept_rows_come_back_by_path_with_their_detail() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    let key = board_model::Digest::of(b"key");
    let (b, a) = (row("b", None), row("a", Some(Code::JsonParse)));
    writer
        .put_decision(
            &key,
            Place::WorkingTree,
            [(&b, None), (&a, Some("{}".to_owned()))],
        )
        .unwrap();
    let rows = writer.decision(&key).unwrap();
    let read: Vec<(&str, Option<Code>, Option<&str>)> = (rows.iter())
        .map(|row| (row.path.as_str(), row.code, row.detail.as_deref()))
        .collect();
    assert_eq!(
        read,
        [("a", Some(Code::JsonParse), Some("{}")), ("b", None, None)]
    );
}

#[test]
fn a_working_tree_row_keeps_its_change_and_a_mounted_row_reads_as_committed() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    let key = board_model::Digest::of(b"key");
    let uncommitted = |source| Resolved {
        source,
        change: board_model::Change::Uncommitted,
        ..row("a", None)
    };
    let (worktree, mounted) = (
        uncommitted(Source::WorkingTree),
        uncommitted(Source::Commit(blob(9))),
    );
    for (entry, change) in [
        (worktree, board_model::Change::Uncommitted),
        (mounted, board_model::Change::Committed),
    ] {
        writer
            .put_decision(&key, Place::WorkingTree, [(&entry, None)])
            .unwrap();
        assert_eq!(
            writer.decision(&key).unwrap()[0].change,
            change,
            "{:?}",
            entry.source
        );
    }
}

#[test]
fn kept_under_checks_prunes_slot_key_and_rejects_corrupt_rows() {
    let cache = tempfile::tempdir().unwrap();
    let key = board_model::Digest::of(b"slot");
    let open = || Index::open(Some(cache.path()), Path::new(ROOT)).unwrap();
    let writer = open().write().unwrap();
    let entry = row("tasks/a", Some(Code::RefDangling));
    writer
        .put_decision(&key, Place::WorkingTree, [(&entry, None)])
        .unwrap();
    writer
        .put_slot(
            &key,
            &Slot {
                key: "tree-v1".to_owned(),
                head: None,
                directories: Vec::new(),
                probes: Vec::new(),
            },
            false,
        )
        .unwrap();
    let decided = writer.decide(Vec::new()).unwrap();

    // Matching slot key and prune count returns rows.
    let found = decided
        .kept_under(&key, Some("tree-v1"), "tasks/", "tasks0")
        .unwrap()
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, "tasks/a");
    assert_eq!(found[0].2, Kind::Record);
    assert_eq!(found[0].3, Some(Code::RefDangling));

    // Mismatched slot key returns Ok(None) so callers fall back cleanly.
    assert_eq!(
        decided
            .kept_under(&key, Some("tree-v2"), "tasks/", "tasks0")
            .unwrap(),
        None
    );

    // Concurrent slot update increments prunes and changes slots.key -> Ok(None).
    let writer2 = open().write().unwrap();
    writer2
        .put_slot(
            &key,
            &Slot {
                key: "tree-v2".to_owned(),
                head: None,
                directories: Vec::new(),
                probes: Vec::new(),
            },
            true,
        )
        .unwrap();
    writer2.decide(Vec::new()).unwrap();
    assert_eq!(
        decided
            .kept_under(&key, Some("tree-v1"), "tasks/", "tasks0")
            .unwrap(),
        None
    );
    assert_eq!(
        decided.kept_under(&key, None, "tasks/", "tasks0").unwrap(),
        None
    );

    // Corrupt kind, code, or logical propagates IndexError::Unreadable.
    for (column, bad) in [
        ("logical", "no/slash"),
        ("kind", "not-a-kind"),
        ("code", "board::ref::bogus"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let w = Index::open(Some(dir.path()), Path::new(ROOT))
            .unwrap()
            .write()
            .unwrap();
        w.put_decision(&key, Place::WorkingTree, [(&entry, None)])
            .unwrap();
        let d = w.decide(Vec::new()).unwrap();
        let file = Connection::open(location(dir.path(), Path::new(ROOT))).unwrap();
        file.execute(&format!("UPDATE decided SET {column} = ?1"), [bad])
            .unwrap();
        drop(file);
        let err = d.kept_under(&key, None, "tasks/", "tasks0").unwrap_err();
        assert_eq!(err.code(), Code::IndexFailed, "{column}");
    }
}

#[test]
fn slot_pointers_excludes_all_walk_level_degradation_codes() {
    let writer = Index::fall_back().unwrap().write().unwrap();
    let slot = board_model::Digest::of(b"slot");
    let reading = Reading::untyped(Role::Json);
    writer
        .put_blob(
            blob(1),
            &reading,
            &BlobFact {
                kind: Kind::Pointer,
                record_type: None,
                code: None,
                reason: None,
                links: Vec::new(),
            },
        )
        .unwrap();
    let pointer = |path: &str, code: Option<Code>| Resolved {
        source: Source::WorkingTree,
        path: path.to_owned(),
        logical: Some(format!("/{path}").parse().unwrap()),
        blob: Some(blob(1)),
        size: Some(2),
        role: Some(Role::Json),
        typed: None,
        schema: None,
        kind: Kind::Pointer,
        code,
        change: board_model::Change::Committed,
    };
    let entries = [
        pointer("ok", None),
        pointer("mount_missing", Some(Code::MountRepoMissing)),
        pointer("shadowed", Some(Code::PathShadowed)),
        pointer("case_collision", Some(Code::PathCaseCollision)),
        pointer("malformed", Some(Code::PathMalformed)),
        pointer("unreadable", Some(Code::RepoUnreadable)),
        pointer("submodule", Some(Code::RepoSubmodule)),
        pointer("symlink_outside", Some(Code::SymlinkOutside)),
        pointer("symlink_loop", Some(Code::SymlinkLoop)),
        pointer("symlink_dangling", Some(Code::SymlinkDangling)),
    ];
    writer
        .put_decision(
            &slot,
            Place::WorkingTree,
            entries.iter().map(|entry| (entry, None)),
        )
        .unwrap();
    let paths: Vec<String> = writer
        .slot_pointers(&slot)
        .unwrap()
        .into_iter()
        .map(|h| h.path)
        .collect();
    assert_eq!(paths, ["mount_missing", "ok"]);
}
