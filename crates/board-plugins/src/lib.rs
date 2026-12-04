//! The plugins built into the `board` binary, each behind a Cargo feature
//! of its name (docs/plugins/built-in.md).

use board_ops::BuiltIn;

/// Every plugin this build of Board has built in.
pub const BUILT_IN: BuiltIn = BuiltIn(&[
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
    #[cfg(feature = "foreign")]
    &board_plugin_foreign::Foreign,
    #[cfg(feature = "github")]
    &board_plugin_github::Github,
    #[cfg(feature = "handoff")]
    &board_plugin_handoff::Handoff,
    #[cfg(feature = "jira")]
    &board_plugin_jira::Jira,
    #[cfg(feature = "map")]
    &board_plugin_map::MapPlugin,
    #[cfg(feature = "notes")]
    &board_plugin_notes::Notes,
    #[cfg(feature = "orders")]
    &board_plugin_orders::Orders,
    #[cfg(feature = "params")]
    &board_plugin_params::Params,
    #[cfg(feature = "places")]
    &board_plugin_places::Places,
    #[cfg(feature = "plans")]
    &board_plugin_plans::Plans,
    #[cfg(feature = "preferences")]
    &board_plugin_preferences::Preferences,
    #[cfg(feature = "priorities")]
    &board_plugin_priorities::Priorities,
    #[cfg(feature = "projects")]
    &board_plugin_projects::Projects,
    #[cfg(feature = "prompts")]
    &board_plugin_prompts::Prompts,
    #[cfg(feature = "requests")]
    &board_plugin_requests::Requests,
    #[cfg(feature = "review")]
    &board_plugin_review::Review,
    #[cfg(feature = "rules")]
    &board_plugin_rules::Rules,
    #[cfg(feature = "runs")]
    &board_plugin_runs::Runs,
    #[cfg(feature = "schedules")]
    &board_plugin_schedules::Schedules,
    #[cfg(feature = "service-map")]
    &board_plugin_service_map::ServiceMap,
    #[cfg(feature = "share")]
    &board_plugin_share::Share,
    #[cfg(feature = "tasks")]
    &board_plugin_tasks::Tasks,
    #[cfg(feature = "topics")]
    &board_plugin_topics::Topics,
    #[cfg(feature = "workflow")]
    &board_plugin_workflow::Workflow,
]);
