//! Which records count as given by the owner, and which checks ask.

use super::Observed;
use crate::flow::{self, Kind as CheckKind};

/// Whether `each` counts what the owner gave: a waivable check, an
/// understanding sign-off, a mockups check, or a `records` check whose
/// `where` names `owner_signed`.
pub(super) fn owner_check(each: &flow::Check) -> bool {
    let signed = (each.conditions.as_ref()).is_some_and(|rules| rules.owner_signed == Some(true));
    each.waivable == Some(true)
        || signed
        || matches!(
            each.kind.known(),
            Some(CheckKind::Understood | CheckKind::Mockups)
        )
}

/// Whether owner checks count the answer or decision at `path`: an approved
/// round names it with the digest of its current content, or a signed
/// `changes.approve` followed it. `by.person` and `written_by` are claims
/// any writer can make, so no owner check reads them.
pub(crate) fn owner_gave(observed: &Observed, path: &str) -> bool {
    observed.covered.contains(path)
}

/// What a missing owner check's detail adds when Board could not read the
/// owner's rounds: why, so the reader fixes the board rather than ask again.
pub(crate) fn rounds_unread(observed: &Observed) -> String {
    (observed.covered_unread.as_ref()).map_or_else(String::new, |why| {
        format!("; Board could not read the owner's rounds: {why}")
    })
}
