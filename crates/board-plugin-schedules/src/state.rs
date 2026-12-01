//! A schedule's state at a moment, from its slots, its grace and its runs,
//! and the order rows are listed in. Nothing here reads the board; the
//! state is computed again each time and never stored.

use std::cmp::Ordering;

use schemars::JsonSchema;
use serde::Serialize;

use crate::records::Outcome;
use crate::slots::Slots;

/// One run as `due` reads it: its path, the slot it ran for, when it ran
/// (its `finished`, else its `started`) as seconds and as written, and how
/// it ended.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub(crate) path: String,
    pub(crate) due: i64,
    pub(crate) at: i64,
    pub(crate) when: String,
    pub(crate) outcome: Outcome,
}

// A schedule's state: missed (its latest slot has no run and its grace has
// passed), due (no run yet, grace not passed), ok, or done (a one-shot that
// ran). No doc comment, which would describe the inlined enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(inline)]
pub(crate) enum State {
    Missed,
    Due,
    Ok,
    Done,
}

/// What a schedule is at a moment: its state, its latest slot at or before
/// the moment, and its latest run then.
#[derive(Debug)]
pub(crate) struct Judged<'a> {
    pub(crate) state: State,
    pub(crate) slot: Option<i64>,
    pub(crate) last: Option<&'a Run>,
}

/// The state at `now` of a schedule with `slots`, `grace` seconds and
/// `runs`. Only a run that ran at or before `now` counts. The latest slot
/// counts as run when a run's slot is that slot or a later one, however the
/// run ended. A schedule before its first slot is ok.
pub(crate) fn judge<'a>(slots: &Slots, grace: i64, runs: &'a [Run], now: i64) -> Judged<'a> {
    let seen: Vec<&Run> = runs.iter().filter(|run| run.at <= now).collect();
    let last = (seen.iter().copied())
        .max_by(|one, other| (one.at.cmp(&other.at)).then_with(|| one.path.cmp(&other.path)));
    let slot = slots.latest(now);
    let state = match slot {
        None => State::Ok,
        Some(slot) if seen.iter().any(|run| run.due >= slot) => {
            if slots.one_shot() {
                State::Done
            } else {
                State::Ok
            }
        }
        Some(slot) if now > slot.saturating_add(grace) => State::Missed,
        Some(_) => State::Due,
    };
    Judged { state, slot, last }
}

/// Where a row is listed: rows that report a problem (a degraded schedule,
/// then a missed one) first, then rows that report a warning (due, or a run
/// that cannot be read), then the rest; within each, by state, then by
/// name.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) state: Option<State>,
    pub(crate) degraded: bool,
    pub(crate) warned: bool,
    pub(crate) name: String,
}

impl Order {
    fn class(&self) -> u8 {
        if self.degraded || self.state == Some(State::Missed) {
            0
        } else if self.warned || self.state == Some(State::Due) {
            1
        } else {
            2
        }
    }
}

impl Ord for Order {
    fn cmp(&self, other: &Self) -> Ordering {
        // A degraded row has no state, and `None` sorts before every state.
        (self.class(), self.state, &self.name).cmp(&(other.class(), other.state, &other.name))
    }
}

impl PartialOrd for Order {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests;
