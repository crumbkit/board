//! The plugins a board needs because it enables another: a plugin that
//! moved its steps into another plugin leaves a board that enables only the
//! first with a skill that has no steps, so `board upgrade apply` enables the
//! second and `board upgrade check` names that apply.

use std::collections::BTreeSet;

use board_model::PluginName;

use crate::Board;

/// Each pair of a plugin and the plugin a board that enables it also needs.
/// The handoff skill's steps are in the workflow plugin since 0.1.11.
const NEEDS: &[(&str, &str)] = &[("handoff", "workflow")];

impl Board {
    /// Each plugin that a plugin this board enables needs and the board
    /// does not enable.
    pub(super) fn needed(&self) -> BTreeSet<String> {
        let enabled: BTreeSet<&str> = (self.config().plugins.iter())
            .map(PluginName::as_str)
            .collect();
        (NEEDS.iter())
            .filter(|(by, needed)| enabled.contains(by) && !enabled.contains(needed))
            .map(|(_, needed)| (*needed).to_owned())
            .collect()
    }
}

/// Why check names apply for `needed`, the plugins `Board::needed` found,
/// such as "the board enables handoff and not workflow, which handoff needs;
/// apply enables workflow".
pub(super) fn reason(needed: &BTreeSet<String>) -> String {
    let pairs: Vec<String> = (NEEDS.iter())
        .filter(|(_, name)| needed.contains(*name))
        .map(|(by, name)| format!("the board enables {by} and not {name}, which {by} needs"))
        .collect();
    let names: Vec<&str> = needed.iter().map(String::as_str).collect();
    format!(
        "{}; apply enables {}",
        pairs.join(", and "),
        names.join(" and ")
    )
}
