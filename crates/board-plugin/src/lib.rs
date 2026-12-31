//! Plugins: manifests, capability selection, child processes and shared shape
//! validators (docs/plugins.md).

mod call;
pub mod child;
mod choose;
mod former;
mod manifest;
mod process;
pub mod shape;

pub use crate::call::{
    BadOutput, CHECK_VARIABLE, CallError, CallReport, Environment, Inherited, MAX_DEPTH,
    PLUGIN_VARIABLE, PluginFailure, Target, TargetError, input, output, passed, passed_as,
};
pub use crate::choose::{Chosen, Installed, built_in, choose};
pub use crate::manifest::{
    Alias, AliasError, Annotations, Capability, Check, Declaration, Filled, InputError, Kind,
    MANIFEST_FILE, MANIFEST_TYPE, Manifest, ManifestError, MetaFilter, MetaFilterError,
    ProgramName, Programs, Runs, Side, VariableName, VariableNameError, Version, VersionError,
    WRITES,
};
pub use crate::process::{Limits, Spawned};
#[cfg(unix)]
pub use crate::process::{clean_up_on_signals, start_usage_log};
