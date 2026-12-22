//! Running a plugin against a board: the `board` builtins ask the host
//! for records and calls, and queue writes for the host to commit once the
//! function returns.
//!
//! The run's host state must be `'static` (the trim patch's `HostState`,
//! since this crate forbids unsafe code), so it cannot borrow the host. The
//! run therefore evaluates on a scoped worker thread whose host state owns
//! two channels, and the calling thread answers each [`Ask`] through
//! [`Serve`] until the run ends. Only JSON values cross between the threads.

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use board_model::Code;
use serde_json::Value;
use starlark::any::HostState;

use crate::limits::Limits;
use crate::program::Program;
use crate::reach::{Reach, ReachError};
use crate::run::{RunError, Runtime};

/// The stack the worker thread evaluates on, as large as a main thread's.
const WORKER_STACK: usize = 8 << 20;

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

/// What the builtins ask the host while the plugin runs.
/// How `board.get` answers a symbolic link to nothing: `dangling = False`
/// or `dangling = True`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dangling {
    /// The call ends with the link's refusal.
    Refuse,
    /// The link is answered as a degraded element.
    Answer,
}

/// How `board.get` answers a folder that holds no record: `folder = False`
/// or `folder = True`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    /// The folder is answered as null.
    Ignore,
    /// The folder is answered as a degraded element, and every element
    /// also says in `board` which other board that enables the plugin
    /// holds the path.
    Answer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// `board.records`: the records of `record_type`, under the folder
    /// `under`, whose logical path matches the SQLite GLOB `glob` and is
    /// one of `paths`, each one given. Answered with an array of `{path,
    /// type, repo, degraded, body, blob}` in path order; `blob` is what
    /// `board.put`'s `expect` takes.
    Records {
        record_type: Option<String>,
        under: Option<String>,
        glob: Option<String>,
        paths: Option<Vec<String>>,
    },
    /// `board.get`: one record, answered as one element of `Records`, or
    /// null when nothing is at the path. `dangling` says how a symbolic
    /// link to nothing is answered, and `folder` how a folder is.
    Get {
        path: String,
        dangling: Dangling,
        folder: Folder,
    },
    /// `board.refs`: the references of the record at `path`, resolved with
    /// Board's mount rules, answered as `board refs` reports them.
    Refs { path: String },
    /// `board.call`: answered with the capability's output, or with the
    /// refusal as the error.
    Call { target: String, input: Value },
    /// `board.run`: the declared program whose attribute is `program`, with
    /// the placeholders the code filled and its `stdin`. Answered with
    /// `[out, err]`, which the code receives as a pair: `out` is `{exit,
    /// stdout, stderr}`, or `err` is `{code, message, hint}` when the
    /// program could not start or ran past its timeout. A refusal ends the
    /// run, as a call that fills a placeholder wrongly does.
    Run {
        program: String,
        arguments: serde_json::Map<String, Value>,
        stdin: Option<String>,
    },
    /// `board.run_each`: the declared program whose attribute is `program`,
    /// once for each map of placeholders in `inputs`, with no stdin.
    /// Answered with one `[out, err]` per input, in their order, as `Run`
    /// answers one. A refusal of any input ends the run before any program
    /// starts.
    RunEach {
        program: String,
        inputs: Vec<serde_json::Map<String, Value>>,
    },
    /// `board.foreign`: what a record at `into` stores to name `target`.
    /// Answered with `{path, foreign, written, line}`, where `line` is the
    /// `put --batch` line of the foreign ref to write, or null.
    Foreign { target: String, into: String },
    /// `board.context()` without `name`, which the run adds:
    /// `machine`, `session` and `remote`. It is asked only when the code
    /// calls `board.context()`, since finding the machine may run a program.
    Context,
}

/// A refusal with Board's or the plugin's own code.
#[derive(Clone, Debug, Default, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Refusal {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
    /// The 1-based line of the plugin's source that refused, when it was the
    /// plugin's own `refuse`.
    pub line: Option<usize>,
    /// The fields the plugin's own `refuse` named, such as the input
    /// field at fault.
    pub fields: serde_json::Map<String, Value>,
}

/// The host's side of a run: it answers each ask on the calling thread.
pub trait Serve {
    /// The answer to `ask`, or Board's refusal of it.
    fn answer(&mut self, ask: Ask) -> Result<Value, Refusal>;
}

/// What the plugin sees of the board without asking: who it is, its
/// declared types, and the clock pinned when the call started.
#[derive(Clone, Debug)]
pub struct Setup {
    pub reach: Reach,
    /// `board.clock()`: `now`, `utc_offset`, `day_start` and `today`.
    pub clock: Value,
}

/// A run that returned: its output, what it printed, and the batch lines of
/// each write it queued, in order, for the host to commit as one.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub output: Value,
    pub printed: Vec<String>,
    pub writes: Vec<Value>,
}

/// Why a run returned nothing and queued writes are dropped.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Ended {
    #[error(transparent)]
    Run(#[from] RunError),
    /// The plugin's own `refuse`, or Board's refusal of an ask.
    #[error(transparent)]
    Refused(Refusal),
}

impl Ended {
    pub fn code(&self) -> &str {
        match self {
            Self::Run(error) => error.code().as_str(),
            Self::Refused(refusal) => &refusal.code,
        }
    }

    pub fn hint(&self) -> Option<&str> {
        match self {
            Self::Run(RunError::Reach { hint, .. }) => Some(hint),
            Self::Run(_) => None,
            Self::Refused(refusal) => refusal.hint.as_deref(),
        }
    }

    /// The 1-based line of the plugin's source, when there is one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Run(error) => error.line(),
            Self::Refused(refusal) => refusal.line,
        }
    }
}

/// The run's host state: the setup, the channels to the host, and what the
/// builtins counted and queued.
#[derive(Debug)]
pub(crate) struct Bridge {
    pub(crate) setup: Setup,
    /// The attribute of each program the plugin declares.
    pub(crate) programs: Vec<String>,
    host_data_limit: usize,
    writes_limit: usize,
    asks: Sender<Ask>,
    answers: Receiver<Result<Value, Refusal>>,
    host_data: Cell<usize>,
    pub(crate) writes: RefCell<Vec<Value>>,
    /// Why a builtin ended the run, which replaces the error the builtin
    /// returned to stop the evaluator.
    ended: RefCell<Option<Ended>>,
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

impl Bridge {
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
        let gone = || {
            self.end(Ended::Refused(Refusal {
                code: Code::PluginRunFailed.as_str().to_owned(),
                message: "the host stopped answering the plugin".to_owned(),
                ..Refusal::default()
            }))
        };
        let answer = {
            // The host's time answering, such as a nested call that
            // commits, does not count against the evaluation deadline.
            let _paused = crate::budget::paused();
            self.asks.send(ask).map_err(|_| gone())?;
            self.answers.recv().map_err(|_| gone())?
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
        let (asks, asked) = channel::<Ask>();
        let (answer, answers) = channel::<Result<Value, Refusal>>();
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new()
                .name("board-plugin".to_owned())
                .stack_size(WORKER_STACK)
                .spawn_scoped(scope, move || {
                    let bridge = HostState(Bridge {
                        setup,
                        programs: program.programs().to_vec(),
                        host_data_limit: limits.host_data_bytes,
                        writes_limit: limits.queued_writes,
                        asks,
                        answers,
                        host_data: Cell::new(input_bytes),
                        writes: RefCell::default(),
                        ended: RefCell::default(),
                    });
                    let returned = self.run(program, function, input, &bridge, limits);
                    let HostState(bridge) = bridge;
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
                });
            let worker = match worker {
                Ok(worker) => worker,
                Err(error) => {
                    return Err(Ended::Run(RunError::Failed {
                        message: format!("the plugin's thread did not start: {error}"),
                        line: None,
                    }));
                }
            };
            for ask in asked {
                if answer.send(host.answer(ask)).is_err() {
                    break;
                }
            }
            worker.join().unwrap_or_else(|_| {
                Err(Ended::Run(RunError::Failed {
                    message: "the plugin's thread panicked".to_owned(),
                    line: None,
                }))
            })
        })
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
