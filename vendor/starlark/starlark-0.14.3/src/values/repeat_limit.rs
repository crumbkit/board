//! A cap on the bytes one repetition (`*` on a string, bytes, list or
//! tuple) may allocate. Added in the trimmed copy for Board's edges: the
//! heap check in `set_check_cancelled` runs between steps, so one
//! repetition could otherwise allocate hundreds of megabytes first.

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

static MAX_REPEAT_BYTES: AtomicUsize = AtomicUsize::new(usize::MAX);

/// Sets the most bytes one repetition may allocate in this process.
pub fn set_max_repeat_bytes(bytes: usize) {
    MAX_REPEAT_BYTES.store(bytes, Ordering::Relaxed);
}

pub(crate) fn check(unit: usize, count: i32) -> crate::Result<()> {
    let count = count.max(0) as usize;
    crate::values::memory_limit::check(unit.saturating_mul(count));
    let max = MAX_REPEAT_BYTES.load(Ordering::Relaxed);
    if unit.saturating_mul(count) > max {
        return Err(crate::Error::new_other(anyhow::anyhow!(
            "repetition would allocate more than {max} bytes"
        )));
    }
    Ok(())
}
