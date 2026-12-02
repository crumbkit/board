//! `changes round --unsigned true`: the attached answers and decisions of
//! this board's open changes that no signature covers, which the asker
//! builds the next round from. It writes nothing, and lists no change
//! whose holding board's signed rounds are off, since those need no round.

use std::collections::BTreeSet;

use board_ops::{Host, PluginError};

use super::{Output, Rounds, Unsigned, UnsignedChange, attached_records, candidates, signed};
use crate::board::{readable, rows, text};
use crate::change::{change_types, parsed};
use crate::gates::Observed;
use crate::records::Kind;

/// Each open change of this board with its attached answers and decisions
/// that no approved round names with their current content, leaving out
/// changes with none. A signed `changes.approve` covers no answer, so an
/// answer it followed is listed until a round covers it.
pub(super) fn list(host: &dyn Host) -> Result<Output, PluginError> {
    let sql = format!(
        "SELECT logical, code, body FROM records WHERE type IN ({}) \
         AND json_extract(body, '$.phase') NOT IN ('done', 'dropped') ORDER BY logical",
        change_types()
    );
    let root = super::host_root(host)?;
    let unread = |why: String| {
        crate::refusal(
            "changes::round::unread",
            format!("Board could not read the owner's rounds: {why}"),
            [("path", serde_json::json!("/effects/answered"))],
        )
    };
    let rounds = Rounds::read(host).map_err(unread)?;
    // Each change is judged with the setting of the board that holds it, as
    // the gates judge it: a mounted change of a listed board needs a round.
    let own = crate::signed_rounds::own(host);
    let mut changes = Vec::new();
    for row in rows(host, &sql)? {
        let change = (readable(row.get(1))).then(|| parsed(row.get(2))).flatten();
        let (Some(path), Some(change)) = (text(row.first()), change) else {
            continue;
        };
        if !crate::signed_rounds::held(host, &own, path)?.on {
            continue;
        }
        let records = attached_records(host, path)?;
        let observed = Observed::new(path, change, Kind::Build, records);
        let found = candidates(&observed.records, &observed.accepted);
        let covered = signed(host, &root, &observed.records, &observed.accepted, &rounds);
        let signed: BTreeSet<String> = covered.paths;
        let left: Vec<String> = (found.iter())
            .map(|(each, _)| (*each).to_owned())
            .filter(|each| !signed.contains(each))
            .collect();
        if !left.is_empty() {
            changes.push(UnsignedChange {
                change: path.to_owned(),
                records: left,
            });
        }
    }
    Ok(Output {
        at: None,
        effect: None,
        state: None,
        items: Vec::new(),
        // A board that is off and holds no change that needs a round lists
        // no board at all.
        unsigned: Some(if changes.is_empty() && !own.on {
            Vec::new()
        } else {
            vec![Unsigned {
                board: root,
                changes,
            }]
        }),
        not_required: Vec::new(),
    })
}
