//! What one run may spend beyond the heap the cap patch charges: the
//! evaluation deadline, the ceiling on the whole call, and the depth of a
//! value Board converts to JSON.
//!
//! [`Runtime::run`](crate::Runtime::run) installs a [`Budget`] on the thread
//! that evaluates, as the cap patch keeps its byte count per thread. The
//! deadline counts only time spent evaluating: [`paused`] stops the clock
//! while the host answers an ask, since a nested call that commits can take
//! longer than the whole evaluation. The ceiling counts the host's answers
//! too, so code that asks the host many cheap times still ends.
//!
//! [`measure`] counts the levels of a value's lists, dicts, tuples and
//! structs before it descends into each one, and refuses a value nested
//! more than [`MAX_DEPTH`] levels, so neither the measure nor the
//! conversion that follows it can overflow the stack. It walks only the
//! values Board converts; starlark's own `str`, `repr`, `json.encode` and
//! hashing still recurse without a limit.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::time::{Duration, Instant};

use starlark::values::Value;

use crate::limits::Limits;

/// The most levels of lists, dicts, tuples and structs a value Board writes
/// as JSON may nest, the limit `serde_json` applies when it reads JSON, as
/// `json.decode` does.
pub(crate) const MAX_DEPTH: usize = 128;

/// Which of the run's clocks ran out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Late {
    /// Evaluation passed the deadline.
    Deadline,
    /// The whole call, the host's answers included, passed the ceiling.
    Wall,
}

/// The run's deadline clock, its ceiling, and whether [`measure`] refused
/// one of its values as too deep.
#[derive(Debug)]
pub(crate) struct Budget {
    deadline: Duration,
    wall: Duration,
    started: Instant,
    /// Evaluation time before the clock last started.
    spent: Cell<Duration>,
    /// When the clock last started, or none while it is paused.
    since: Cell<Option<Instant>>,
    late: Cell<Option<Late>>,
    /// Whether [`measure`] refused a value, which the run reports in place
    /// of the error that stopped the evaluator.
    deep: Cell<bool>,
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
            spent: Cell::new(Duration::ZERO),
            since: Cell::new(Some(Instant::now())),
            late: Cell::new(None),
            deep: Cell::new(false),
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
    /// call the ceiling, remembering the first that did. The deadline is
    /// checked first: the ceiling's clock never pauses, so when a timeout
    /// makes the deadline equal the ceiling, a run that only evaluated
    /// reaches both at once and is reported for its evaluation.
    pub(crate) fn passed(&self) -> bool {
        if self.late.get().is_some() {
            return true;
        }
        let running = (self.since.get()).map_or(Duration::ZERO, |since| since.elapsed());
        let late = if self.spent.get() + running >= self.deadline {
            Some(Late::Deadline)
        } else if self.started.elapsed() >= self.wall {
            Some(Late::Wall)
        } else {
            None
        };
        self.late.set(late);
        late.is_some()
    }

    /// Which clock [`Budget::passed`] found run out, when one did.
    pub(crate) fn late(&self) -> Option<Late> {
        self.late.get()
    }

    /// Whether [`measure`] refused one of the run's values as too deep.
    pub(crate) fn deep(&self) -> bool {
        self.deep.get()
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

/// Whether this thread's run has passed its deadline or its ceiling.
pub(crate) fn passed() -> bool {
    CURRENT.with(|current| {
        current
            .borrow()
            .as_ref()
            .is_some_and(|budget| budget.passed())
    })
}

/// Stops the deadline clock of this thread's run until the guard drops.
pub(crate) fn paused() -> Paused {
    let budget = CURRENT.with(|current| current.borrow().clone());
    if let Some(budget) = &budget {
        budget.pause();
    }
    Paused(budget)
}

/// A value nested more than [`MAX_DEPTH`] levels deep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("the value nests more than {limit} levels deep")]
pub(crate) struct Deep {
    pub(crate) limit: usize,
}

/// A serde formatter that writes nothing and refuses to open a list or
/// dict more than [`MAX_DEPTH`] levels deep, so the serializer never
/// recurses past it. serde opens each level before it serializes what the
/// level holds.
struct Depth<'a> {
    levels: usize,
    deep: &'a Cell<bool>,
}

impl Depth<'_> {
    fn open(&mut self) -> io::Result<()> {
        self.levels += 1;
        if self.levels > MAX_DEPTH {
            self.deep.set(true);
            return Err(io::Error::other("the value nests too deep"));
        }
        Ok(())
    }

    fn close(&mut self) {
        self.levels -= 1;
    }
}

impl serde_json::ser::Formatter for Depth<'_> {
    fn begin_array<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.open()
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.close();
        Ok(())
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.open()
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, _writer: &mut W) -> io::Result<()> {
        self.close();
        Ok(())
    }
}

/// Refuses `value` when it nests more than [`MAX_DEPTH`] levels, checked
/// before each level is entered, and remembers the refusal in the thread's
/// budget. A value JSON cannot hold, such as a function, passes; the
/// caller's conversion then says why.
pub(crate) fn measure(value: Value) -> Result<(), Deep> {
    let deep = Cell::new(false);
    let formatter = Depth {
        levels: 0,
        deep: &deep,
    };
    let mut serializer = serde_json::Serializer::with_formatter(io::sink(), formatter);
    // Only the depth matters here; any other error is the conversion's to
    // report.
    let _ = serde::Serialize::serialize(&value, &mut serializer);
    if !deep.get() {
        return Ok(());
    }
    CURRENT.with(|current| {
        if let Some(budget) = current.borrow().as_ref() {
            budget.deep.set(true);
        }
    });
    Err(Deep { limit: MAX_DEPTH })
}

/// `value` as a JSON value, measured first, so the conversion cannot
/// overflow the stack. `Err` is the depth refusal, and `Ok(Err(text))` says
/// why JSON cannot hold the value, such as a function. Every conversion of
/// a run's value to JSON goes through here.
pub(crate) fn converted(value: Value) -> Result<Result<serde_json::Value, String>, Deep> {
    measure(value)?;
    Ok(value.to_json_value().map_err(|error| error.to_string()))
}

/// [`converted`] for a builtin, whose refusal ends the run.
pub(crate) fn json_value(value: Value) -> starlark::Result<Result<serde_json::Value, String>> {
    converted(value).map_err(starlark::Error::new_other)
}
