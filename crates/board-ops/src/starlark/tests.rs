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

#[test]
fn records_select_by_type_folder_and_glob_with_each_value_quoted() {
    assert_eq!(
        served::records_sql(Some("a/b/v1"), Some("/x/"), Some("/x/*'y")),
        "SELECT logical, type, source, code, body, blob FROM records WHERE logical IS NOT NULL \
         AND type = 'a/b/v1' AND logical GLOB '/x/*' AND logical GLOB '/x/*''y' ORDER BY logical"
    );
    assert_eq!(
        served::records_sql(None, None, None),
        "SELECT logical, type, source, code, body, blob FROM records WHERE logical IS NOT NULL \
         ORDER BY logical"
    );
}
