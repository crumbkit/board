//! A plugin's record reads by its Rust type with one role, the paths and
//! writable types a plugin's code gets, and the records `board.records`
//! selects.

use board_model::{Code, Fields, Lined, Refusal};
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

#[test]
fn a_plugins_record_and_source_sit_side_by_side_under_its_folder() {
    assert_eq!(record_path("sweep"), "/plugins/sweep/plugin");
    assert_eq!(source_path("sweep"), "/plugins/sweep/main.star");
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
fn a_stale_refusal_of_a_calls_writes_says_to_run_the_command_again_and_another_refusal_keeps_its_hint()
 {
    let stale = run::writes_refused(Refusal::new(
        Code::PutStale,
        "the record changed".to_owned(),
        &Fields::default(),
    ));
    let hint = stale.hint.unwrap();
    assert!(hint.contains("run the same command again"), "{hint}");
    let invalid = Refusal::new(
        Code::PutInvalid,
        "the record is invalid".to_owned(),
        &Fields::default(),
    );
    let kept = invalid.hint.clone();
    assert_eq!(run::writes_refused(invalid).hint, kept);
}

/// Board refuses a batch as invalid when a check of `board.absent` finds a
/// file, and gives the line the stale code.
#[test]
fn a_batch_whose_every_line_is_stale_says_to_run_the_command_again_and_one_with_another_fault_does_not()
 {
    let batch = |codes: &[Code]| {
        let refusals = (codes.iter().enumerate())
            .map(|(line, code)| Lined::new(line, *code, "refused", Fields::default()))
            .collect();
        let code = Code::PutInvalid;
        run::writes_refused(crate::PutError::Batch { code, refusals }.refusal()).hint
    };
    let again =
        |hint: Option<String>| hint.is_some_and(|hint| hint.contains("run the same command"));
    assert!(again(batch(&[Code::PutStale, Code::PutStale])));
    assert!(!again(batch(&[Code::PutStale, Code::RecordInvalid])));
    assert!(!again(batch(&[])));
}
