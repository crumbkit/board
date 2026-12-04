//! A cap on the bytes one evaluation may allocate on this thread. Added in
//! the trimmed copy for Board's edges.
//!
//! The arena charges every value it allocates, dicts and sets charge each
//! inserted entry, and `join`, `replace`, `repr` and `str` check the Rust
//! buffer they build. A charge past the limit unwinds with
//! [`MemoryLimitExceeded`], and `Evaluator::eval_module` and
//! `Evaluator::eval_function` turn that into an error. The evaluator and its
//! heap must be dropped after that error, not reused. This misses Rust
//! allocations made elsewhere, such as the bytecode compiler's own buffers,
//! which a source-size limit bounds instead. It needs `panic = "unwind"`.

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

/// Sets the limit for evaluations on this thread and resets the count.
/// `None` removes the limit.
pub fn set_memory_limit(limit: Option<usize>) {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            if !info.payload().is::<MemoryLimitExceeded>() {
                previous(info);
            }
        }));
    });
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

/// Runs `f`, turning an unwind from a charge into an error.
pub(crate) fn catch<R>(f: impl FnOnce() -> crate::Result<R>) -> crate::Result<R> {
    match panic::catch_unwind(panic::AssertUnwindSafe(f)) {
        Ok(r) => r,
        Err(payload) => match payload.downcast::<MemoryLimitExceeded>() {
            Ok(e) => Err(crate::Error::new_other(anyhow::anyhow!(
                "memory limit of {} bytes exceeded",
                e.limit
            ))),
            Err(payload) => panic::resume_unwind(payload),
        },
    }
}
