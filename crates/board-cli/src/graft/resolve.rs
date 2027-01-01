//! Resolving plugin manifests for command grafting across board-local,
//! user-global, and built-in layers.

use std::ffi::OsString;
use std::path::PathBuf;

use board_plugin::Target;

use super::{Grafted, graft_target};
use crate::config::Context;

/// Resolves the user-global plugins directory from `context` without touching
/// `config.rs`.
pub(crate) fn user_plugins(context: &Context) -> Option<PathBuf> {
    board_ops::user_plugins_dir(&context.environment, context.home.as_deref())
}

/// The `<plugin>.<capability>` that `arguments` name after `call`, resolved
/// across board-local, user-global, and built-in layers.
pub(crate) fn find_in(arguments: &[OsString], context: &Context) -> Option<Grafted> {
    found_in(arguments, context, false)
}

/// [`find_in`] with short help for `-h`.
pub(crate) fn find_short_in(arguments: &[OsString], context: &Context) -> Option<Grafted> {
    found_in(arguments, context, true)
}

fn found_in(arguments: &[OsString], context: &Context, short: bool) -> Option<Grafted> {
    let mut words = arguments.iter().filter_map(|word| word.to_str());
    words.position(|word| word == "call")?;
    let (name, plugin, capability) = words.find_map(|word| match word.parse() {
        Ok(Target::Named { plugin, capability }) => Some((word, plugin, capability)),
        _ => None,
    })?;
    let board_root = board_root(arguments, context);
    let user_dir = user_plugins(context);
    let manifest = board_ops::resolve_manifest(
        board_root.as_deref(),
        user_dir.as_deref(),
        context.built_in,
        &plugin,
    );
    Some(graft_target(name, manifest.as_ref(), &capability, short))
}

/// Resolves the board root for `arguments` (`-C` / `--personal` / `--board` /
/// mounted-repo discovery), if any.
fn board_root(arguments: &[OsString], context: &Context) -> Option<PathBuf> {
    let matches = crate::alias::loose(arguments)?;
    let directories: Vec<OsString> = (matches
        .try_get_many::<OsString>("directories")
        .ok()
        .flatten())
    .map_or_default(|values| values.cloned().collect());
    let base = if matches.get_flag("personal") {
        context.personal().ok()?
    } else {
        context.start.clone()
    };
    let start = crate::run::entered(&base, &directories).ok()?;
    let through = (matches.try_get_one::<OsString>("through").ok().flatten())
        .map(|root| context.start.join(root));
    if through.is_none()
        && let Some(root) = board_tree::discover(&start)
    {
        return Some(root);
    }
    context
        .open_through(&start, board_ops::MountsAt::Pins, through.as_deref())
        .ok()
        .map(|(board, _)| board.repository().path().to_path_buf())
}
