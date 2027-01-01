//! Comparing working-tree entries against `HEAD`'s tree from index tree rows.

use std::collections::{HashMap, HashSet};

use board_index::{IndexError, Writer};
use board_model::{Change, ObjectId};
use board_tree::{Entry, TreeRow};

/// The blob each path has in `HEAD`'s tree, read as a run needs it.
pub(in super::super) enum Heads<'w> {
    /// Every file, listed at once.
    Listed(HashMap<String, Option<ObjectId>>),
    /// Read from the index's tree rows, one path at a time.
    Trees {
        writer: &'w Writer,
        root: Option<ObjectId>,
        rows: HashMap<ObjectId, HashMap<String, (u32, ObjectId)>>,
    },
}

impl Heads<'_> {
    /// Whether `HEAD`'s tree holds `own` at the `/`-separated `path`: a
    /// file or symlink with that blob, or a submodule when `own` is `None`.
    pub(in super::super) fn holds(
        &mut self,
        path: &str,
        own: Option<ObjectId>,
    ) -> Result<bool, IndexError> {
        let (writer, root, rows) = match self {
            Self::Listed(files) => return Ok(files.get(path) == Some(&own)),
            Self::Trees { writer, root, rows } => (writer, root, rows),
        };
        let Some(mut tree) = *root else {
            return Ok(false);
        };
        let mut segments = path.split('/').peekable();
        while let Some(segment) = segments.next() {
            let Some((mode, object)) = named(writer, rows, tree)?.get(segment).copied() else {
                return Ok(false);
            };
            match (mode == TreeRow::TREE_MODE, segments.peek().is_some()) {
                (true, true) => tree = object,
                (false, false) if mode == SUBMODULE_MODE => return Ok(own.is_none()),
                (false, false) => return Ok(own == Some(object)),
                _ => return Ok(false),
            }
        }
        Ok(false)
    }
}

/// Each path whose `change` a run sets again without deciding it.
pub(in super::super) type Flipped = Vec<(String, Change)>;

/// git's mode for a submodule.
const SUBMODULE_MODE: u32 = 0o160_000;

/// The rows of `tree` by name, as the index's `files` names them, read once.
fn named<'r>(
    writer: &Writer,
    rows: &'r mut HashMap<ObjectId, HashMap<String, (u32, ObjectId)>>,
    tree: ObjectId,
) -> Result<&'r HashMap<String, (u32, ObjectId)>, IndexError> {
    Ok(match rows.entry(tree) {
        std::collections::hash_map::Entry::Occupied(held) => held.into_mut(),
        std::collections::hash_map::Entry::Vacant(vacant) => {
            let read = writer.tree(tree)?.unwrap_or_default();
            let by_name = (read.into_iter())
                .map(|row| {
                    let name = String::from_utf8_lossy(&row.name).into_owned();
                    (name, (row.mode, row.object))
                })
                .collect();
            vacant.insert(by_name)
        }
    })
}

/// Each `/`-separated path whose entry differs between the trees `old` and
/// `new`, read from the index's tree rows, or `None` when it does not hold
/// one of them.
pub(super) fn head_changes(
    writer: &Writer,
    (old, new): (Option<ObjectId>, Option<ObjectId>),
) -> Result<Option<Vec<String>>, IndexError> {
    let mut changes = Vec::new();
    let mut pending = vec![(String::new(), old, new)];
    while let Some((prefix, old, new)) = pending.pop() {
        if old == new {
            continue;
        }
        let mut sides = [HashMap::new(), HashMap::new()];
        for (side, tree) in sides.iter_mut().zip([old, new]) {
            let Some(tree) = tree else { continue };
            let Some(rows) = writer.tree(tree)? else {
                return Ok(None);
            };
            for row in rows {
                let name = String::from_utf8_lossy(&row.name).into_owned();
                side.insert(name, (row.mode, row.object));
            }
        }
        let names: HashSet<&String> = sides[0].keys().chain(sides[1].keys()).collect();
        for name in names {
            let [before, after] = [&sides[0], &sides[1]].map(|side| side.get(name).copied());
            if before == after {
                continue;
            }
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let tree = |side: Option<(u32, ObjectId)>| {
                side.filter(|(mode, _)| *mode == TreeRow::TREE_MODE)
                    .map(|(_, id)| id)
            };
            let [old_tree, new_tree] = [tree(before), tree(after)];
            if old_tree.is_some() || new_tree.is_some() {
                pending.push((path.clone(), old_tree, new_tree));
            }
            if old_tree.is_none() || new_tree.is_none() {
                changes.push(path);
            }
        }
    }
    Ok(Some(changes))
}

/// Whether `entry` is committed: `HEAD` holds its own blob at its path.
/// A symlink is committed when its own blob is.
pub(in super::super) fn change(heads: &mut Heads<'_>, entry: &Entry) -> Result<Change, IndexError> {
    let own = entry.link.as_ref().map(|link| link.blob).or(entry.blob);
    Ok(if heads.holds(&entry.path, own)? {
        Change::Committed
    } else {
        Change::Uncommitted
    })
}
