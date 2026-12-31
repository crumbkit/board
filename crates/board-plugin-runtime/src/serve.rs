//! Running a plugin against a board: the `board` builtins ask the host
//! for records and calls, and queue writes for the host to commit once the
//! function returns. The run evaluates directly on the calling thread,
//! borrowing `host` through [`Bridge`].

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{Duration, Instant};

use serde_json::Value;
use starlark::any::ProvidesStaticType;

use crate::limits::Limits;
use crate::program::Program;
use crate::reach::ReachError;
use crate::run::{RunError, Runtime};

mod ask;
pub use ask::{Ask, Dangling, Ended, Finished, Folder, Refusal, Serve, Setup};

thread_local! {
    /// When the outermost run being served on this thread must end. The
    /// host answers a run's asks on the thread that serves it, so a run
    /// that `board.call` reaches is served on the same thread, inside its
    /// caller's answer, and takes the caller's ceiling when it is earlier.
    static CEILING: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The thread's ceiling while a run is served, restored when dropped.
struct Ceiling {
    outer: Option<Instant>,
}

impl Ceiling {
    /// Starts a run whose own ceiling is `wall` from now, giving the guard
    /// and the time left before the earlier of it and the outer ceiling.
    fn enter(wall: Duration) -> (Self, Duration) {
        let now = Instant::now();
        let own = now.checked_add(wall);
        let outer = CEILING.with(Cell::get);
        let ceiling = match (outer, own) {
            (Some(outer), Some(own)) => Some(outer.min(own)),
            (outer, own) => outer.or(own),
        };
        CEILING.with(|cell| cell.set(ceiling));
        let left = ceiling.map_or(wall, |ceiling| ceiling.saturating_duration_since(now));
        (Self { outer }, left)
    }
}

/// When the outermost run served on this thread must end, while one is
/// served. A host that starts a program while it answers a run's ask stops
/// the program by then, so the program never outlives the call.
pub fn ceiling() -> Option<Instant> {
    CEILING.with(Cell::get)
}

impl Drop for Ceiling {
    fn drop(&mut self) {
        CEILING.with(|cell| cell.set(self.outer));
    }
}

/// The run's host state: the setup, the host it asks, and what the
/// builtins counted and queued.
pub(crate) struct Bridge<'a> {
    pub(crate) setup: Setup,
    /// The attribute of each program the plugin declares.
    pub(crate) programs: Vec<String>,
    host_data_limit: usize,
    writes_limit: usize,
    host: RefCell<&'a mut dyn Serve>,
    host_data: Cell<usize>,
    pub(crate) writes: RefCell<Vec<Value>>,
    /// Why a builtin ended the run, which replaces the error the builtin
    /// returned to stop the evaluator.
    ended: RefCell<Option<Ended>>,
    /// True while `host.answer` is running, so a panic in the host
    /// propagates rather than turning into `RunError::Failed`.
    in_host: Cell<bool>,
}

#[expect(
    unsafe_code,
    reason = "ProvidesStaticType is an unsafe trait so Bridge can borrow the host on the calling thread"
)]
// SAFETY: replacing `'a` with `'static` gives `Bridge<'static>`, which is the
// same type with its lifetime lifted to `'static` and holds no other lifetimes.
unsafe impl<'a> ProvidesStaticType<'a> for Bridge<'a> {
    type StaticType = Bridge<'static>;
}

/// A builtin ended the run; the reason is in the bridge.
#[derive(Debug, thiserror::Error)]
#[error("the plugin's call ended: {0}")]
pub(crate) struct Stop(String);

/// The run passed its deadline or its ceiling while the host answered; the
/// run's budget says which.
#[derive(Debug, thiserror::Error)]
#[error("the plugin ran past its deadline or its ceiling")]
struct Late;

impl Bridge<'_> {
    /// Ends the run with `ended`, returning the error that stops the
    /// evaluator.
    pub(crate) fn end(&self, ended: Ended) -> starlark::Error {
        let text = ended.to_string();
        self.ended.borrow_mut().get_or_insert(ended);
        starlark::Error::new_native(Stop(text))
    }

    pub(crate) fn reach(&self, error: &ReachError) -> starlark::Error {
        self.end(Ended::Run(RunError::Reach {
            code: error.code(),
            message: error.to_string(),
            hint: error.hint(),
            line: None,
        }))
    }

    /// Counts `bytes` of host data handed to the plugin, ending the
    /// run once the total passes the limit.
    pub(crate) fn count(&self, bytes: usize) -> starlark::Result<()> {
        let total = self.host_data.get().saturating_add(bytes);
        self.host_data.set(total);
        if total > self.host_data_limit {
            return Err(self.end(Ended::Run(RunError::HostData {
                bytes: total,
                limit: self.host_data_limit,
            })));
        }
        Ok(())
    }

    /// The host's answer to `ask`, counted as host data. Board's refusal
    /// is returned as the error.
    pub(crate) fn ask(&self, ask: Ask) -> starlark::Result<Result<Value, Refusal>> {
        let answer = {
            // The host's time answering, such as a nested call that
            // commits, does not count against the evaluation deadline.
            let _paused = crate::budget::paused();
            self.in_host.set(true);
            let answer = self.host.borrow_mut().answer(ask);
            self.in_host.set(false);
            answer
        };
        // The ceiling counts the host's time, so a run that asks many
        // times ends here once it passes.
        if crate::budget::passed() {
            return Err(starlark::Error::new_other(Late));
        }
        let bytes = match &answer {
            Ok(value) => serde_json::to_vec(value).map_or(usize::MAX, |json| json.len()),
            Err(refusal) => refusal.message.len() + refusal.code.len(),
        };
        self.count(bytes)?;
        Ok(answer)
    }

    /// Queues the batch line `line`, ending the run once the queue would
    /// pass the limit.
    pub(crate) fn queue(&self, line: Value) -> starlark::Result<()> {
        if self.writes.borrow().len() >= self.writes_limit {
            return Err(self.end(Ended::Run(RunError::Writes {
                limit: self.writes_limit,
            })));
        }
        self.writes.borrow_mut().push(line);
        Ok(())
    }
}

impl Runtime {
    /// Runs `program`'s `function` with `input`, as [`Runtime::run`] does,
    /// with the `board` builtins answered by `host` on this thread. Nothing
    /// is written: the host commits [`Finished::writes`] itself.
    ///
    /// # Panics
    ///
    /// When `host` panics while answering; the run is dropped first.
    pub fn serve(
        &self,
        program: &Program,
        function: &str,
        input: &Value,
        setup: Setup,
        limits: &Limits,
        host: &mut dyn Serve,
    ) -> Result<Finished, Ended> {
        let input_bytes = serde_json::to_vec(input).map_or(usize::MAX, |json| json.len());
        if input_bytes > limits.host_data_bytes {
            return Err(Ended::Run(RunError::HostData {
                bytes: input_bytes,
                limit: limits.host_data_bytes,
            }));
        }
        let (_ceiling, left) = Ceiling::enter(limits.wall);
        let limits = &Limits {
            wall: left,
            ..limits.clone()
        };
        let bridge = Bridge {
            setup,
            programs: program.programs().to_vec(),
            host_data_limit: limits.host_data_bytes,
            writes_limit: limits.queued_writes,
            host: RefCell::new(host),
            host_data: Cell::new(input_bytes),
            writes: RefCell::default(),
            ended: RefCell::default(),
            in_host: Cell::new(false),
        };
        let ran = catch_unwind(AssertUnwindSafe(|| {
            self.run(program, function, input, &bridge, limits)
        }));
        match ran {
            Ok(returned) => {
                let ended = bridge.ended.into_inner();
                match (returned, ended) {
                    (Ok(returned), None) => Ok(Finished {
                        output: returned.output,
                        printed: returned.printed,
                        writes: bridge.writes.into_inner(),
                    }),
                    (Err(error), Some(ended)) => Err(at(ended, error.line())),
                    (_, Some(ended)) => Err(ended),
                    (Err(error), None) => Err(Ended::Run(error)),
                }
            }
            Err(payload) => {
                if bridge.in_host.get() {
                    resume_unwind(payload);
                }
                Err(Ended::Run(RunError::Failed {
                    message: "the plugin's evaluation panicked".to_owned(),
                    line: None,
                }))
            }
        }
    }
}

/// `ended` placed at `line`, the line of the builtin call that ended it.
fn at(ended: Ended, line: Option<usize>) -> Ended {
    match ended {
        Ended::Refused(refusal) => Ended::Refused(Refusal {
            line: refusal.line.or(line),
            ..refusal
        }),
        Ended::Run(RunError::Reach {
            code,
            message,
            hint,
            line: None,
        }) => Ended::Run(RunError::Reach {
            code,
            message,
            hint,
            line,
        }),
        other @ Ended::Run(_) => other,
    }
}

#[cfg(test)]
mod tests;
