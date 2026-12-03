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
//! [`measure`] writes a value's JSON into
//! a counter that refuses once the bytes pass a limit, the bytes and the
//! heap together pass the heap cap, or the deadline passes, so a value that
//! is small on the heap but huge as JSON, such as nested references to one
//! list, is refused before its JSON is built. The counter also refuses a
//! value nested more than [`MAX_DEPTH`] levels before it goes deeper, so
//! neither the measure nor the conversion that follows it can overflow the
//! stack.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::time::{Duration, Instant};

use starlark::values::Value;
use starlark::values::memory_limit::memory_used;

use crate::limits::Limits;

/// The most levels of lists and dicts a value Board writes as JSON may nest,
/// the limit `serde_json` applies when it reads JSON, as `json.decode` does.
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
    /// The limit [`measure`] last refused for, which the run reports in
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

    /// The limit [`measure`] refused for, when it refused.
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

/// Counts the bytes serde writes, refusing once a limit passes.
struct Counter<'a> {
    budget: Option<&'a Budget>,
    limit: usize,
    /// The bytes the heap cap leaves once the heap and the JSON the run
    /// holds are counted; neither grows while a value is measured.
    room: usize,
    bytes: usize,
    clock_at: usize,
    over: Option<Over>,
}

impl Counter<'_> {
    fn refuse(&mut self, over: Over) -> io::Error {
        self.over = Some(over);
        io::Error::other("a limit of the run passed")
    }
}

impl io::Write for Counter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.bytes = self.bytes.saturating_add(buf.len());
        if self.bytes > self.limit {
            let (bytes, limit) = (self.bytes, self.limit);
            return Err(self.refuse(Over::Output { bytes, limit }));
        }
        if self.bytes > self.room {
            return Err(self.refuse(Over::Memory));
        }
        if let Some(budget) = self.budget
            && self.bytes >= self.clock_at
        {
            self.clock_at = self.bytes.saturating_add(CLOCK_EVERY);
            if budget.passed() {
                return Err(self.refuse(Over::Deadline));
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Bytes `json.decode` may build in Rust for each byte of text before the
/// heap is charged: a short element such as `0,` becomes a 32-byte
/// `serde_json::Value`, then a Starlark value.
const PARSE_BYTES: usize = 16;

/// The bytes the heap cap leaves this thread's run once the heap and the
/// JSON the run holds are counted, or no limit outside a run.
fn room(budget: Option<&Budget>) -> usize {
    budget.map_or(usize::MAX, |budget| {
        let used = memory_used().saturating_add(budget.held.get());
        budget.heap_bytes.saturating_sub(used)
    })
}

/// Refuses, as [`measure`] refuses for the heap cap, JSON text of `bytes`
/// whose parse could pass the room the heap cap leaves, before it is
/// parsed, so the buffers parsing builds stay near the cap.
pub(crate) fn parsable(bytes: usize) -> starlark::Result<()> {
    let budget = CURRENT.with(|current| current.borrow().clone());
    if bytes.saturating_mul(PARSE_BYTES) <= room(budget.as_deref()) {
        return Ok(());
    }
    if let Some(budget) = &budget {
        budget.over.set(Some(Over::Memory));
        budget.refused.set(true);
    }
    Err(starlark::Error::new_other(Refused(Over::Memory)))
}

/// Compact JSON that refuses to open a list or dict more than [`MAX_DEPTH`]
/// levels deep, so the serializer never recurses past it.
struct Depth<'a> {
    levels: usize,
    deep: &'a Cell<bool>,
}

impl Depth<'_> {
    fn open<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.levels += 1;
        if self.levels > MAX_DEPTH {
            self.deep.set(true);
            return Err(io::Error::other("the value nests too deep"));
        }
        writer.write_all(bracket)
    }

    fn close<W: ?Sized + io::Write>(&mut self, writer: &mut W, bracket: &[u8]) -> io::Result<()> {
        self.levels -= 1;
        writer.write_all(bracket)
    }
}

impl serde_json::ser::Formatter for Depth<'_> {
    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.open(writer, b"[")
    }

    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"]")
    }

    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.open(writer, b"{")
    }

    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.close(writer, b"}")
    }
}

/// How many bytes `value` takes as compact JSON, or the limit it passed
/// first: `limit` bytes, the heap cap counting the heap, the JSON the run
/// holds and these bytes, the deadline, or [`MAX_DEPTH`] levels of nesting,
/// which is checked before each level is entered. A refusal is remembered in the
/// thread's budget. A value JSON cannot hold, such as a function, gives
/// `Ok(None)`; the caller's conversion then says why.
pub(crate) fn measure(value: Value, limit: usize) -> Result<Option<usize>, Over> {
    let budget = CURRENT.with(|current| current.borrow().clone());
    let room = room(budget.as_deref());
    let mut counter = Counter {
        budget: budget.as_deref(),
        limit,
        room,
        bytes: 0,
        clock_at: 0,
        over: None,
    };
    let deep = Cell::new(false);
    let written = {
        let formatter = Depth {
            levels: 0,
            deep: &deep,
        };
        let mut serializer = serde_json::Serializer::with_formatter(&mut counter, formatter);
        serde::Serialize::serialize(&value, &mut serializer)
    };
    if deep.get() {
        counter.over = Some(Over::Depth { limit: MAX_DEPTH });
    }
    match (counter.over, written) {
        (Some(over), _) => {
            if let Some(budget) = &budget {
                budget.over.set(Some(over));
                budget.refused.set(true);
            }
            Err(over)
        }
        (None, Ok(())) => Ok(Some(counter.bytes)),
        (None, Err(_)) => Ok(None),
    }
}

/// `value` as a JSON value, measured first as [`measure`] measures it
/// within `limit` bytes, so the conversion cannot pass a limit of the run
/// or overflow the stack. `Err` is the limit it passed, and `Ok(Err(text))`
/// says why JSON cannot hold the value, such as a function. Every
/// conversion of a run's value to JSON goes through here or [`encode`].
pub(crate) fn converted(
    value: Value,
    limit: usize,
) -> Result<Result<serde_json::Value, String>, Over> {
    measure(value, limit)?;
    Ok(value.to_json_value().map_err(|error| error.to_string()))
}

/// [`converted`] with no byte limit of its own, for a builtin, whose
/// refusal ends the run.
pub(crate) fn json_value(value: Value) -> starlark::Result<Result<serde_json::Value, String>> {
    converted(value, usize::MAX).map_err(|over| starlark::Error::new_other(Refused(over)))
}

/// `value` as compact JSON text, refused as [`measure`] refuses, for
/// `json.encode`.
pub(crate) fn encode(value: Value) -> starlark::Result<String> {
    measure(value, usize::MAX).map_err(|over| starlark::Error::new_other(Refused(over)))?;
    value
        .to_json()
        .map_err(|error| starlark::Error::new_other(Unencodable(error.to_string())))
}

/// A value whose JSON passed a limit of the run.
#[derive(Debug, thiserror::Error)]
#[error("{}", over_text(*.0))]
pub(crate) struct Refused(pub(crate) Over);

/// A value JSON cannot hold, such as a function.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Unencodable(String);

/// What a refusal of `over` says, before the run replaces it with its own.
fn over_text(over: Over) -> String {
    match over {
        Over::Output { bytes, limit } => {
            format!("the value's JSON passed {bytes} bytes, over its limit of {limit} bytes")
        }
        Over::Memory => "the value's JSON would pass the plugin code's memory limit".to_owned(),
        Over::Deadline => "the plugin code ran past its deadline or its ceiling".to_owned(),
        Over::Depth { limit } => format!("the value nests more than {limit} levels deep"),
    }
}
