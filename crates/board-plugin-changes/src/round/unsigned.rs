//! `changes round --unsigned true`: the attached answers and decisions of
//! this board's open changes that no signature covers, which the asker
//! builds the next round from. It writes nothing.

use std::collections::BTreeSet;

use board_ops::{Host, PluginError};

use super::{
    Output, Rounds, Unsigned, UnsignedChange, approved, attached_records, candidates, signed,
};
use crate::board::{readable, rows, text};
use crate::change::{change_types, parsed, revisions};
use crate::gates::Observed;
use crate::records::Kind;

/// Each open change of this board with its attached answers and decisions
/// that no approved round names with their current content and no signed
/// `changes.approve` followed, leaving out changes with none.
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
    let mut changes = Vec::new();
    for row in rows(host, &sql)? {
        let change = (readable(row.get(1))).then(|| parsed(row.get(2))).flatten();
        let (Some(path), Some(change)) = (text(row.first()), change) else {
            continue;
        };
        let records = attached_records(host, path)?;
        let mut observed = Observed::new(path, change, Kind::Build, records);
        observed.revisions = revisions(host, path)
            .map_err(|refusal| format!("{} {}", refusal.code.as_str(), refusal.message));
        observed.approval = crate::approve::approval(host, &observed)?;
        let found = candidates(&observed.records, &observed.accepted);
        let covered = signed(host, &root, &observed.records, &observed.accepted, &rounds);
        let mut signed: BTreeSet<String> = covered.paths;
        signed.extend(approved(&observed.approval).map(|(answer, _)| answer));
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
        unsigned: Some(vec![Unsigned {
            board: root,
            changes,
        }]),
    })
}
