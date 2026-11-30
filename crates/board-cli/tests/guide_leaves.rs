//! The guide leaves a plugin's own skill ships, which build.rs chooses and
//! this test includes, so that the test runs the code the build runs
//! (docs/plugins/lifecycle/skills.md).
#![cfg(test)]

#[path = "../build/guide.rs"]
mod guide;

use board_scenario::{Item, Scenario};

/// The leaves `guide::leaves` finds under `guide/` in `plugin`, by their
/// path within the plugin.
fn leaves(plugin: &Scenario) -> Vec<String> {
    let root = plugin.workdir();
    guide::leaves(&root.join("guide"))
        .iter()
        .map(|leaf| {
            leaf.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn a_markdown_leaf_at_any_depth_under_guide_is_shipped_in_sorted_order() {
    let plugin = Scenario::new();
    plugin
        .write("guide/plan.md", Item::File("plan"))
        .write("guide/deeper/land.md", Item::File("land"))
        .write("guide/build.md", Item::File("build"));
    assert_eq!(
        leaves(&plugin),
        ["guide/build.md", "guide/deeper/land.md", "guide/plan.md"]
    );
}

#[test]
fn a_hidden_file_a_file_that_is_not_markdown_and_a_symlink_are_not_shipped() {
    let plugin = Scenario::new();
    plugin
        .write("guide/plan.md", Item::File("plan"))
        .write("guide/.DS_Store", Item::File("finder"))
        .write("guide/.hidden.md", Item::File("hidden"))
        .write("guide/.drafts/old.md", Item::File("draft"))
        .write("guide/notes.txt", Item::File("notes"))
        .write("outside.md", Item::File("outside"))
        .write("outside/far.md", Item::File("far"));
    let root = plugin.workdir();
    std::os::unix::fs::symlink(root.join("outside.md"), root.join("guide/linked.md")).unwrap();
    std::os::unix::fs::symlink(root.join("outside"), root.join("guide/linked")).unwrap();
    assert_eq!(leaves(&plugin), ["guide/plan.md"]);
}

#[test]
fn a_plugin_with_no_guide_folder_ships_no_leaves() {
    let plugin = Scenario::new();
    plugin.write("SKILL.md", Item::File("skill"));
    assert_eq!(leaves(&plugin), Vec::<String>::new());
}
