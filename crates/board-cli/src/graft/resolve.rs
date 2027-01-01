//! Resolving plugin manifests for command grafting across board-local,
//! user-global, mounted plugin packs, and built-in layers.

use std::ffi::OsString;
use std::path::PathBuf;

use board_ops::Board;
use board_plugin::Target;

use super::{Grafted, graft_target};
use crate::config::Context;

/// Resolves the user-global plugins directory from `context` without touching
/// `config.rs`.
pub(crate) fn user_plugins(context: &Context) -> Option<PathBuf> {
    board_ops::user_plugins_dir(&context.environment, context.home.as_deref())
}

/// The `<plugin>.<capability>` that `arguments` name after `call`, resolved
/// across board-local, user-global, mounted plugin packs, and built-in layers.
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
    let user_dir = user_plugins(context);
    let manifest = match open_board(arguments, context) {
        Some(mut board) => {
            board.build_in(context.built_in.0);
            board.with_user_plugins(user_dir);
            board.resolve_manifest(&plugin)
        }
        None => board_ops::resolve_manifest(None, user_dir.as_deref(), context.built_in, &plugin),
    };
    Some(graft_target(name, manifest.as_ref(), &capability, short))
}

/// Opens the board named by `arguments` (`-C` / `--personal` / `--through` /
/// mounted-repo discovery), if any.
fn open_board(arguments: &[OsString], context: &Context) -> Option<Board> {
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
    context
        .open_through(&start, board_ops::MountsAt::Pins, through.as_deref())
        .ok()
        .map(|(board, _)| board)
}
