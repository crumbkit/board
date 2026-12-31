//! What one run may spend: the evaluation deadline, the ceiling on the
//! whole call, and the depth of a value Board converts to JSON.
//!
//! [`Runtime::run`](crate::Runtime::run) installs a [`Budget`] on the thread
//! that evaluates. The
//! deadline counts only time spent evaluating: [`paused`] stops the clock
//! while the host answers an ask, since a nested call that commits can take
//! longer than the whole evaluation. The ceiling counts the host's answers
//! too, so code that asks the host many cheap times still ends.
//!
//! [`converted`] walks a value's lists, dicts, tuples, sets and structs on
//! an explicit stack and refuses a value nested more than [`MAX_DEPTH`]
//! levels, so conversion never overflows the call stack. It walks only the
//! values Board converts; starlark's own `str`, `repr`, `json.encode` and
//! hashing still recurse without a limit.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value as Json};
use starlark::values::dict::DictRef;
use starlark::values::list::ListRef;
use starlark::values::set::SetRef;
use starlark::values::structs::StructRef;
use starlark::values::tuple::TupleRef;
use starlark::values::{Heap, UnpackValue, Value};

use crate::limits::Limits;

/// The most levels of lists, dicts, tuples, sets and structs a value Board
/// writes as JSON may nest, the limit `serde_json` applies when it reads
/// JSON, as `json.decode` does.
pub(crate) const MAX_DEPTH: usize = 128;

/// Which of the run's clocks ran out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Late {
    /// Evaluation passed the deadline.
    Deadline,
    /// The whole call, the host's answers included, passed the ceiling.
    Wall,
}

/// The run's deadline clock, its ceiling, and whether [`converted`] refused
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
    /// Whether [`converted`] refused a value, which the run reports in place
    /// of the error that stopped the evaluator.
    deep: Cell<bool>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Budget>>> = const { RefCell::new(None) };
}

impl Budget {
    /// A budget whose deadline clock and ceiling both start now, read
    /// from the clock once so that neither starts ahead of the other.
    pub(crate) fn new(limits: &Limits) -> Rc<Self> {
        let now = Instant::now();
        Rc::new(Self {
            deadline: limits.deadline,
            wall: limits.wall,
            started: now,
            spent: Cell::new(Duration::ZERO),
            since: Cell::new(Some(now)),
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
        self.passed_at(Instant::now())
    }

    /// [`Budget::passed`] at `now`. Both clocks are measured to the same
    /// instant, so a thread paused during the check cannot see the ceiling
    /// pass while the evaluation time is still short of an equal deadline.
    fn passed_at(&self, now: Instant) -> bool {
        if self.late.get().is_some() {
            return true;
        }
        let running =
            (self.since.get()).map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        let late = if self.spent.get() + running >= self.deadline {
            Some(Late::Deadline)
        } else if now.saturating_duration_since(self.started) >= self.wall {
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

    /// Whether [`converted`] refused one of the run's values as too deep.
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

/// A container being converted iteratively to JSON.
enum Frame<'v> {
    Array(Vec<Value<'v>>, Vec<Json>),
    Object(Vec<(String, Value<'v>)>, Map<String, Json>, Option<String>),
}

fn array_frame(mut pending: Vec<Value<'_>>) -> Either<'_> {
    pending.reverse();
    let items = Vec::with_capacity(pending.len());
    Either::Frame(Frame::Array(pending, items))
}

fn object_frame(mut pending: Vec<(String, Value<'_>)>) -> Either<'_> {
    pending.reverse();
    Either::Frame(Frame::Object(pending, Map::new(), None))
}

/// Converts a non-container leaf or opens a container frame, refusing
/// containers nested past [`MAX_DEPTH`] before allocating their entries.
fn step<'v>(
    value: Value<'v>,
    heap: Heap<'v>,
    depth: usize,
) -> Result<Result<Either<'v>, String>, Deep> {
    if let Some(list) = ListRef::from_value(value) {
        check_depth(depth)?;
        return Ok(Ok(array_frame(list.iter().collect())));
    }
    if let Some(tuple) = TupleRef::from_value(value) {
        check_depth(depth)?;
        return Ok(Ok(array_frame(tuple.iter().collect())));
    }
    if SetRef::unpack_value_opt(value).is_some() {
        check_depth(depth)?;
        return Ok(value
            .iterate(heap)
            .map(|iter| array_frame(iter.collect()))
            .map_err(|error| error.to_string()));
    }
    if let Some(dict) = DictRef::from_value(value) {
        check_depth(depth)?;
        let entries: Result<Vec<_>, String> = dict
            .iter()
            .map(|(k, v)| match k.unpack_str() {
                Some(key) => Ok((key.to_owned(), v)),
                None => Err("key must be a string".to_owned()),
            })
            .collect();
        return Ok(entries.map(object_frame));
    }
    if let Some(s) = StructRef::from_value(value) {
        check_depth(depth)?;
        let entries = s.iter().map(|(k, v)| (k.as_str().to_owned(), v)).collect();
        return Ok(Ok(object_frame(entries)));
    }
    Ok(value
        .to_json_value()
        .map(Either::Leaf)
        .map_err(|error| error.to_string()))
}

fn check_depth(depth: usize) -> Result<(), Deep> {
    if depth < MAX_DEPTH {
        return Ok(());
    }
    CURRENT.with(|current| {
        if let Some(budget) = current.borrow().as_ref() {
            budget.deep.set(true);
        }
    });
    Err(Deep { limit: MAX_DEPTH })
}

enum Either<'v> {
    Leaf(Json),
    Frame(Frame<'v>),
}

/// `value` as a JSON value, walked iteratively so deeply nested values
/// cannot overflow the stack. `Err` is the depth refusal, and `Ok(Err(text))`
/// says why JSON cannot hold the value, such as a function.
pub(crate) fn converted<'v>(
    value: Value<'v>,
    heap: Heap<'v>,
) -> Result<Result<Json, String>, Deep> {
    let mut stack: Vec<Frame<'v>> = Vec::new();
    let mut current = match step(value, heap, 0)? {
        Ok(Either::Leaf(json)) => return Ok(Ok(json)),
        Ok(Either::Frame(frame)) => {
            stack.push(frame);
            None
        }
        Err(error) => return Ok(Err(error)),
    };
    loop {
        if let Some(done) = current.take() {
            match stack.last_mut() {
                Some(Frame::Array(_, items)) => items.push(done),
                Some(Frame::Object(_, members, key)) => {
                    members.insert(key.take().expect("object frame holds key"), done);
                }
                None => return Ok(Ok(done)),
            }
        }
        let next = match stack.last_mut() {
            Some(Frame::Array(pending, _)) => pending.pop(),
            Some(Frame::Object(pending, _, key)) => pending.pop().map(|(k, v)| {
                *key = Some(k);
                v
            }),
            None => continue,
        };
        let Some(next) = next else {
            current = match stack.pop().expect("just matched last_mut") {
                Frame::Array(_, items) => Some(Json::Array(items)),
                Frame::Object(_, members, _) => Some(Json::Object(members)),
            };
            continue;
        };
        match step(next, heap, stack.len())? {
            Ok(Either::Leaf(json)) => current = Some(json),
            Ok(Either::Frame(frame)) => stack.push(frame),
            Err(error) => return Ok(Err(error)),
        }
    }
}

/// [`converted`] for a builtin, whose refusal ends the run.
pub(crate) fn json_value<'v>(
    value: Value<'v>,
    heap: Heap<'v>,
) -> starlark::Result<Result<Json, String>> {
    converted(value, heap).map_err(starlark::Error::new_other)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_millis(300);

    /// A budget whose deadline equals its ceiling, as a capability timeout
    /// makes them, started one limit ago, so that a check that read the
    /// real clock in place of the instant it is given would find the
    /// ceiling already passed.
    fn equal_limits() -> (Budget, Instant) {
        let limits = Limits {
            deadline: LIMIT,
            wall: LIMIT,
            ..Limits::default()
        };
        let start = Instant::now()
            .checked_sub(LIMIT)
            .expect("the clock has run for longer than the limit");
        let budget = Budget {
            deadline: limits.deadline,
            wall: limits.wall,
            started: start,
            spent: Cell::new(Duration::ZERO),
            since: Cell::new(Some(start)),
            late: Cell::new(None),
            deep: Cell::new(false),
        };
        (budget, start)
    }

    #[test]
    fn a_run_that_only_evaluated_reaches_an_equal_ceiling_for_its_deadline() {
        let (at, start) = equal_limits();
        assert!(at.passed_at(start + LIMIT));
        assert_eq!(at.late(), Some(Late::Deadline));
        let (after, start) = equal_limits();
        assert!(after.passed_at(start + LIMIT * 2));
        assert_eq!(after.late(), Some(Late::Deadline));
    }

    #[test]
    fn a_run_that_waited_on_the_host_reaches_the_ceiling_before_its_deadline() {
        let (budget, start) = equal_limits();
        budget.since.set(None);
        budget.spent.set(Duration::from_millis(100));
        assert!(budget.passed_at(start + LIMIT));
        assert_eq!(budget.late(), Some(Late::Wall));
    }

    #[test]
    fn a_run_just_short_of_both_limits_is_not_late() {
        let (budget, start) = equal_limits();
        assert!(!budget.passed_at(start + LIMIT.saturating_sub(Duration::from_nanos(1))));
        assert_eq!(budget.late(), None);
    }

    #[test]
    fn a_new_budget_starts_both_clocks_at_one_instant() {
        let budget = Budget::new(&Limits::default());
        assert_eq!(budget.since.get(), Some(budget.started));
    }
}
