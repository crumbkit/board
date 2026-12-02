//! The rows `check` measured, which it marks with the rules they shadow and
//! from which it decides whether the check passed.

use super::{Checked, Pinned, contains, patterns, trees};
use crate::index;
use crate::zero;

/// The measured rows of `check`, each of which names the repository's rule
/// its board rule hides.
pub(super) struct Rows<'a> {
    pub(super) budgets: &'a mut [Checked],
    pub(super) versions: &'a mut [Pinned],
    pub(super) zeros: &'a mut [zero::Zeroed],
    pub(super) patterns: &'a mut [patterns::Patterned],
    pub(super) trees: &'a mut [trees::Treed],
    pub(super) contains: &'a mut [contains::Contained],
}

impl Rows<'_> {
    /// Whether every budget is met, no pin is behind, every file was read,
    /// every zero rule's measures are 0, no pattern matched, no tree or
    /// exists rule found anything and no contains rule lacks or misses.
    pub(super) fn passed(&self) -> bool {
        self.budgets.iter().all(Checked::passed)
            && (self.versions.iter())
                .all(|item| item.behind.is_empty() && item.unreadable.is_empty())
            && (self.zeros.iter()).all(zero::Zeroed::passed)
            && (self.patterns.iter()).all(patterns::Patterned::passed)
            && (self.trees.iter()).all(trees::Treed::passed)
            && (self.contains.iter()).all(contains::Contained::passed)
    }

    /// Sets each row's `shadows` to the repository's rule its rule hides.
    pub(super) fn name_shadows(&mut self, mounted: &index::Own) {
        let rows = (self.budgets.iter_mut())
            .map(|row| (&row.rule, &mut row.shadows))
            .chain((self.versions.iter_mut()).map(|row| (&row.rule, &mut row.shadows)))
            .chain((self.zeros.iter_mut()).map(|row| (&row.rule, &mut row.shadows)))
            .chain((self.patterns.iter_mut()).map(|row| (&row.rule, &mut row.shadows)))
            .chain((self.trees.iter_mut()).map(|row| (&row.rule, &mut row.shadows)))
            .chain((self.contains.iter_mut()).map(|row| (&row.rule, &mut row.shadows)));
        for (rule, shadows) in rows {
            *shadows = mounted.shadowed(rule);
        }
    }
}
