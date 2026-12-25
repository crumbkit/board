//! The effects of a `call <plugin>.<capability>` row (docs/plugins.md,
//! Calling a capability): MCP's hints, and where the plugin runs.

use board_ops::BuiltIn;
use board_plugin::Capability;
use crumbkit::help::Effects;

/// Where a capability's plugin runs: inside Board, or as the program an
/// installed plugin's manifest names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Runs {
    BuiltIn,
    Program,
}

impl Runs {
    /// Where the plugin `name` runs: inside Board when `built_in` holds a
    /// plugin of that name, which shadows an installed one, and otherwise as
    /// a program.
    pub(super) fn of(name: &str, built_in: &[String]) -> Self {
        if built_in.iter().any(|built| built == name) {
            Self::BuiltIn
        } else {
            Self::Program
        }
    }
}

/// The name of each plugin in `built_in`.
pub(super) fn names(built_in: BuiltIn) -> Vec<String> {
    (built_in.0.iter())
        .map(|plugin| plugin.manifest().name.to_string())
        .collect()
}

/// The effects of `offered`, from MCP's hints with MCP's defaults: a
/// capability that declares none is destructive and open-world, as the
/// `call` leaf is too. A capability whose plugin `runs` as a program runs a
/// program whatever its manifest says, so it is never read-only: with
/// `readOnlyHint` it is additive.
pub(super) fn effects(offered: &Capability, runs: Runs) -> Effects {
    let hints = offered.annotations.clone().unwrap_or_default();
    let program = runs == Runs::Program;
    let effects = match (hints.read_only_hint, hints.destructive_hint) {
        (Some(true), _) if !program => Effects::read_only(),
        (Some(true), _) | (_, Some(false)) => Effects::additive(),
        _ => Effects::destructive(),
    };
    let effects = match hints.idempotent_hint {
        Some(true) => effects.idempotent(),
        _ => effects,
    };
    let effects = match hints.open_world_hint {
        Some(false) => effects,
        _ => effects.open_world(),
    };
    if program {
        effects.runs_program()
    } else {
        effects
    }
}
