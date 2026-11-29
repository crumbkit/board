//! The warning `check` gives for a control Board's index marks
//! `board::ref::unreadable`: a control that is still owed though Board
//! could not read a file it names through a mount, or one whose index is
//! behind because Board now reads where a reference would be and finds
//! nothing there, so that reference dangles.

use board_model::{Code, LogicalPath, Refusal};
use board_ops::{Absent, Host, PluginError, RefsError};
use serde_json::Value;

use super::Warning;
use crate::logical;

/// A warning for each control in `unread`, naming each reference Board
/// could not read and the mount it could not read, when Board names one,
/// or that the reference now dangles, when Board reads where it would be.
/// Board's index codes a control `board::ref::unreadable` only when each of
/// its failing references was unreadable when the index was built.
pub(super) fn unreadable_controls(
    host: &dyn Host,
    unread: &[(String, Value)],
) -> Result<Vec<Warning>, PluginError> {
    if unread.is_empty() {
        return Ok(Vec::new());
    }
    let paths = (unread.iter())
        .map(|(control, _)| logical(control))
        .collect::<Result<Vec<LogicalPath>, PluginError>>()?;
    let refused = |error: &RefsError| PluginError::board_refused("rules", "refs", &error.refusal());
    let answers = host
        .refs(&paths, Absent::Refuse, &[])
        .map_err(|e| refused(&e))?;
    let mut warnings = Vec::new();
    for ((control, _), answer) in unread.iter().zip(answers) {
        let report = answer.map_err(|e| refused(&e))?;
        let targets: Vec<LogicalPath> = (report.from.iter())
            .filter(|outgoing| outgoing.location.is_none())
            .map(|outgoing| outgoing.target.clone())
            .collect();
        let named: Vec<(String, TargetState)> = (targets.iter().map(ToString::to_string))
            .zip(mounts(host, &targets))
            .collect();
        warnings.push(Warning {
            code: Code::RefUnreadable.as_str().to_owned(),
            detail: unread_detail(control, &named),
        });
    }
    Ok(warnings)
}

/// Where a target of a control marked `board::ref::unreadable` stands, as
/// a `refs` of the target now tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TargetState {
    /// Board could not open the mount at this path, or lacks its commit,
    /// on the way to the target.
    Mount(String),
    /// Board reads where the target would be and finds nothing, so the
    /// reference dangles and the index is behind.
    Gone,
    /// The target reads, its refusal names no mount, or `refs` refused.
    Unknown,
}

/// For each of `targets`, where it stands, as a `refs` of the targets
/// tells it; each is unknown when that call refuses.
fn mounts(host: &dyn Host, targets: &[LogicalPath]) -> Vec<TargetState> {
    if targets.is_empty() {
        return Vec::new();
    }
    let Ok(answers) = host.refs(targets, Absent::Refuse, &[]) else {
        return vec![TargetState::Unknown; targets.len()];
    };
    (answers.into_iter())
        .map(|answer| match answer {
            Ok(_) => TargetState::Unknown,
            Err(error) => target_state(&error.refusal()),
        })
        .collect()
}

/// Where a target stands, given the refusal a `refs` of it gave.
pub(crate) fn target_state(refusal: &Refusal) -> TargetState {
    let code = refusal.code.as_str();
    if [Code::PathNotFound.as_str(), Code::RefDangling.as_str()].contains(&code) {
        return TargetState::Gone;
    }
    let mount_codes = [
        Code::MountRepoMissing.as_str(),
        Code::MountCommitMissing.as_str(),
    ];
    let mount = (mount_codes.contains(&code))
        .then(|| refusal.fields.get("path")?.as_str())
        .flatten();
    mount.map_or(TargetState::Unknown, |mount| {
        TargetState::Mount(mount.to_owned())
    })
}

/// What the warning for `control` says, given each reference it could not
/// read and where it stands.
pub(crate) fn unread_detail(control: &str, targets: &[(String, TargetState)]) -> String {
    if targets.is_empty() {
        return format!(
            "Board's index marks the control {control} board::ref::unreadable, but each \
             reference it names reads now, so it is still owed; do not delete it; run `board \
             check {control}`, then run the check again"
        );
    }
    let (gone, others): (Vec<_>, Vec<_>) =
        (targets.iter()).partition(|(_, state)| *state == TargetState::Gone);
    let names = |targets: &[&(String, TargetState)]| {
        (targets.iter())
            .map(|(target, _)| target.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if gone.is_empty() {
        return format!(
            "the control {control} names {} through a mount Board could not read, so it is \
             still owed; do not delete it; run the check again, and if it still fails, {}",
            names(&others),
            repair(control, &others)
        );
    }
    let (dangles, dangling) = if gone.len() == 1 {
        ("the reference dangles", "the dangling reference")
    } else {
        ("the references dangle", "the dangling references")
    };
    let also = if others.is_empty() {
        String::new()
    } else {
        let (it, keep) = if others.len() == 1 {
            ("it", "keep that reference")
        } else {
            ("them", "keep those references")
        };
        format!(
            "; the control also names {} through a mount Board could not read, which is not \
             known to be broken, so the control is still owed for {it}; {keep}, and if the \
             check still fails, {}",
            names(&others),
            repair(control, &others)
        )
    };
    format!(
        "Board's index marks the control {control} board::ref::unreadable, but Board now reads \
         where {} would be and finds nothing, so the index is behind and {dangles}; run `board \
         check {control}`, which names {dangling}, then run the check again{also}",
        names(&gone)
    )
}

/// How to repair the mounts on the way to `targets`, or to find the path
/// Board could not read when no mount is known.
fn repair(control: &str, targets: &[&(String, TargetState)]) -> String {
    let mut mounts: Vec<&str> = (targets.iter())
        .filter_map(|(_, state)| match state {
            TargetState::Mount(mount) => Some(mount.as_str()),
            TargetState::Gone | TargetState::Unknown => None,
        })
        .collect();
    mounts.sort_unstable();
    mounts.dedup();
    if mounts.is_empty() {
        return format!("run `board check {control}`, which names the path Board could not read");
    }
    let each: Vec<String> = (mounts.iter())
        .map(|mount| format!("`board check {mount}` for the mount at {mount}"))
        .collect();
    format!("run {}, whose hint says how to repair it", each.join(", "))
}
