//! A plan's typed answers to the questions that decide which gate checks
//! apply: whether the change has a UI, whether it stores data, whether
//! anything in it changes state, and whether it changes a gate. The prose
//! sections hold the reason.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Whether the change has a UI: `none`, or `mockups` the owner agrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Ux {
    None,
    Mockups,
}

/// Whether the change stores data: `none`, or `stored`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Data {
    None,
    Stored,
}

/// Whether anything the change makes changes state: `none`, or a lifecycle
/// `record` that says how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Lifecycle {
    None,
    Record,
}

/// Whether the change changes a gate: `none`, `tightens`, or `loosens`,
/// which turns a refusal into a warning, lets an approval or a review
/// survive more commits, skips a check, or widens what a rule exempts. A
/// plan that gives no answer changes none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum Gates {
    None,
    Tightens,
    Loosens,
}

/// The answers a plan gives, and the answers a check's `when` names; each
/// is left out when not given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Answers {
    /// Whether the change has a UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ux: Option<Ux>,
    /// Whether the change stores data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) data: Option<Data>,
    /// Whether anything the change makes changes state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lifecycle: Option<Lifecycle>,
    /// Whether the change changes a gate, and which way; a plan that gives
    /// no answer changes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) gates: Option<Gates>,
}

impl Answers {
    /// Each field, the words it takes, and whether the answer given is
    /// `none`.
    fn fields(self) -> [(&'static str, &'static str, Option<bool>); 3] {
        [
            ("ux", "none or mockups", self.ux.map(|ux| ux == Ux::None)),
            (
                "data",
                "none or stored",
                self.data.map(|data| data == Data::None),
            ),
            (
                "lifecycle",
                "none or record",
                (self.lifecycle).map(|lifecycle| lifecycle == Lifecycle::None),
            ),
        ]
    }

    /// The `gates` answer: the one given, or none when it is left out.
    fn gates_or_none(self) -> Gates {
        self.gates.unwrap_or(Gates::None)
    }

    /// The fields `wanted` names that these answers leave out, each with
    /// the words it takes, such as `ux (none or mockups)`. `gates` is
    /// never left out, because leaving it out answers none.
    pub(crate) fn left_out(self, wanted: Self) -> Vec<String> {
        (self.fields().into_iter().zip(wanted.fields()))
            .filter(|((_, _, given), (_, _, wanted))| wanted.is_some() && given.is_none())
            .map(|((field, words, _), _)| format!("{field} ({words})"))
            .collect()
    }

    /// Whether no answer a plan gives here differs from the one `wanted`
    /// names; an answer the plan leaves out meets it, except `gates`, which
    /// left out answers none.
    pub(crate) fn meet(self, wanted: Self) -> bool {
        (self.fields().into_iter().zip(wanted.fields()))
            .all(|((_, _, given), (_, _, wanted))| given.and(wanted).is_none() || given == wanted)
            && wanted
                .gates
                .is_none_or(|gates| self.gates_or_none() == gates)
    }

    /// Whether the plan gives each answer `wanted` names, equal to it; an
    /// answer the plan leaves out does not hold, except `gates`, which left
    /// out answers none.
    pub(crate) fn hold(self, wanted: Self) -> bool {
        (wanted.ux.is_none() || self.ux == wanted.ux)
            && (wanted.data.is_none() || self.data == wanted.data)
            && (wanted.lifecycle.is_none() || self.lifecycle == wanted.lifecycle)
            && wanted
                .gates
                .is_none_or(|gates| self.gates_or_none() == gates)
    }
}

#[cfg(test)]
mod tests;
