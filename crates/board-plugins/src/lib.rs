//! The plugins built into the `board` binary, each behind a Cargo feature
//! of its name (docs/plugins/built-in.md): a shipped folder
//! `plugins/<name>/`, which build.rs embeds (docs/plugins/starlark.md,
//! Shipped folders).

use board_ops::BuiltIn;

/// `BUILT_IN` with each shipped folder the build script passes in.
macro_rules! built_in {
    ($($folder:expr),* $(,)?) => {
        BuiltIn(&[$($folder,)*])
    };
}

/// Every plugin this build of Board has built in.
pub const BUILT_IN: BuiltIn = include!(concat!(env!("OUT_DIR"), "/folders.rs"));
