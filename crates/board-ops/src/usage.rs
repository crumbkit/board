//! What a run adds to its usage-log line (docs/architecture/usage-log.md):
//! how long it waited for the index's write lock, and why its index was in
//! memory. Each is a number or one of Board's constant labels, never a path
//! or a value from the board. Without a started log both do nothing.

use std::time::Duration;

use board_index::Fallback;
use crumbkit_usage::{Extension, Facts, Key, Label};

/// The fact naming each reason this run's index was in memory.
const INDEX_FALLBACK: Key = Key::new("index_fallback");

const BUSY: Label = Label::new("busy");
const NO_CACHE: Label = Label::new("no_cache");
const UNUSABLE: Label = Label::new("unusable");

/// The label the usage log writes for `fallback`.
const fn label(fallback: Fallback) -> Label {
    match fallback {
        Fallback::Busy => BUSY,
        Fallback::NoCache => NO_CACHE,
        Fallback::Unusable => UNUSABLE,
    }
}

/// Each reason this run's index was in memory, once, in the order met.
#[derive(Default)]
struct Usage {
    fallbacks: Vec<Fallback>,
}

impl Extension for Usage {
    fn write(&self, facts: &mut Facts) {
        for fallback in &self.fallbacks {
            facts.label(INDEX_FALLBACK, label(*fallback));
        }
    }
}

/// Adds `time`, a wait for the index's write lock, to the line's `lock_ms`.
pub(crate) fn lock_waited(time: Duration) {
    crumbkit_usage::lock_waited(time);
}

/// Records that this run's index was in memory because of `fallback`.
pub(crate) fn fell_back(fallback: Fallback) {
    crumbkit_usage::extend(|usage: &mut Usage| {
        if !usage.fallbacks.contains(&fallback) {
            usage.fallbacks.push(fallback);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_fallback_writes_its_own_label() {
        let labels = [Fallback::Busy, Fallback::NoCache, Fallback::Unusable].map(label);
        assert_eq!(labels, [BUSY, NO_CACHE, UNUSABLE]);
        assert_eq!(NO_CACHE, Label::new("no_cache"));
    }
}
