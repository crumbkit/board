//! A plugin's record reads by its Rust type with one role, the paths and
//! writable types a plugin's code gets, and the records `board.records`
//! selects.

use serde_json::{Value, json};

use super::load::Origin;
use super::*;

fn capability() -> Value {
    json!({
        "name": "sweep",
        "description": "Sweep the board.",
        "input": {"type": "object"},
        "output": {"type": "object"},
        "read_only": true,
    })
}

#[test]
fn a_record_customises_a_plugin_or_offers_capabilities_and_one_doing_both_or_neither_is_refused() {
    let customising = json!({
        "$type": "board/plugin/v1",
        "summary": "Tasks, customised",
        "customises": "tasks",
        "writes": ["tasks/task/v3"],
    });
    assert!(PluginRecord::read(&customising).is_ok());
    let offering = json!({
        "$type": "board/plugin/v1",
        "summary": "A sweep",
        "capabilities": [capability()],
    });
    assert!(PluginRecord::read(&offering).is_ok());
    let mut both = offering.clone();
    both["customises"] = json!("tasks");
    assert!(PluginRecord::read(&both).unwrap_err().contains("both"));
    let neither = json!({"$type": "board/plugin/v1", "summary": "Nothing"});
    assert!(
        PluginRecord::read(&neither)
            .unwrap_err()
            .contains("neither")
    );
    let mut unknown = customising.clone();
    unknown["colour"] = json!("red");
    assert!(PluginRecord::read(&unknown).unwrap_err().contains("colour"));
    let mut other = customising;
    other["$type"] = json!("board/plugin/v2");
    assert!(PluginRecord::read(&other).is_err());
}

static SWEEP: Shipped = Shipped {
    plugin: "sweep",
    source: "def sweep(input):\n    return {}\n",
    modules: &[],
    summary: "Sweep, as shipped",
    capabilities: &["sweep"],
    types: &["sweep/note/v1"],
    programs: &["git_log"],
};

#[test]
fn shipped_code_writes_its_plugins_own_types_and_a_board_plugin_only_the_types_it_declares() {
    let shipped = shipped_code(&SWEEP);
    assert_eq!(shipped.origin, Origin::Shipped);
    assert_eq!(shipped.programs, ["git_log"]);
    assert_eq!(writes(&shipped, &[&SWEEP]), ["sweep/note/v1"]);
    let mut own = shipped.clone();
    own.origin = Origin::Board;
    own.record.customises = None;
    own.record.writes = vec!["tasks/task/v3".to_owned()];
    assert_eq!(writes(&own, &[&SWEEP]), ["tasks/task/v3"]);
}

/// A board's copy writes only the types of the plugin it customises: the
/// `writes` of its own record, which anyone who can write the board may
/// fill, add nothing.
#[test]
fn a_copy_writes_only_the_types_of_the_plugin_it_customises_whatever_its_record_declares() {
    let mut copy = shipped_code(&SWEEP);
    copy.origin = Origin::Board;
    copy.record.writes = vec!["tasks/task/v3".to_owned()];
    assert_eq!(writes(&copy, &[&SWEEP]), ["sweep/note/v1"]);
    copy.record.customises = Some("absent".to_owned());
    assert_eq!(writes(&copy, &[&SWEEP]), Vec::<String>::new());
}

#[test]
fn records_select_by_type_folder_and_glob_with_each_value_quoted() {
    assert_eq!(
        served::records_sql(Some("a/b/v1"), Some("/x/"), Some("/x/*'y"), None),
        "SELECT logical, type, source, code, body, blob, path FROM records WHERE logical IS NOT NULL \
         AND type = 'a/b/v1' AND likelihood(logical GLOB '/x/*', 0.0001) \
         AND logical GLOB '/x/*''y' ORDER BY logical"
    );
    assert_eq!(
        served::records_sql(None, None, None, None),
        "SELECT logical, type, source, code, body, blob, path FROM records \
         WHERE logical IS NOT NULL ORDER BY logical"
    );
}

/// `/`, `/repos` and one whole mount hold many rows, so the hint that a
/// folder holds few would mislead SQLite there; a folder inside a mount
/// keeps it.
#[test]
fn records_under_the_root_repos_or_one_whole_mount_carry_no_hint_and_a_folder_inside_a_mount_does()
{
    for under in ["/", "/repos", "/repos/", "/repos/x", "/repos/x/"] {
        let sql = served::records_sql(Some("a/b/v1"), Some(under), None, None);
        assert!(!sql.contains("likelihood"), "{under}: {sql}");
        let folder = under.trim_end_matches('/');
        assert!(
            sql.contains(&format!(" AND logical GLOB '{folder}/*' ")),
            "{under}: {sql}"
        );
    }
    for under in ["/repos/x/tasks", "/tasks", "/reposx"] {
        let sql = served::records_sql(Some("a/b/v1"), Some(under), None, None);
        assert!(
            sql.contains(&format!(
                " AND likelihood(logical GLOB '{under}/*', 0.0001) "
            )),
            "{under}: {sql}"
        );
    }
}

#[test]
fn records_select_exactly_the_paths_given_each_quoted_and_nothing_for_no_paths() {
    let paths = ["/a".to_owned(), "/b'c".to_owned()];
    assert_eq!(
        served::records_sql(Some("a/b/v1"), None, None, Some(&paths)),
        "SELECT logical, type, source, code, body, blob, path FROM records WHERE logical IS NOT NULL \
         AND type = 'a/b/v1' AND logical IN ('/a', '/b''c') ORDER BY logical"
    );
    assert!(
        served::records_sql(None, None, None, Some(&[]))
            .ends_with(" AND logical IN () ORDER BY logical")
    );
}

#[test]
fn records_select_the_mounts_and_links_for_the_mount_type_alone() {
    assert_eq!(
        served::records_sql(Some("board/mount/v1"), Some("/repos"), None, None),
        "SELECT logical, type, source, code, \
         CASE WHEN (source, path) IN (SELECT source, path FROM mounts) THEN NULL ELSE '{}' END, \
         blob, path FROM entries WHERE kind = 'pointer' AND logical IS NOT NULL \
         AND logical GLOB '/repos/*' ORDER BY logical"
    );
    assert!(!served::records_sql(Some("board/repo/v1"), None, None, None).contains("mounts"));
}

#[test]
fn a_records_row_names_the_mount_of_its_board_and_a_row_reached_another_way_names_none() {
    let row = |logical: &str, path: &str| {
        served::row(&[
            json!(logical),
            json!("a/b/v1"),
            json!("worktree"),
            Value::Null,
            Value::Null,
            json!("0a"),
            json!(path),
        ])["board"]
            .clone()
    };
    assert_eq!(row("/tasks/a.md", "tasks/a.md"), json!("/"));
    assert_eq!(
        row("/repos/notes/tasks/a.md", "tasks/a.md"),
        json!("/repos/notes")
    );
    assert_eq!(
        row("/repos/notes/plans/d", "plans/d.json"),
        json!("/repos/notes")
    );
    assert_eq!(row("/crew/d", "projects/team/d.json"), Value::Null);
}

#[test]
fn entries_sql_quotes_filters_and_restricts_non_recursive_root_files() {
    let root = served::entries_sql(&served::EntriesQuery {
        under: Some("/"),
        glob: None,
        recursive: false,
        text: false,
    });
    assert!(root.contains("WITH RECURSIVE _rk(k)"), "{root}");
    assert!(root.contains("source = 'worktree'"), "{root}");
    assert!(root.contains("instr(_skip.p, '/') = 0"), "{root}");
    assert!(root.contains("ORDER BY e.logical"), "{root}");
    assert_eq!(
        served::entries_sql(&served::EntriesQuery {
            under: None,
            glob: Some("/projects/o'neil/*"),
            recursive: true,
            text: true,
        }),
        "SELECT e.logical, e.path, e.size, t.body FROM entries e \
         LEFT JOIN texts t ON t.blob = e.blob WHERE e.logical IS NOT NULL \
         AND e.logical GLOB '/projects/o''neil/*' ORDER BY e.logical"
    );
    assert_eq!(
        served::entries_sql(&served::EntriesQuery {
            under: Some("/docs/"),
            glob: None,
            recursive: false,
            text: false,
        }),
        "SELECT e.logical, e.path, e.size FROM entries e WHERE e.logical IS NOT NULL \
         AND likelihood(e.logical GLOB '/docs/*', 0.0001) AND e.logical NOT GLOB '/docs/*/*' \
         ORDER BY e.logical"
    );
}

#[test]
fn records_sql_scoped_projects_fields_and_suppresses_source_drive_when_typed() {
    let types = [
        "plans/question/v1".to_owned(),
        "plans/question/v2".to_owned(),
    ];
    let fields = ["status".to_owned(), "a\"b".to_owned(), "trail\\".to_owned()];
    let sql = served::records_sql_scoped(&served::RecordsQuery {
        record_type: None,
        record_types: Some(&types),
        under: None,
        glob: None,
        paths: None,
        repo: Some("worktree"),
        fields: Some(&fields),
    });
    assert!(
        sql.contains("json_object('status', json(body -> '$.\"status\"'), 'a\"b', json(body -> '$.\"a\\\"b\"'), 'trail\\', json(body -> '$.\"trail\\\\\"'))"),
        "{sql}"
    );
    assert!(
        sql.contains(
            "CASE WHEN json_type(body, '$.\"status\"') IS NULL THEN '$.\"status\"' ELSE '$[0]' END"
        ),
        "{sql}"
    );
    assert!(
        sql.contains("AND type IN ('plans/question/v1', 'plans/question/v2')"),
        "{sql}"
    );
    assert!(sql.contains("AND +source = 'worktree'"), "{sql}");
}

#[test]
fn served_row_preserves_arbitrary_precision_sentinel_key_as_object() {
    let row = vec![
        json!("/a"),
        json!("test/v1"),
        json!("worktree"),
        Value::Null,
        json!(r#"{"$serde_json::private::Number":"1"}"#),
        json!("0000"),
        json!("a.json"),
    ];
    let parsed = served::row(&row);
    assert!(parsed["body"].is_object(), "got: {}", parsed["body"]);
    assert_eq!(parsed["body"]["$serde_json::private::Number"], json!("1"));

    let non_numeric = vec![
        json!("/b"),
        json!("test/v1"),
        json!("worktree"),
        Value::Null,
        json!(r#"{"$serde_json::private::Number":"hello"}"#),
        json!("0000"),
        json!("b.json"),
    ];
    let parsed = served::row(&non_numeric);
    assert!(parsed["body"].is_object(), "got: {}", parsed["body"]);
    assert_eq!(
        parsed["body"]["$serde_json::private::Number"],
        json!("hello")
    );
}
