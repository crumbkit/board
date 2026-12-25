//! The effects of a `call <plugin>.<capability>` row (docs/plugins.md,
//! Calling a capability): MCP's hints, and whether the plugin runs as a
//! program.

use board_plugin::Capability;
use crumbkit::help::Effects;

/// The effects of `offered`, from MCP's hints with MCP's defaults: a
/// capability that declares none is destructive and open-world, as the
/// `call` leaf is too. A capability whose plugin runs as a `program` runs a
/// program whatever its manifest says, so it is never read-only: with
/// `readOnlyHint` it is additive.
pub(super) fn effects(offered: &Capability, program: bool) -> Effects {
    let hints = offered.annotations.clone().unwrap_or_default();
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
