//! The effects of a `call <plugin>.<capability>` row (docs/plugins.md,
//! Calling a capability): MCP's hints.

use board_plugin::Capability;
use crumbkit::help::Effects;

/// The effects of `offered`, from MCP's hints with MCP's defaults: a
/// capability that declares none is destructive and open-world, as the
/// `call` leaf is too.
pub(super) fn effects(offered: &Capability) -> Effects {
    let hints = offered.annotations.clone().unwrap_or_default();
    let effects = match (hints.read_only_hint, hints.destructive_hint) {
        (Some(true), _) => Effects::read_only(),
        (_, Some(false)) => Effects::additive(),
        _ => Effects::destructive(),
    };
    let effects = match hints.idempotent_hint {
        Some(true) => effects.idempotent(),
        _ => effects,
    };
    match hints.open_world_hint {
        Some(false) => effects,
        _ => effects.open_world(),
    }
}
