//! The plugins built into the `board` binary, each behind a Cargo feature
//! of its name (docs/plugins/built-in.md): a crate written in Rust, or a
//! shipped folder `plugins/<name>/`, which build.rs embeds
//! (docs/plugins/starlark.md, Shipped folders).

use board_ops::BuiltIn;

/// `BUILT_IN` with the plugins written in Rust, then each shipped folder
/// the build script passes in.
macro_rules! built_in {
    ($($folder:expr),* $(,)?) => {
        BuiltIn(&[
            #[cfg(feature = "artifacts")]
            &board_plugin_artifacts::Artifacts,
            #[cfg(feature = "autosync")]
            &board_plugin_autosync::Autosync,
            #[cfg(feature = "handoff")]
            &board_plugin_handoff::Handoff,
            #[cfg(feature = "plans")]
            &board_plugin_plans::Plans,
            #[cfg(feature = "runs")]
            &board_plugin_runs::Runs,
            #[cfg(feature = "tasks")]
            &board_plugin_tasks::Tasks,
            $($folder,)*
        ])
    };
}

/// Every plugin this build of Board has built in.
pub const BUILT_IN: BuiltIn = include!(concat!(env!("OUT_DIR"), "/folders.rs"));
