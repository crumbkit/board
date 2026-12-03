//! A cap on the bytes one evaluation may allocate on this thread. Added in
//! the trimmed copy for Board's edges.
//!
//! The arena charges every value it allocates, dicts and sets charge each
//! inserted entry, and `join`, `replace`, `repr` and `str` check the Rust
//! buffer they build. `split`, `rsplit`, `splitlines`, `sorted`,
//! `reversed`, a string slice with a step and `tuple` of an iterable of
//! unknown length count the Rust buffer they build with [`Held`] while it
//! lives. A charge past the limit unwinds with
//! [`MemoryLimitExceeded`], and `Evaluator::eval_module` and
//! `Evaluator::eval_function` turn that into an error. The evaluator and its
//! heap must be dropped after that error, not reused. This misses Rust
//! allocations made elsewhere, such as the bytecode compiler's own buffers,
//! which a source-size limit bounds instead. It needs `panic = "unwind"`.
//!
//! `repr`, `str`, `Display`, `Debug` and hashing also count the levels they
//! descend into a value. Past the limit [`set_depth_limit`] sets, hashing
//! returns an error and the others unwind with [`DepthLimitExceeded`],
//! which the same two methods turn into an error, so a deeply nested value
//! cannot overflow the stack. `%` and the `'{}'.format` instruction catch
//! the unwind themselves, so their error keeps the span of the instruction.

use std::cell::Cell;
use std::panic;
use std::sync::Once;

/// The payload of the unwind that a charge past the limit starts.
#[derive(Debug, Clone, Copy)]
pub struct MemoryLimitExceeded {
    /// The limit in bytes.
    pub limit: usize,
}

thread_local! {
    static LIMIT: Cell<usize> = const { Cell::new(usize::MAX) };
    static USED: Cell<usize> = const { Cell::new(0) };
}

/// Bytes a dict or set entry is charged, including the index and growth slack.
pub(crate) const ENTRY_BYTES: usize = 48;

/// The payload of the unwind that `repr`, `str`, `Display` or `Debug` of
/// a value nested past the depth limit starts.
#[derive(Debug, Clone, Copy)]
pub struct DepthLimitExceeded {
    /// The most levels a walk into a value may descend.
    pub limit: usize,
}

thread_local! {
    static DEPTH_LIMIT: Cell<usize> = const { Cell::new(usize::MAX) };
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// Keeps the default panic hook quiet for the unwinds this module starts.
fn quiet_hook() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let payload = info.payload();
            if !payload.is::<MemoryLimitExceeded>() && !payload.is::<DepthLimitExceeded>() {
                previous(info);
            }
        }));
    });
}

/// Sets how many levels `repr`, `str`, `Display`, `Debug` and hashing may
/// descend into a value on this thread, so a deeply nested value unwinds
/// before it overflows the stack. `None` removes the limit.
pub fn set_depth_limit(limit: Option<usize>) {
    quiet_hook();
    DEPTH_LIMIT.with(|l| l.set(limit.unwrap_or(usize::MAX)));
    DEPTH.with(|d| d.set(0));
}

/// One level of a walk into a value, left when dropped.
pub(crate) struct Nested;

impl Drop for Nested {
    fn drop(&mut self) {
        DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
    }
}

/// Enters one level of a walk into a value, or the limit it passed.
#[inline]
fn enter() -> Result<Nested, DepthLimitExceeded> {
    let depth = DEPTH.with(|d| {
        let depth = d.get().saturating_add(1);
        d.set(depth);
        depth
    });
    let nested = Nested;
    let limit = DEPTH_LIMIT.with(|l| l.get());
    if depth > limit {
        return Err(DepthLimitExceeded { limit });
    }
    Ok(nested)
}

/// Enters one level of `repr`, `str`, `Display` or `Debug`, unwinding past
/// the depth limit, since they cannot return the error.
#[inline]
pub(crate) fn nest() -> Nested {
    match enter() {
        Ok(nested) => nested,
        Err(exceeded) => panic::panic_any(exceeded),
    }
}

/// Enters one level of hashing, which returns the error past the depth
/// limit.
#[inline]
pub(crate) fn try_nest() -> crate::Result<Nested> {
    enter().map_err(|e| {
        crate::Error::new_other(anyhow::anyhow!("depth limit of {} levels exceeded", e.limit))
    })
}

/// Sets the limit for evaluations on this thread and resets the count.
/// `None` removes the limit.
pub fn set_memory_limit(limit: Option<usize>) {
    quiet_hook();
    LIMIT.with(|l| l.set(limit.unwrap_or(usize::MAX)));
    USED.with(|u| u.set(0));
}

/// Bytes charged on this thread since the limit was last set.
pub fn memory_used() -> usize {
    USED.with(|u| u.get())
}

fn over(bytes: usize) -> Option<usize> {
    let limit = LIMIT.with(|l| l.get());
    (limit != usize::MAX && USED.with(|u| u.get()).saturating_add(bytes) > limit).then_some(limit)
}

/// Counts `bytes`, unwinding first if they would pass the limit.
#[inline]
pub(crate) fn charge(bytes: usize) {
    if let Some(limit) = over(bytes) {
        panic::panic_any(MemoryLimitExceeded { limit });
    }
    USED.with(|u| u.set(u.get().saturating_add(bytes)));
}

/// Unwinds if a temporary Rust buffer of `bytes` would pass the limit.
#[inline]
pub(crate) fn check(bytes: usize) {
    if let Some(limit) = over(bytes) {
        panic::panic_any(MemoryLimitExceeded { limit });
    }
}

/// Bytes of a temporary Rust buffer that a builtin builds before the heap
/// holds its result, such as the slices of a split, counted against the
/// limit until it is dropped.
pub(crate) struct Held(usize);

impl Held {
    pub(crate) const fn new() -> Self {
        Held(0)
    }

    /// Counts the buffer as `bytes` in all from now on, unwinding first if
    /// the growth would pass the limit.
    pub(crate) fn set(&mut self, bytes: usize) {
        if bytes > self.0 {
            charge(bytes - self.0);
        } else {
            USED.with(|u| u.set(u.get().saturating_sub(self.0 - bytes)));
        }
        self.0 = bytes;
    }

    /// The bytes counted.
    pub(crate) fn bytes(&self) -> usize {
        self.0
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.set(0);
    }
}

/// Makes room in `v` for one more item. When `v` is full, it counts the
/// doubled capacity plus `other` bytes in `held` before `v` grows.
pub(crate) fn room<T>(v: &mut Vec<T>, held: &mut Held, other: usize) {
    if v.len() == v.capacity() {
        let capacity = v.capacity().saturating_mul(2).max(4);
        held.set(
            capacity
                .saturating_mul(std::mem::size_of::<T>())
                .saturating_add(other),
        );
        v.reserve_exact(capacity - v.len());
    }
}

/// Collects `items` into a vector whose capacity is counted in `held`
/// before it grows.
pub(crate) fn collect<T>(items: impl IntoIterator<Item = T>, held: &mut Held) -> Vec<T> {
    let mut v = Vec::new();
    for item in items {
        room(&mut v, held, 0);
        v.push(item);
    }
    v
}

/// Runs `f`, turning an unwind from a charge into an error.
pub(crate) fn catch<R>(f: impl FnOnce() -> crate::Result<R>) -> crate::Result<R> {
    match panic::catch_unwind(panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(payload) => match payload.downcast::<MemoryLimitExceeded>() {
            Ok(e) => Err(crate::Error::new_other(anyhow::anyhow!(
                "memory limit of {} bytes exceeded",
                e.limit
            ))),
            Err(payload) => match payload.downcast::<DepthLimitExceeded>() {
                Ok(e) => Err(crate::Error::new_other(anyhow::anyhow!(
                    "depth limit of {} levels exceeded",
                    e.limit
                ))),
                Err(payload) => panic::resume_unwind(payload),
            },
        },
    }
}
