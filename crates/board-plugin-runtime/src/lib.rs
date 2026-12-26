//! The plugin runtime: runs a plugin's Starlark source, whose top-level
//! functions are the plugin's capabilities. This is the only crate that
//! depends on starlark (deny.toml), through the trimmed, memory-capped copy
//! in vendor/starlark.
//!
//! [`Program::parse`] checks the source once; [`Runtime::run`] evaluates the
//! module and calls one function with the call's input, inside the per-call
//! [`Limits`]: the heap cap, the deadline, the ceiling, the call stack and
//! the output size.
//! A run that hits a limit leaves no state behind, so the next run in the same
//! process starts clean.
//!
//! [`Runtime::board`] adds the `board` and `time` builtins, `refuse` and the
//! constant `TREE_CODES`, and [`Runtime::serve`] runs a plugin with a host
//! answering the builtins, within the [`Reach`] the host gives it.

mod board;
mod budget;
mod codes;
mod json;
mod limits;
mod loads;
mod program;
mod put;
mod reach;
mod run;
mod serve;
mod time;

pub use limits::{Limits, MAX_CEILING, MAX_DEADLINE};
pub use program::{CodeError, Program, function_name};
pub use reach::{Reach, ReachError, protected};
pub use run::{Returned, RunError, Runtime, host};
pub use serve::{Ask, Dangling, Ended, Finished, Folder, Refusal, Serve, Setup, ceiling};
/// The host state a run hands its builtins, as `Evaluator::extra`. The trim
/// patch adds it so this crate can stay under `unsafe_code = "forbid"`; the
/// state must be `'static`, so it owns its data or shares it through `Rc`.
pub use starlark::any::HostState;
