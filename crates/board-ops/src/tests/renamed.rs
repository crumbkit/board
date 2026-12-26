//! A built-in plugin enabled by its name or by a former one
//! (docs/plugins/calling/commands.md, Renamed plugins).

use board_model::{CapabilityName, RecordType};
use board_plugin::Manifest;
use board_scenario::{Item, Scenario};
use serde_json::Value;

use super::{MANIFEST, board, open};
use crate::host::{Host, Plugin, PluginError};

/// A built-in plugin `rules`, formerly `controls`, shipping
/// `rules/rule/v1`, and `controls/control/v1` which it replaces.
struct Retyped;

const OLD: &str = "controls/control/v1";
const NEW: &str = "rules/rule/v1";

impl Plugin for Retyped {
    fn manifest(&self) -> Manifest {
        let mut manifest: Value = serde_json::from_str(MANIFEST).unwrap();
        manifest["name"] = "rules".into();
        manifest["former_names"] = serde_json::json!(["controls"]);
        manifest["types"] = serde_json::json!([NEW, OLD]);
        manifest.as_object_mut().unwrap().remove("run");
        Manifest::built_in(manifest, board_validate::Schema::compile).unwrap()
    }

    fn schemas(&self) -> Vec<(RecordType, Value)> {
        [NEW, OLD]
            .map(|name| (name.parse().unwrap(), serde_json::json!({"type": "object"})))
            .into()
    }

    fn call(&self, _: &dyn Host, _: &CapabilityName, _: Value) -> Result<Value, PluginError> {
        Ok(Value::Null)
    }
}

static RETYPED: [&dyn Plugin; 1] = [&Retyped];

#[test]
fn a_former_name_enables_the_renamed_plugin_under_that_name_with_every_schema_it_ships() {
    let scenario = board();
    scenario.identified();
    let mut board = open(&scenario);
    board.build_in(&RETYPED);
    let former = "controls".parse().unwrap();
    let report = board.plugin_enable(None, None, &former, &[]).unwrap();
    assert_eq!(report.name, former);
    let config = std::fs::read_to_string(scenario.workdir().join(".board/board.json")).unwrap();
    let config: Value = serde_json::from_str(&config).unwrap();
    assert_eq!(config["plugins"], serde_json::json!(["controls"]));
    for name in [NEW, OLD] {
        let schema = scenario
            .workdir()
            .join(format!(".board/types/{name}.schema.json"));
        assert!(schema.exists(), "{name}");
    }
}

/// A board whose `.board/board.json` lists `plugins`, which commits.
fn listing(plugins: &[&str]) -> Scenario {
    let scenario = board();
    scenario.identified();
    let config = serde_json::json!({"$type": "board/config/v1", "plugins": plugins});
    scenario.write(".board/board.json", Item::File(&config.to_string()));
    scenario
}

/// Enables the plugin `given` in `scenario`, with `Retyped` built in.
fn enable(scenario: &Scenario, given: &str) -> crate::EnableReport {
    let mut board = open(scenario);
    board.build_in(&RETYPED);
    board
        .plugin_enable(None, None, &given.parse().unwrap(), &[])
        .unwrap()
}

/// The `plugins` that `.board/board.json` lists.
fn plugins(scenario: &Scenario) -> Value {
    let config = std::fs::read_to_string(scenario.workdir().join(".board/board.json")).unwrap();
    serde_json::from_str::<Value>(&config).unwrap()["plugins"].clone()
}

#[test]
fn enabling_a_renamed_plugin_by_its_name_writes_that_name_in_place_of_the_former_one_listed() {
    let scenario = listing(&["controls"]);
    enable(&scenario, "rules");
    assert_eq!(plugins(&scenario), serde_json::json!(["rules"]));
    let (_, subject) = scenario.history().remove(0);
    assert_eq!(subject, "Enable the rules plugin");
}

#[test]
fn enabling_a_renamed_plugin_by_its_former_name_keeps_the_former_name_listed() {
    let scenario = listing(&["controls"]);
    enable(&scenario, "controls");
    assert_eq!(plugins(&scenario), serde_json::json!(["controls"]));
}

#[test]
fn enabling_a_renamed_plugin_by_its_former_name_where_its_name_is_listed_writes_no_board_json() {
    let scenario = listing(&["rules"]);
    let before = std::fs::read(scenario.workdir().join(".board/board.json")).unwrap();
    let report = enable(&scenario, "controls");
    let config = std::fs::read(scenario.workdir().join(".board/board.json")).unwrap();
    assert_eq!(config, before);
    assert!(
        !(report.put.writes.iter()).any(|write| write.display.to_string().contains(".board/board")),
        "{report:?}"
    );
}

#[test]
fn the_name_written_in_place_of_a_former_name_keeps_that_entrys_position() {
    let scenario = listing(&["tasks", "controls", "evals"]);
    enable(&scenario, "rules");
    assert_eq!(
        plugins(&scenario),
        serde_json::json!(["tasks", "rules", "evals"])
    );
}

#[test]
fn a_second_enable_by_the_name_written_in_place_of_a_former_name_writes_nothing() {
    let scenario = listing(&["controls"]);
    enable(&scenario, "rules");
    let commits = scenario.history().len();
    let again = enable(&scenario, "rules");
    assert!(again.put.writes.is_empty(), "{again:?}");
    assert_eq!(scenario.history().len(), commits);
    assert_eq!(plugins(&scenario), serde_json::json!(["rules"]));
}
