//! Plugins: manifests, discovery, child processes and the schema shapes
//! built-in plugins generate (docs/plugins.md).

mod call;
pub mod child;
mod choose;
mod former;
mod installed;
mod manifest;
pub mod mounted;
mod process;
mod protocol;
pub mod shape;

pub use crate::call::{
    CHECK_VARIABLE, CallError, CallReport, Context, Environment, Inherited, MAX_DEPTH,
    PLUGIN_VARIABLE, Target, TargetError, input, invoke, output, passed, passed_as,
};
pub use crate::choose::{Chosen, choose};
pub use crate::installed::{
    DiscoveryError, Installed, MANIFEST_FILE, Origin, built_in, installed, shipped_schema_path,
};
pub use crate::manifest::{
    Alias, AliasError, Annotations, Capability, Check, Declaration, Filled, InputError, Kind,
    MANIFEST_TYPE, Manifest, ManifestError, MetaFilter, MetaFilterError, ProgramName, Programs,
    Runs, Side, VariableName, VariableNameError, Version, VersionError, WRITES,
};
pub use crate::process::{Limits, Spawned};
#[cfg(unix)]
pub use crate::process::{clean_up_on_signals, start_usage_log};
pub use crate::protocol::{BadOutput, CALL_RESULT_TYPE, CALL_TYPE, ERROR_TYPE, PluginFailure};
