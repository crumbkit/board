//! What one run may spend beyond the heap the cap patch charges: the
//! evaluation deadline, the wall-clock ceiling on the whole call, and the
//! JSON Board writes from the run's values.
//!
//! [`Runtime::run`](crate::Runtime::run) installs a [`Budget`] on the thread
//! that evaluates, as the cap patch keeps its byte count per thread. The
//! deadline counts only time spent evaluating: [`paused`] stops the clock
//! while the host answers an ask, since a nested call that commits can take
//! longer than the whole evaluation. The ceiling counts the host's answers
//! too, so code that asks the host many cheap times still ends.
//!
//! `json::measure` writes a value's JSON into a counter that refuses once
//! the bytes pass a limit, the bytes and the heap together pass the heap
//! cap, or the deadline passes, so a value that is small on the heap but
//! huge as JSON, such as nested references to one list, is refused before
//! its JSON is built. The counter also refuses a value nested more than
//! [`MAX_DEPTH`] levels before it goes deeper, so neither the measure nor
//! the conversion that follows it can overflow the stack.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::limits::Limits;

/// The most levels of lists, dicts, tuples and structs a value Board writes
/// as JSON may nest, the limit `serde_json` applies when it reads JSON, as
/// `json.decode` does.
pub(crate) const MAX_DEPTH: usize = 128;

/// Bytes written between two looks at the clock.
const CLOCK_EVERY: usize = 64 << 10;

/// The limit a run passed while Board wrote JSON from one of its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    /// The JSON passed `limit` bytes; `bytes` is how far it got.
    Output { bytes: usize, limit: usize },
    /// The JSON and the heap together passed the heap cap.
    Memory,
    /// The deadline passed.
    Deadline,
    /// The value nests more than `limit` levels.
    Depth { limit: usize },
}

/// Which of the run's clocks ran out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Late {
    /// Evaluation passed the deadline.
    Deadline,
    /// The whole call, the host's answers included, passed the ceiling.
    Wall,
}

/// The run's deadline clock, its caps, and the bytes of JSON it holds
/// outside the heap, such as queued writes.
#[derive(Debug)]
pub(crate) struct Budget {
    deadline: Duration,
    wall: Duration,
    started: Instant,
    heap_bytes: usize,
    /// Evaluation time before the clock last started.
    spent: Cell<Duration>,
    /// When the clock last started, or none while it is paused.
    since: Cell<Option<Instant>>,
    late: Cell<Option<Late>>,
    held: Cell<usize>,
    /// The limit [`json::measure`] last refused for, which the run reports in
    /// place of the error that stopped the evaluator.
    over: Cell<Option<Over>>,
    /// Whether a builtin has returned a refusal for a limit, which then
    /// ends the run with its own error and line.
    refused: Cell<bool>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Budget>>> = const { RefCell::new(None) };
}

impl Budget {
    pub(crate) fn new(limits: &Limits) -> Rc<Self> {
        Rc::new(Self {
            deadline: limits.deadline,
            wall: limits.wall,
            started: Instant::now(),
            heap_bytes: limits.heap_bytes,
            spent: Cell::new(Duration::ZERO),
            since: Cell::new(Some(Instant::now())),
            late: Cell::new(None),
            held: Cell::new(0),
            over: Cell::new(None),
            refused: Cell::new(false),
        })
    }

    /// Makes this the budget of the runs on this thread until the guard
    /// drops.
    pub(crate) fn install(self: &Rc<Self>) -> Installed {
        let previous = CURRENT.with(|current| current.replace(Some(Rc::clone(self))));
        Installed { previous }
    }

    pub(crate) fn deadline(&self) -> Duration {
        self.deadline
    }

    pub(crate) fn wall(&self) -> Duration {
        self.wall
    }

    /// Whether the evaluation time has reached the deadline or the whole
    /// call the ceiling, remembering the first that did.
    pub(crate) fn passed(&self) -> bool {
        if self.late.get().is_some() {
            return true;
        }
        let running = (self.since.get()).map_or(Duration::ZERO, |since| since.elapsed());
        let late = if self.started.elapsed() >= self.wall {
            Some(Late::Wall)
        } else if self.spent.get() + running >= self.deadline {
            Some(Late::Deadline)
        } else {
            None
        };
        self.late.set(late);
        late.is_some()
    }

    /// Whether the evaluator should cancel the run: a clock ran out and no
    /// builtin has refused for a limit yet. starlark checks this again when
    /// a call returns and replaces the call's error with its own, which has
    /// no line, so a builtin's refusal keeps the line only if this is false.
    pub(crate) fn cancels(&self) -> bool {
        !self.refused.get() && self.passed()
    }

    /// Which clock [`Budget::passed`] found run out, when one did.
    pub(crate) fn late(&self) -> Option<Late> {
        self.late.get()
    }

    /// The limit [`json::measure`] refused for, when it refused.
    pub(crate) fn over(&self) -> Option<Over> {
        self.over.get()
    }

    fn pause(&self) {
        if let Some(since) = self.since.take() {
            self.spent.set(self.spent.get() + since.elapsed());
        }
    }

    fn resume(&self) {
        if self.since.get().is_none() {
            self.since.set(Some(Instant::now()));
        }
    }
}

/// Restores the thread's previous budget when dropped.
#[must_use]
pub(crate) struct Installed {
    previous: Option<Rc<Budget>>,
}

impl Drop for Installed {
    fn drop(&mut self) {
        CURRENT.with(|current| *current.borrow_mut() = self.previous.take());
    }
}

/// Restarts the deadline clock when dropped.
#[must_use]
pub(crate) struct Paused(Option<Rc<Budget>>);

impl Drop for Paused {
    fn drop(&mut self) {
        if let Some(budget) = &self.0 {
            budget.resume();
        }
    }
}

/// Counts `bytes` of JSON this thread's run now holds outside the heap,
/// such as a queued write, against its heap cap.
pub(crate) fn hold(bytes: usize) {
    CURRENT.with(|current| {
        if let Some(budget) = current.borrow().as_ref() {
            budget.held.set(budget.held.get().saturating_add(bytes));
        }
    });
}

/// Whether this thread's run has passed its deadline or its ceiling.
pub(crate) fn passed() -> bool {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .is_some_and(|budget| budget.passed())
    })
}

/// Notes that a builtin of this thread's run returns a refusal for one of
/// its limits, so the evaluator lets that refusal end the run.
pub(crate) fn refusing() {
    CURRENT.with(|current| {
        if let Some(budget) = current.borrow().as_ref() {
            budget.refused.set(true);
        }
    });
}

/// Stops the deadline clock of this thread's run until the guard drops.
pub(crate) fn paused() -> Paused {
    let budget = CURRENT.with(|current| current.borrow().clone());
    if let Some(budget) = &budget {
        budget.pause();
    }
    Paused(budget)
}

mod json;

pub(crate) use json::{converted, encode, hold_within, json_value, parsable};
