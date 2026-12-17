//! The findings a plugin's check last returned, kept under its version and
//! a digest of what it reads, and the entries that digest covers.

use super::*;

/// A view of an index under `cache` whose one entry, `tasks/a`, holds a
/// `test/task/v1` record.
fn typed(cache: &Path) -> View {
    let writer = Index::open(Some(cache), Path::new(ROOT))
        .unwrap()
        .write()
        .unwrap();
    writer
        .put_blob(blob(1), &Reading::untyped(Role::Json), &record())
        .unwrap();
    let entry = Resolved {
        source: Source::WorkingTree,
        path: "tasks/a".to_owned(),
        logical: Some("/tasks/a".parse().unwrap()),
        blob: Some(blob(1)),
        size: Some(2),
        role: Some(Role::Json),
        typed: None,
        schema: None,
        kind: Kind::Record,
        code: None,
        change: board_model::Change::Committed,
    };
    writer.decide(vec![entry]).unwrap().view().unwrap()
}

#[test]
fn kept_findings_come_back_only_for_the_same_version_and_digest() {
    let cache = tempfile::tempdir().unwrap();
    let view = typed(cache.path());
    assert_eq!(view.kept_findings("loops", "0.1.0", "d1").unwrap(), None);
    view.keep_findings("loops", "0.1.0", "d1", "[1]").unwrap();
    assert_eq!(
        view.kept_findings("loops", "0.1.0", "d1")
            .unwrap()
            .as_deref(),
        Some("[1]")
    );
    assert_eq!(view.kept_findings("loops", "0.1.0", "d2").unwrap(), None);
    assert_eq!(view.kept_findings("loops", "0.2.0", "d1").unwrap(), None);
    assert_eq!(view.kept_findings("lint", "0.1.0", "d1").unwrap(), None);
    view.keep_findings("loops", "0.1.0", "d2", "[2]").unwrap();
    assert_eq!(view.kept_findings("loops", "0.1.0", "d1").unwrap(), None);
    drop(view);
    let reopened = typed(cache.path());
    assert_eq!(
        (reopened.kept_findings("loops", "0.1.0", "d2").unwrap()).as_deref(),
        Some("[2]")
    );
}

#[test]
fn typed_entries_lists_each_entry_of_a_named_type_with_its_blob() {
    let cache = tempfile::tempdir().unwrap();
    let view = typed(cache.path());
    let found = view.typed_entries(&["test/task/v1"]).unwrap();
    assert_eq!(
        found,
        [(
            "worktree".to_owned(),
            "tasks/a".to_owned(),
            Some(blob(1).to_string())
        )]
    );
    let none: Vec<(String, String, Option<String>)> = Vec::new();
    assert_eq!(view.typed_entries(&["test/other/v1"]).unwrap(), none);
}

#[test]
fn a_query_cannot_read_the_kept_findings_and_can_read_the_entries() {
    let cache = tempfile::tempdir().unwrap();
    let view = typed(cache.path());
    view.keep_findings("loops", "0.1.0", "d1", "[1]").unwrap();
    for sql in [
        "SELECT * FROM plugin_findings",
        "SELECT findings FROM main.plugin_findings",
    ] {
        let refused = view.query(sql, 10, None, LIMIT).unwrap_err();
        assert_eq!(refused.code(), Code::QueryInvalid, "{sql}");
    }
    let admitted = view.query("SELECT count(*) FROM entries", 10, None, LIMIT);
    assert_eq!(admitted.unwrap().rows, [vec![serde_json::json!(1)]]);
}
