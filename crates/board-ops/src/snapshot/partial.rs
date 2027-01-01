//! The working tree's decision kept in a slot, and deciding again after a
//! change only the entries the change could alter
//! (docs/architecture/performance/warm/index.md).

use std::collections::{HashMap, HashSet};

use board_index::{Input, Place, Slot, Writer};
use board_model::{Change, Digest, FieldHasher, LogicalPath, ObjectId, Source};
use board_tree::reads::{ANY, changed};
use board_tree::{Crossing, Entry, Listings, Status};

mod heads;
use heads::head_changes;
pub(super) use heads::{Flipped, Heads, change};

use super::decide::Keep;
use super::{Decisions, Facts, Mounts, Need, is_repo};
use crate::board::Board;
use crate::index::{RefreshError, Refreshed};

/// The read a repo record's decision records: it reads every repo record's
/// `remote`.
pub(super) const REMOTES: &str = "#remotes";

/// The most entries, as a share of all, a run decides again in place of
/// deciding every entry: one in twenty.
const SHARE: usize = 20;

/// What a run knows of the working tree's slot.
pub(super) struct Slotted {
    /// Where the build keeps the board root's decision.
    pub(super) slot: Digest,
    /// Each mount the working tree's decision may cross, because its key
    /// holds that mount's probe.
    pub(super) crossings: HashSet<Crossing>,
    /// Whether the slot already holds this run's tree.
    held: bool,
    /// What the slot holds, when it holds anything and details were loaded.
    pub(super) kept: Option<Slot>,
    /// What the slot holds once it keeps this run's decision.
    pub(super) now: Slot,
    /// The working tree's board, which its kept references name without it.
    pub(super) board: board_model::Board,
}

impl Slotted {
    /// Whether the slot holds this run's tree.
    pub(super) fn held(&self) -> bool {
        self.held
    }
}

/// The digest of `entry` as deciding reads it.
pub(super) fn digest(entry: &Entry) -> String {
    let mut fields = FieldHasher::default();
    listed(entry, &mut fields);
    fields.digest().hex()
}

/// Gives `fields` each field of `entry` as deciding reads it, without its
/// metadata: object ids as their raw bytes, and an absent value as an empty
/// field.
pub(super) fn listed(entry: &Entry, fields: &mut FieldHasher) {
    let Entry {
        path,
        logical,
        blob,
        status,
        stat: _,
        size,
        link,
    } = entry;
    fields.field(path.as_bytes());
    fields.field(logical.as_ref().map_or("", LogicalPath::as_str).as_bytes());
    fields.field(blob.as_ref().map_or(&[], ObjectId::as_bytes));
    fields.field(match status {
        Status::Ok => b"",
        Status::Degraded(code) => code.as_str().as_bytes(),
    });
    match size {
        Some(size) => fields.field(&size.to_le_bytes()),
        None => fields.field(&[]),
    };
    fields.field(link.as_ref().map_or(&[], |link| link.blob.as_bytes()));
    fields.field(
        link.as_ref()
            .map_or("", |link| link.target.as_str())
            .as_bytes(),
    );
}

/// What a run decides again after a change: the paths to decide and those
/// the slot holds that the walk no longer lists.
pub(super) struct Again {
    pub(super) only: HashSet<String>,
    pub(super) removed: Vec<String>,
}

impl Board {
    /// The digest naming this build and board root's working-tree slot.
    pub(super) fn slot_digest(&self) -> Digest {
        let root = self.repository().path().as_os_str().as_encoded_bytes();
        let mut bytes = b"slot\0".to_vec();
        bytes.extend_from_slice(self.decision_build().as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(root);
        Digest::of(&bytes)
    }

    /// The working tree's slot and what it holds, when its decision has a
    /// key ([`Board::worktree_key`]). When `skip_held_details` is true and
    /// the slot already holds this tree's key, skips decoding the stored
    /// slot's directories and formatting the new ones.
    pub(super) fn slotted(
        &self,
        writer: &Writer,
        mounts: &Mounts,
        (entries, listings): (&[Entry], &Listings),
        head: Option<ObjectId>,
        skip_held_details: bool,
    ) -> Result<Option<Slotted>, RefreshError> {
        let Some((key, crossings)) = self.worktree_key(mounts, (entries, listings), head) else {
            return Ok(None);
        };
        let slot = self.slot_digest();
        let key_hex = key.hex();
        let board = board_model::Board {
            repository: self.repository().path().to_path_buf(),
            source: Source::WorkingTree,
        };
        let matched = writer.slot_key(&slot)?.as_deref() == Some(key_hex.as_str());
        if matched && skip_held_details {
            return Ok(Some(Slotted {
                slot,
                crossings,
                held: true,
                kept: None,
                now: Slot {
                    key: key_hex,
                    head,
                    directories: Vec::new(),
                    probes: Vec::new(),
                },
                board,
            }));
        }
        let Some(probes) = mounts.worktree_probes() else {
            return Ok(None);
        };
        let seen = listings.seen_directories();
        let directories = (seen.into_iter())
            .map(|(path, submodule)| {
                let kind = if submodule { "s:" } else { "d:" };
                format!("{kind}{}", path.to_string_lossy())
            })
            .collect();
        let now = Slot {
            key: key_hex,
            head,
            directories,
            probes: (probes.into_iter())
                .map(|(path, probe)| (path, probe.hex()))
                .collect(),
        };
        let kept = writer.slot(&slot)?;
        let same_key = kept.as_ref().is_some_and(|kept| kept.key == now.key);
        Ok(Some(Slotted {
            slot,
            crossings,
            held: same_key,
            kept,
            now,
            board,
        }))
    }

    /// What to decide again after a change: each entry that changed, was
    /// added, is a pointer whose probe changed, or read a name a change
    /// touched. `None` when every entry is
    /// decided: the slot holds nothing, two entries share
    /// a path, the configuration changed, or more than one entry in
    /// [`SHARE`] would be decided.
    pub(super) fn again(
        writer: &Writer,
        slotted: &Slotted,
        entries: &[Entry],
        facts: &Facts,
    ) -> Result<Option<Again>, RefreshError> {
        let Some(kept) = slotted.kept.as_ref() else {
            return Ok(None);
        };
        let inputs = writer.inputs(&slotted.slot)?;
        if inputs.is_empty() {
            return Ok(None);
        }
        let mut old: HashMap<&str, &Input> = (inputs.iter())
            .map(|input| (input.path.as_str(), input))
            .collect();
        let mut touched: HashSet<String> = HashSet::new();
        let mut only = HashSet::new();
        let mut paths = HashSet::new();
        let touch = |touched: &mut HashSet<String>, path: &str, was: Option<&Input>| {
            touched.extend(changed(path));
            if was.is_some_and(|was| was.reads.iter().any(|read| read == REMOTES)) {
                touched.insert(REMOTES.to_owned());
            }
        };
        for entry in entries {
            let path = entry.path.as_str();
            if !paths.insert(path) {
                return Ok(None);
            }
            let was = old.remove(path);
            if was.is_some_and(|was| was.entry == digest(entry)) {
                continue;
            }
            // The configuration's `types` may type any entry anew.
            if path == crate::id::CONFIG_FILE {
                return Ok(None);
            }
            touch(&mut touched, path, was);
            if is_repo(facts, path) {
                touched.insert(REMOTES.to_owned());
            }
            only.insert(entry.path.clone());
        }
        let removed: Vec<String> = old.keys().map(|path| (*path).to_owned()).collect();
        for (path, was) in old {
            touch(&mut touched, path, Some(was));
        }
        let [before, after] = [&kept.directories, &slotted.now.directories]
            .map(|directories| directories.iter().collect::<HashSet<_>>());
        for directory in before.symmetric_difference(&after) {
            touched.extend(changed(directory.get(2..).unwrap_or_default()));
        }
        let [before, after] =
            [&kept.probes, &slotted.now.probes].map(|probes| probes.iter().collect::<HashSet<_>>());
        // A pointer whose probe changed is decided again itself, because a
        // decision that stops at a cycle reads no name.
        for (path, _) in before.symmetric_difference(&after) {
            touched.extend(changed(path));
            if paths.contains(path.as_str()) {
                only.insert(path.clone());
            }
        }
        if !touched.is_empty() {
            for input in &inputs {
                let reads = |read: &String| read == ANY || touched.contains(read);
                if paths.contains(input.path.as_str()) && input.reads.iter().any(reads) {
                    only.insert(input.path.clone());
                }
            }
        }
        if only.len() * SHARE > entries.len() {
            return Ok(None);
        }
        Ok(Some(Again { only, removed }))
    }

    /// `HEAD`'s tree read one path at a time, with the `change` of each
    /// entry not in `only` whose `HEAD` blob differs from the slot's
    /// `HEAD`. `None` when the index does not hold the slot's `HEAD` tree.
    pub(super) fn heads<'w>(
        &self,
        writer: &'w Writer,
        (slotted, head): (&Slotted, Option<ObjectId>),
        (entries, only): (&[Entry], &HashSet<String>),
        work: &mut Refreshed,
    ) -> Result<Option<(Heads<'w>, Flipped)>, RefreshError> {
        let _timed = self.timed("snapshot.head");
        if let Some(root) = head {
            self.store_head(writer, root, &mut work.trees)?;
        }
        let old = slotted.kept.as_ref().and_then(|kept| kept.head);
        let Some(changes) = head_changes(writer, (old, head))? else {
            return Ok(None);
        };
        let mut heads = Heads::Trees {
            writer,
            root: head,
            rows: HashMap::new(),
        };
        let by_path: HashMap<&str, &Entry> = (entries.iter())
            .map(|entry| (entry.path.as_str(), entry))
            .collect();
        let mut flipped = Vec::new();
        for path in changes.iter().filter(|path| !only.contains(*path)) {
            let Some(entry) = by_path.get(path.as_str()) else {
                continue;
            };
            flipped.push((path.clone(), change(&mut heads, entry)?));
        }
        Ok(Some((heads, flipped)))
    }

    /// Keeps in the slot what this run decided: in place of the rows and
    /// inputs of `gone` when given, else in place of all, with the `change`
    /// of each of `flipped`. Kept rows leave `decided`'s rows, as the views
    /// read them from the index.
    pub(super) fn keep_slot(
        writer: &Writer,
        (slotted, gone): (&Slotted, Option<&[&str]>),
        (inputs, flipped): (&[Input], &[(String, Change)]),
        decided: &mut Decisions,
    ) -> Result<(), RefreshError> {
        let slot = &slotted.slot;
        writer.forget(slot, gone)?;
        let details = decided.checked.iter().map(crate::check::to_kept);
        let place = Place::WorkingTree;
        writer.put_decision(slot, place, decided.resolved.iter().zip(details))?;
        let references = decided.references.iter();
        let each = references.map(|referenced| (&referenced.path[..], &referenced.reached));
        writer.put_references(slot, &slotted.board, each)?;
        writer.put_inputs(slot, inputs)?;
        for (path, change) in flipped {
            writer.set_change(slot, path, *change)?;
        }
        writer.put_slot(slot, &slotted.now, slotted.kept.is_some())?;
        decided.resolved.clear();
        writer.reach(&Source::WorkingTree, Some(slot), None)?;
        Ok(())
    }

    /// Replaces what `decided` reports of the working tree with every row
    /// and reference the slot keeps that `keep` admits, as `need` reports a
    /// tree the slot holds, when it reports kept rows.
    pub(super) fn report_slot(
        writer: &Writer,
        slotted: &Slotted,
        need: Need,
        decided: &mut Decisions,
        keep: Keep<'_>,
    ) -> Result<(), RefreshError> {
        if !need.reports_kept() {
            return Ok(());
        }
        decided.checked.clear();
        decided.references.clear();
        let kept = (&slotted.board, &slotted.slot);
        Ok(decided.read_kept(writer, kept, need, keep)?)
    }

    /// Reports what [`Board::keep_slot`] would keep in the slot and
    /// [`Board::report_slot`] then report, without writing it: the slot's
    /// rows and references other than those of `gone`, each of `flipped`
    /// with its `change` set, and what `decided` decided now, in path
    /// order, those `keep` admits.
    pub(super) fn unkept_slot(
        writer: &Writer,
        (slotted, gone, flipped): (&Slotted, &[&str], &[(String, Change)]),
        need: Need,
        decided: &mut Decisions,
        keep: &dyn Fn(&str, Option<&LogicalPath>) -> bool,
    ) -> Result<(), RefreshError> {
        let gone: HashSet<&str> = gone.iter().copied().collect();
        let flipped: HashMap<&str, Change> = (flipped.iter())
            .map(|(path, change)| (path.as_str(), *change))
            .collect();
        let checked = std::mem::take(&mut decided.checked);
        let references = std::mem::take(&mut decided.references);
        let kept =
            |path: &str, logical: Option<&LogicalPath>| !gone.contains(path) && keep(path, logical);
        let slot = (&slotted.board, &slotted.slot);
        decided.read_kept(writer, slot, need, Some(&kept))?;
        for row in &mut decided.checked {
            if let Some(change) = flipped.get(row.path.as_str()) {
                row.change = *change;
            }
        }
        let now = checked.into_iter();
        (decided.checked).extend(now.filter(|row| keep(&row.path, row.logical.as_ref())));
        decided.checked.sort_by(|a, b| a.path.cmp(&b.path));
        if need.refs_kept() {
            let made = references.into_iter();
            (decided.references)
                .extend(made.filter(|made| keep(&made.path, made.logical.as_ref())));
            decided.references.sort_by(|a, b| a.path.cmp(&b.path));
        }
        Ok(())
    }
}
