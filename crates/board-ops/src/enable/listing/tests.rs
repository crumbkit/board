use board_model::PluginName;
use board_plugin::Manifest;

use super::listing;

/// The built-in plugin `rules`, formerly `controls` and `checks`.
fn rules() -> Manifest {
    Manifest::built_in(
        serde_json::json!({
            "$type": "board/plugin-manifest/v1",
            "name": "rules",
            "version": "0.1.0",
            "description": "d",
            "former_names": ["controls", "checks"],
            "capabilities": [],
        }),
        board_validate::Schema::compile,
    )
    .unwrap()
}

fn names(names: &[&str]) -> Vec<PluginName> {
    names.iter().map(|name| name.parse().unwrap()).collect()
}

/// The list once `given` enables `rules` on a board listing `listed`.
fn after(given: &str, listed: &[&str]) -> Option<Vec<PluginName>> {
    listing(&rules(), &given.parse().unwrap(), &names(listed))
}

#[test]
fn a_plugin_listed_under_no_name_is_appended_under_the_name_given() {
    assert_eq!(after("rules", &["tasks"]), Some(names(&["tasks", "rules"])));
    assert_eq!(
        after("controls", &["tasks"]),
        Some(names(&["tasks", "controls"]))
    );
}

#[test]
fn the_current_name_replaces_a_former_name_in_place_and_a_former_name_keeps_it() {
    assert_eq!(
        after("rules", &["tasks", "controls", "evals"]),
        Some(names(&["tasks", "rules", "evals"]))
    );
    assert_eq!(after("controls", &["tasks", "controls", "evals"]), None);
}

#[test]
fn the_current_name_replaces_the_first_of_two_former_names_and_drops_the_other() {
    assert_eq!(
        after("rules", &["checks", "tasks", "controls"]),
        Some(names(&["rules", "tasks"]))
    );
}

#[test]
fn a_former_name_on_a_board_listing_two_former_names_keeps_both() {
    assert_eq!(after("checks", &["checks", "tasks", "controls"]), None);
}

#[test]
fn a_board_listing_the_current_name_keeps_its_list_whichever_name_is_given() {
    assert_eq!(after("rules", &["rules", "controls"]), None);
    assert_eq!(after("controls", &["rules"]), None);
}
