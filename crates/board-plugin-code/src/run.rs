use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::Duration;

use serde_json::Value;
use starlark::any::HostState;
use starlark::environment::{Globals, GlobalsBuilder, LibraryExtension, Module};
use starlark::eval::Evaluator;
use starlark::values::memory_limit::{MemoryLimitExceeded, set_depth_limit, set_memory_limit};
use starlark::values::repeat_limit::set_max_repeat_bytes;

use crate::budget::{Budget, Late, MAX_DEPTH, Over};
use crate::limits::Limits;
use crate::program::{CodeError, Program};

/// The builtins plugin code sees, built once and shared by every run.
#[derive(Debug)]
pub struct Runtime {
    globals: Globals,
}

/// What a run returned: the function's output and each line it printed.
#[derive(Clone, Debug, PartialEq)]
pub struct Returned {
    pub output: Value,
    pub printed: Vec<String>,
}

/// Why a run returned nothing. Nothing the run did is kept.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Code(#[from] CodeError),
    #[error("the plugin code used more than its {limit} bytes of memory")]
    Memory { limit: usize, line: Option<usize> },
    #[error("the plugin code ran past its deadline of {} ms", .deadline.as_millis())]
    Deadline {
        deadline: Duration,
        line: Option<usize>,
    },
    /// The whole call, the host's answers included, passed its ceiling.
    #[error(
        "the plugin code's call ran past its ceiling of {} ms, counting the time the host took to answer",
        .ceiling.as_millis()
    )]
    Wall {
        ceiling: Duration,
        line: Option<usize>,
    },
    #[error("the plugin code failed: {message}")]
    Failed {
        message: String,
        line: Option<usize>,
    },
    #[error("the plugin code returned {bytes} bytes of output, over its limit of {limit} bytes")]
    Output { bytes: usize, limit: usize },
    /// The tier refused a read, a write or a call; `code` is
    /// `board::plugin::protected`, `undeclared_write` or `write_call`.
    #[error("{message}")]
    Tier {
        code: &'static str,
        message: String,
        hint: String,
        line: Option<usize>,
    },
    #[error(
        "the plugin code was handed {bytes} bytes of host data, over its limit of {limit} bytes"
    )]
    HostData { bytes: usize, limit: usize },
    #[error("the plugin code queued more than its limit of {limit} writes")]
    Writes { limit: usize },
    #[error("the plugin code wrote a value that nests more than {limit} levels deep")]
    Depth { limit: usize, line: Option<usize> },
}

impl RunError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Code(error) => error.code(),
            Self::Memory { .. } => "board::plugin::run_memory",
            Self::Deadline { .. } | Self::Wall { .. } => "board::plugin::run_deadline",
            Self::Failed { .. } => "board::plugin::run_failed",
            Self::Output { .. } => "board::plugin::run_output",
            Self::Tier { code, .. } => code,
            Self::HostData { .. } => "board::plugin::run_host_data",
            Self::Writes { .. } => "board::plugin::run_writes",
            Self::Depth { .. } => "board::plugin::run_depth",
        }
    }

    /// The 1-based line of the plugin code the error is on, when it has one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Code(error) => error.line(),
            Self::Memory { line, .. }
            | Self::Deadline { line, .. }
            | Self::Wall { line, .. }
            | Self::Failed { line, .. }
            | Self::Tier { line, .. }
            | Self::Depth { line, .. } => *line,
            Self::Output { .. } | Self::HostData { .. } | Self::Writes { .. } => None,
        }
    }
}

impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}

/// The extensions plugin code gets beside the Starlark standard: `print`,
/// which a run collects, `set` and `struct`. `json` is Board's own
/// (`crate::json`), whose `encode` writes within the run's budget. None of
/// them reach files, the environment, processes or the network.
const EXTENSIONS: &[LibraryExtension] = &[
    LibraryExtension::Print,
    LibraryExtension::SetType,
    LibraryExtension::StructType,
];

impl Runtime {
    /// The Starlark standard with `print`, `json`, `set` and `struct`, and no
    /// host builtins.
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    /// The Starlark standard with `print`, `json`, `set` and `struct`, the
    /// `board` namespace and `refuse`, which [`Runtime::serve`] answers.
    pub fn board() -> Self {
        Self::with(crate::board::builtins)
    }

    /// The standard builtins plus the ones `extend` adds, such as the
    /// `board` namespace. A builtin reaches the run's host state with
    /// [`host`].
    pub fn with(extend: impl FnOnce(&mut GlobalsBuilder)) -> Self {
        let mut builder = GlobalsBuilder::extended_by(EXTENSIONS);
        crate::json::builtins(&mut builder);
        extend(&mut builder);
        Self {
            globals: builder.build(),
        }
    }

    /// Evaluates `program` and calls its `function` with `input` as the one
    /// argument, inside `limits`. The function's builtins see `host`.
    pub fn run<T: 'static>(
        &self,
        program: &Program,
        function: &str,
        input: &Value,
        host: &HostState<T>,
        limits: &Limits,
    ) -> Result<Returned, RunError> {
        let printed = Printed::default();
        let budget = Budget::new(limits);
        let _installed = budget.install();
        set_max_repeat_bytes(limits.heap_bytes);
        set_memory_limit(Some(limits.heap_bytes));
        set_depth_limit(Some(MAX_DEPTH));
        let result = Module::with_temp_heap(|module| {
            let mut eval = Evaluator::new(&module);
            eval.extra = Some(host);
            eval.set_print_handler(&printed);
            eval.set_check_cancelled(Box::new(|| budget.cancels()));
            // Starlark's garbage collector copies values recursively, so a
            // value the top level holds nested deep enough would overflow
            // the stack. The top level only defines functions and the heap
            // cap bounds the heap, so a run gives up nothing without it.
            eval.disable_gc();
            eval.set_max_callstack_size(limits.stack_frames)
                .map_err(|error| RunError::Failed {
                    message: error.to_string(),
                    line: None,
                })?;
            eval.eval_module(program.ast(), &self.globals)
                .map_err(|error| refused(&error, &eval, limits, &budget))?;
            let callable = module.get(function).ok_or_else(|| CodeError::Missing {
                function: function.to_owned(),
            })?;
            let argument = charged(limits, || module.heap().alloc(input))?;
            let returned = eval
                .eval_function(callable, &[argument], &[])
                .map_err(|error| refused(&error, &eval, limits, &budget))?;
            output(returned, limits, &budget)
        });
        set_memory_limit(None);
        set_depth_limit(None);
        Ok(Returned {
            output: result?,
            printed: printed.0.into_inner(),
        })
    }
}

impl Runtime {
    /// Each of `functions` that `program` does not define as a callable at
    /// its top level, once its module is evaluated inside `limits` with no
    /// host. The module's top level should only define functions, so a
    /// builtin it calls there fails the check.
    pub fn missing(
        &self,
        program: &Program,
        functions: &[&str],
        limits: &Limits,
    ) -> Result<Vec<String>, RunError> {
        let budget = Budget::new(limits);
        let _installed = budget.install();
        set_max_repeat_bytes(limits.heap_bytes);
        set_memory_limit(Some(limits.heap_bytes));
        set_depth_limit(Some(MAX_DEPTH));
        let host = HostState(());
        let printed = Printed::default();
        let result = Module::with_temp_heap(|module| {
            let mut eval = Evaluator::new(&module);
            eval.extra = Some(&host);
            eval.set_print_handler(&printed);
            eval.set_check_cancelled(Box::new(|| budget.cancels()));
            // Starlark's garbage collector copies values recursively, so a
            // value the top level holds nested deep enough would overflow
            // the stack. The top level only defines functions and the heap
            // cap bounds the heap, so a run gives up nothing without it.
            eval.disable_gc();
            eval.eval_module(program.ast(), &self.globals)
                .map_err(|error| refused(&error, &eval, limits, &budget))?;
            Ok(functions
                .iter()
                .filter(|function| {
                    module
                        .get(function)
                        .is_none_or(|value| value.get_type() != "function")
                })
                .map(|function| (*function).to_owned())
                .collect())
        });
        set_memory_limit(None);
        set_depth_limit(None);
        result
    }
}

/// The host state a builtin's run was given, as [`Runtime::run`] set it.
pub fn host<'a, T: 'static>(eval: &Evaluator<'_, 'a, '_>) -> starlark::Result<&'a T> {
    eval.extra
        .and_then(|extra| extra.downcast_ref::<HostState<T>>())
        .map(|state| &state.0)
        .ok_or_else(|| {
            starlark::Error::new_native(NoHost {
                wanted: std::any::type_name::<T>(),
            })
        })
}

/// A builtin asked for host state the run was not given.
#[derive(Debug, thiserror::Error)]
#[error("this builtin needs host state of type {wanted}, which the run was not given")]
struct NoHost {
    wanted: &'static str,
}

/// Each line `print` writes during a run. The lines count against the heap
/// cap, as queued writes do, so printing cannot grow memory past it.
#[derive(Debug, Default)]
struct Printed(RefCell<Vec<String>>);

impl starlark::PrintHandler for Printed {
    fn println(&self, text: &str) -> starlark::Result<()> {
        crate::budget::hold_within(text.len())?;
        self.0.borrow_mut().push(text.to_owned());
        Ok(())
    }
}

/// `alloc`'s value, or the memory refusal when allocating it passes the
/// heap cap. Evaluation catches the cap's unwind itself; this catches it
/// for what the run allocates outside evaluation, such as the input.
fn charged<'v>(
    limits: &Limits,
    alloc: impl FnOnce() -> starlark::values::Value<'v>,
) -> Result<starlark::values::Value<'v>, RunError> {
    catch_unwind(AssertUnwindSafe(alloc)).map_err(|payload| {
        if payload.is::<MemoryLimitExceeded>() {
            RunError::Memory {
                limit: limits.heap_bytes,
                line: None,
            }
        } else {
            resume_unwind(payload)
        }
    })
}

/// The function's returned value as JSON, refused while it is written once
/// it passes the output limit, the heap cap or the deadline.
fn output(
    returned: starlark::values::Value,
    limits: &Limits,
    budget: &Budget,
) -> Result<Value, RunError> {
    match crate::budget::converted(returned, limits.output_bytes) {
        Ok(Ok(output)) => Ok(output),
        Ok(Err(error)) => Err(RunError::Failed {
            message: format!("its output cannot be JSON: {error}"),
            line: None,
        }),
        Err(over) => Err(over_error(over, limits, budget, None)),
    }
}

/// The refusal for the limit `over` that writing a value's JSON passed.
fn over_error(over: Over, limits: &Limits, budget: &Budget, line: Option<usize>) -> RunError {
    match over {
        Over::Output { bytes, limit } => RunError::Output { bytes, limit },
        Over::Memory => RunError::Memory {
            limit: limits.heap_bytes,
            line,
        },
        Over::Deadline => late_error(budget, line),
        Over::Depth { limit } => RunError::Depth { limit, line },
    }
}

/// The refusal for the clock that ran out, the deadline unless the ceiling
/// did.
fn late_error(budget: &Budget, line: Option<usize>) -> RunError {
    match budget.late() {
        Some(Late::Wall) => RunError::Wall {
            ceiling: budget.wall(),
            line,
        },
        Some(Late::Deadline) | None => RunError::Deadline {
            deadline: budget.deadline(),
            line,
        },
    }
}

/// The refusal a Starlark error stands for. `eval` is the evaluator that
/// stopped.
fn refused(
    error: &starlark::Error,
    eval: &Evaluator,
    limits: &Limits,
    budget: &Budget,
) -> RunError {
    let line = line(error);
    let message = error.without_diagnostic().to_string();
    // A refusal a builtin returned carries no span, so it takes the line
    // of the builtin call the evaluator stopped at.
    if let Some(over) = budget.over() {
        over_error(over, limits, budget, line.or_else(|| top_line(eval)))
    } else if budget.late().is_some() {
        late_error(budget, line.or_else(|| top_line(eval)))
    // The depth patch's memory_limit::catch turns the unwind of `repr` or
    // `str` past the depth limit into an untyped error with this text.
    } else if message.starts_with("depth limit of ") {
        RunError::Depth {
            limit: MAX_DEPTH,
            line: line.or_else(|| top_line(eval)),
        }
    // The cap patch's memory_limit::catch turns the unwind into an untyped
    // error with this text, so the text is the only sign of it.
    } else if message.starts_with("memory limit of ")
        || message.starts_with("repetition would allocate more than ")
    {
        RunError::Memory {
            limit: limits.heap_bytes,
            line,
        }
    } else {
        RunError::Failed { message, line }
    }
}

/// The 1-based line of the builtin call an unwind left, for an error that
/// carries no span; the evaluator's call stack still points at it.
fn top_line(eval: &Evaluator) -> Option<usize> {
    eval.call_stack_top_location()
        .map(|span| span.resolve_span().begin.line + 1)
}

/// The 1-based line `error` points at, when it points at one.
pub(crate) fn line(error: &starlark::Error) -> Option<usize> {
    error.span().map(|span| span.resolve_span().begin.line + 1)
}

#[cfg(test)]
mod tests;
