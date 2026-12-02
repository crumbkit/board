use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use serde_json::Value;
use starlark::any::HostState;
use starlark::environment::{Globals, GlobalsBuilder, LibraryExtension, Module};
use starlark::eval::Evaluator;
use starlark::values::memory_limit::set_memory_limit;
use starlark::values::repeat_limit::set_max_repeat_bytes;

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
}

impl RunError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Code(error) => error.code(),
            Self::Memory { .. } => "board::plugin::run_memory",
            Self::Deadline { .. } => "board::plugin::run_deadline",
            Self::Failed { .. } => "board::plugin::run_failed",
            Self::Output { .. } => "board::plugin::run_output",
            Self::Tier { code, .. } => code,
            Self::HostData { .. } => "board::plugin::run_host_data",
            Self::Writes { .. } => "board::plugin::run_writes",
        }
    }

    /// The 1-based line of the plugin code the error is on, when it has one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Code(error) => error.line(),
            Self::Memory { line, .. }
            | Self::Deadline { line, .. }
            | Self::Failed { line, .. }
            | Self::Tier { line, .. } => *line,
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
/// which a run collects, `json`, `set` and `struct`. None of them reach
/// files, the environment, processes or the network.
const EXTENSIONS: &[LibraryExtension] = &[
    LibraryExtension::Print,
    LibraryExtension::Json,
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
        let deadline = Deadline::new(limits.deadline);
        set_max_repeat_bytes(limits.heap_bytes);
        set_memory_limit(Some(limits.heap_bytes));
        let result = Module::with_temp_heap(|module| {
            let mut eval = Evaluator::new(&module);
            eval.extra = Some(host);
            eval.set_print_handler(&printed);
            eval.set_check_cancelled(Box::new(|| deadline.passed()));
            eval.set_max_callstack_size(limits.stack_frames)
                .map_err(|error| RunError::Failed {
                    message: error.to_string(),
                    line: None,
                })?;
            eval.eval_module(program.ast(), &self.globals)
                .map_err(|error| refused(&error, limits, &deadline))?;
            let callable = module.get(function).ok_or_else(|| CodeError::Missing {
                function: function.to_owned(),
            })?;
            let argument = module.heap().alloc(input);
            let returned = eval
                .eval_function(callable, &[argument], &[])
                .map_err(|error| refused(&error, limits, &deadline))?;
            returned.to_json_value().map_err(|error| RunError::Failed {
                message: format!("its output cannot be JSON: {error}"),
                line: None,
            })
        });
        set_memory_limit(None);
        let output = result?;
        let bytes = serde_json::to_vec(&output).map_or(usize::MAX, |json| json.len());
        if bytes > limits.output_bytes {
            return Err(RunError::Output {
                bytes,
                limit: limits.output_bytes,
            });
        }
        Ok(Returned {
            output,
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
        let deadline = Deadline::new(limits.deadline);
        set_max_repeat_bytes(limits.heap_bytes);
        set_memory_limit(Some(limits.heap_bytes));
        let host = HostState(());
        let printed = Printed::default();
        let result = Module::with_temp_heap(|module| {
            let mut eval = Evaluator::new(&module);
            eval.extra = Some(&host);
            eval.set_print_handler(&printed);
            eval.set_check_cancelled(Box::new(|| deadline.passed()));
            eval.eval_module(program.ast(), &self.globals)
                .map_err(|error| refused(&error, limits, &deadline))?;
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

/// Each line `print` writes during a run.
#[derive(Debug, Default)]
struct Printed(RefCell<Vec<String>>);

impl starlark::PrintHandler for Printed {
    fn println(&self, text: &str) -> starlark::Result<()> {
        self.0.borrow_mut().push(text.to_owned());
        Ok(())
    }
}

/// When the run must stop, and whether the evaluator was told to stop.
#[derive(Debug)]
struct Deadline {
    limit: Duration,
    at: Instant,
    passed: Cell<bool>,
}

impl Deadline {
    fn new(limit: Duration) -> Self {
        Self {
            limit,
            at: Instant::now() + limit,
            passed: Cell::new(false),
        }
    }

    fn passed(&self) -> bool {
        let passed = Instant::now() >= self.at;
        if passed {
            self.passed.set(true);
        }
        passed
    }
}

/// The refusal a Starlark error stands for.
fn refused(error: &starlark::Error, limits: &Limits, deadline: &Deadline) -> RunError {
    let line = line(error);
    let message = error.without_diagnostic().to_string();
    if deadline.passed.get() {
        RunError::Deadline {
            deadline: deadline.limit,
            line,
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

/// The 1-based line `error` points at, when it points at one.
pub(crate) fn line(error: &starlark::Error) -> Option<usize> {
    error.span().map(|span| span.resolve_span().begin.line + 1)
}

#[cfg(test)]
mod tests;
