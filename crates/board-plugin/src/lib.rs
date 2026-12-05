//! Plugins: manifests, discovery, child processes and the schema shapes
//! built-in plugins generate (docs/plugins.md).

mod call;
pub mod child;
mod choose;
#[cfg(unix)]
pub mod descriptor;
mod former;
mod installed;
mod manifest;
pub mod mounted;
mod process;
mod protocol;
pub mod shape;
mod sign;

pub use crate::call::{
    CallError, CallReport, Context, Environment, Inherited, MAX_DEPTH, PLUGIN_VARIABLE, Target,
    TargetError, admit, input, invoke, output, parsed, passed, passed_as,
};
pub use crate::choose::{Chosen, choose};
pub use crate::installed::{
    DiscoveryError, Installed, MANIFEST_FILE, Origin, built_in, installed, shipped_schema_path,
};
pub use crate::manifest::{
    Alias, AliasError, Annotations, Capability, MANIFEST_TYPE, Manifest, ManifestError, MetaFilter,
    MetaFilterError, Side, VariableName, VariableNameError, Version, VersionError, WRITES,
};
pub use crate::process::{Limits, Spawned};
#[cfg(unix)]
pub use crate::process::{clean_up_on_signals, stop_on_signals};
pub use crate::protocol::{BadOutput, CALL_RESULT_TYPE, CALL_TYPE, ERROR_TYPE, PluginFailure};
pub use crate::sign::{
    CANCELLED, Changed, Duplicate, LeftOut, LeftOutReason, LineChange, PRINCIPAL, SignError,
    Signers, Verb, sign, signers, verify,
};
