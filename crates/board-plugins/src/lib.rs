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
            #[cfg(feature = "boundary")]
            &board_plugin_boundary::Boundary,
            #[cfg(feature = "changes")]
            &board_plugin_changes::Changes,
            #[cfg(feature = "evals")]
            &board_plugin_evals::Evals,
            #[cfg(feature = "github")]
            &board_plugin_github::Github,
            #[cfg(feature = "handoff")]
            &board_plugin_handoff::Handoff,
            #[cfg(feature = "plans")]
            &board_plugin_plans::Plans,
            #[cfg(feature = "projects")]
            &board_plugin_projects::Projects,
            #[cfg(feature = "prompts")]
            &board_plugin_prompts::Prompts,
            #[cfg(feature = "review")]
            &board_plugin_review::Review,
            #[cfg(feature = "rules")]
            &board_plugin_rules::Rules,
            #[cfg(feature = "runs")]
            &board_plugin_runs::Runs,
            #[cfg(feature = "tasks")]
            &board_plugin_tasks::Tasks,
            #[cfg(feature = "workflow")]
            &board_plugin_workflow::Workflow,
            $($folder,)*
        ])
    };
}

/// Every plugin this build of Board has built in.
pub const BUILT_IN: BuiltIn = include!(concat!(env!("OUT_DIR"), "/folders.rs"));
