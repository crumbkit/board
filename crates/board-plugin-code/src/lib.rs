//! Runs plugin code: Starlark source whose top-level functions are a
//! plugin's capabilities. This is the only crate that depends on starlark
//! (deny.toml), through the trimmed, memory-capped copy in vendor/starlark.
//!
//! [`Program::parse`] checks the source once; [`Runtime::run`] evaluates the
//! module and calls one function with the call's input, inside the per-call
//! [`Limits`]: the heap cap, the deadline, the call stack and the output size.
//! A run that hits a limit leaves no state behind, so the next run in the same
//! process starts clean.

mod limits;
mod program;
mod run;

pub use limits::{Limits, MAX_DEADLINE};
pub use program::{CodeError, Program};
pub use run::{Returned, RunError, Runtime, host};
/// The host state a run hands its builtins, as `Evaluator::extra`. The trim
/// patch adds it so this crate can stay under `unsafe_code = "forbid"`; the
/// state must be `'static`, so it owns its data or shares it through `Rc`.
pub use starlark::any::HostState;
