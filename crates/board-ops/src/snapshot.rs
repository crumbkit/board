//! One run's decision about every entry (docs/architecture/index.md). A
//! snapshot refreshes the index, walks the boards reachable through mounts,
//! indexing each mounted commit once however many places mount it, decides
//! every entry and commits. What depends only on content comes from the
//! index; whether a reference or pointer resolves depends on the whole tree,
//! so each run decides it again, except for a mounted source whose decision
//! the index keeps under a key of all it depends on
//! (docs/architecture/performance/warm/decisions.md). The index's `entries` and `records` views
//! show what a snapshot decided, so they are read only through one. This
//! snapshot is a decided run over the index; `Repositories::snapshot` is a
//! different thing, a view of the git working tree for resolving paths.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use board_index::{Decided, Index, IndexError, Input, Resolved, Storage, View, Writer};
use board_model::{
    BlobSet, Change, Code, Digest, FieldHasher, Kind, LogicalPath, ObjectId, REPO_TYPE, RecordType,
    Role, Source, Stat,
};
use board_tree::reads::Reads;
use board_tree::{
    Cache, Entry, FsMonitorReply, Held, Listings, Mounted, Place, Probed, Repository, Scopes,
    TreeRow, TreeRows, in_scope,
};

use crate::board::Board;
use crate::check::{CheckError, CheckReport};
use crate::index::{
    Facts, Kept, RefreshError, Refreshed, Run, Validating, facts, plain, unvalidated, validated,
};

mod decide;
mod partial;
mod scoped;

use decide::{Decide, Decisions, Keep, Keys};
pub(crate) use decide::{Referenced, read_type};
use partial::{Again, Heads, REMOTES, Slotted, listed};

/// Every file each source's walk listed, sorted by path: the working tree
/// first, then each mounted commit.
pub(crate) type Walked = Vec<(Source, Vec<Entry>)>;

/// What one run decided about every entry it checked, and the index it
/// committed, whose views can show exactly that.
#[derive(Debug)]
pub(crate) struct Snapshot {
    pub(crate) decided: Decided,
    pub(crate) report: CheckReport,
    /// Every reference each checked record makes, and where it led.
    pub(crate) references: Vec<Referenced>,
    pub(crate) walked: Walked,
    /// The key of each mounted source that was not walked because its
    /// decision is kept, where `refs` looks up a target's kept blob.
    pub(crate) kept: Keys,
}

/// What a snapshot is for, which decides whether it reads decisions the
/// index keeps and what it takes from one it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Need {
    reads_kept: bool,
    from_kept: FromKept,
}

/// What a snapshot takes from a decision the index keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FromKept {
    /// Its rows fill the views.
    Views,
    /// Its rows fill the report.
    Report,
    /// Its rows and references fill the report and the references.
    ReportAndRefs,
}

impl Need {
    /// Views of every entry. A mounted source whose decision the index
    /// keeps is neither walked nor decided, and its kept rows fill the views.
    pub(crate) const VIEW: Self = Self {
        reads_kept: true,
        from_kept: FromKept::Views,
    };
    /// A report only. The working tree's kept decision and each mounted
    /// source whose decision the index keeps and the scope reaches are
    /// neither walked nor decided, and their kept rows in scope fill the
    /// report.
    pub(crate) const CHECK: Self = Self {
        reads_kept: true,
        from_kept: FromKept::Report,
    };
    /// A report and references of every entry. A mounted source whose
    /// decision the index keeps is neither walked nor decided, and its kept
    /// rows and references fill the report and the references.
    pub(crate) const REFS: Self = Self {
        reads_kept: true,
        from_kept: FromKept::ReportAndRefs,
    };

    /// Whether this need reads the decisions the index keeps.
    fn reads_kept(self) -> bool {
        self.reads_kept
    }

    /// Whether this need reports the rows of a decision it reads from the
    /// index.
    fn reports_kept(self) -> bool {
        self.from_kept != FromKept::Views
    }

    /// Whether this need takes the references of a decision it reads from
    /// the index.
    fn refs_kept(self) -> bool {
        self.from_kept == FromKept::ReportAndRefs
    }
}

type DecidedRun = ((CheckReport, Vec<Referenced>, Walked, Keys), Vec<Resolved>);

impl Board {
    /// Decides every entry of the working tree and of each board it mounts,
    /// or only those at or beneath `scope`, after refreshing `index`. An
    /// entry's status is the first problem found: its path, then parsing,
    /// then its schema, validation and references, or for a pointer its
    /// target.
    pub(crate) fn snapshot(
        &self,
        index: Index,
        scope: Option<&LogicalPath>,
        need: Need,
    ) -> Result<Snapshot, CheckError> {
        let _timed = self.timed("snapshot");
        let opened = self.repositories().opened();
        if let Some(scope) = scope {
            let _timed = self.timed("resolve");
            self.repositories()
                .resolve(&Source::WorkingTree, scope)
                .map_err(|source| CheckError::Scope { source })?;
        }
        let ((mut report, references, walked, kept), wrote, writer, entries) =
            self.attempt(index, |writer| self.decide(writer, scope, need))?;
        let timed = self.timed("snapshot.commit");
        let decided = writer.decide(entries)?;
        drop(timed);
        report.work.wrote = wrote;
        report.work.repositories = self.repositories().opened() - opened;
        report.memory = match decided.storage() {
            Storage::Memory(fallback) => Some(*fallback),
            Storage::File(_) => None,
        };
        let work = &report.work;
        let mut trace = self.trace.borrow_mut();
        trace.count("entries", report.entries.len());
        trace.count("hashed", work.hashed);
        trace.count("parsed", work.parsed);
        trace.count("validated", work.validated);
        trace.count("trees", work.trees);
        trace.count("repositories", work.repositories);
        trace.count("pointers_read", work.pointers_read);
        trace.count("kept", work.kept);
        trace.count("walked", work.walked);
        trace.count("decided", work.decided);
        drop(trace);
        Ok(Snapshot {
            decided,
            report,
            references,
            walked,
            kept,
        })
    }

    /// Fills the index's views with what a snapshot decided, for `query`,
    /// the one run that reads them.
    pub(crate) fn view(&self, decided: Decided) -> Result<View, IndexError> {
        let _timed = self.timed("view");
        decided.view()
    }

    /// Each mount in the working tree whose repository holds `directory`
    /// ([`board_tree::Repositories::places`]), its pointers read from the index after a
    /// refresh, which is all this decides.
    pub fn places(
        &self,
        directory: &Path,
        cache: Option<&Path>,
    ) -> Result<Vec<Place>, RefreshError> {
        let index = self.index(cache)?;
        let (places, _, _) = self.transact(index, |writer| {
            let refresh = self.refresh(writer)?;
            let is_pointer = |path: &str| Indexing::is_pointer(&refresh.facts, path);
            let is_repo = |path: &str| is_repo(&refresh.facts, path);
            let places =
                (self.repositories()).places(&refresh.entries, &is_pointer, &is_repo, directory);
            Ok((places, Vec::new()))
        })?;
        Ok(places)
    }

    /// The directory of each repository that a `board/mount/v1` record, or
    /// a `board/repo/v1` record with a `checkout`, in the working tree names
    /// ([`board_tree::Repositories::mounted_repositories`]), its pointers
    /// read from the index after a refresh, which is all this decides.
    pub fn mounted_repositories(&self, cache: Option<&Path>) -> Result<Vec<PathBuf>, RefreshError> {
        let index = self.index(cache)?;
        let (mounted, _, _) = self.transact(index, |writer| {
            let refresh = self.refresh_lazy(writer)?;
            let is_pointer = |path: &str| Indexing::is_pointer(&refresh.facts, path);
            let mounted = (self.repositories()).mounted_repositories(&refresh.entries, &is_pointer);
            Ok((mounted, Vec::new()))
        })?;
        Ok(mounted)
    }

    /// Zero-walk fast path when `git fsmonitor--daemon`, git metadata, `HEAD`,
    /// and mount probes all match the kept slot. Any mount work performed
    /// before falling back is accumulated in `work` so it is never lost.
    fn try_fsmonitor(
        &self,
        writer: &Writer,
        scope: Option<&LogicalPath>,
        need: Need,
        work: &mut Refreshed,
    ) -> Result<Option<DecidedRun>, RefreshError> {
        let (build, slot, repo) = (self.decision_build(), self.slot_digest(), self.repository());
        if build.is_empty() {
            return Ok(None);
        }
        let Some((token, key, sh, stamp, sb)) = writer.fsmonitor(&slot)? else {
            return Ok(None);
        };
        let Some(row) = (sb == build)
            .then(|| writer.slot(&slot))
            .transpose()?
            .flatten()
        else {
            return Ok(None);
        };
        let head = repo.head_tree()?;
        if key != row.key
            || sh != head
            || row.head != head
            || repo.git_stamp().as_deref() != Some(stamp.as_str())
            || !matches!(repo.fsmonitor_query(&token), Some(FsMonitorReply::Clean(_)))
        {
            return Ok(None);
        }
        let timed = self.timed("snapshot.mounts");
        let mut idx = Indexing {
            writer,
            work,
            board: self,
        };
        let pointers = writer.slot_pointers(&slot)?;
        let mounts =
            self.repositories()
                .walk_mounts_held(pointers, &mut idx, (&build, true), scope)?;
        drop(timed);
        let same = mounts.worktree_probes().is_some_and(|p| {
            p.len() == row.probes.len()
                && p.iter()
                    .zip(&row.probes)
                    .all(|((a, b), (c, d))| a == c && b.hex() == *d)
        });
        if !same || mounts.sources.iter().any(|m| m.walked.is_some() && !m.kept) {
            return Ok(None);
        }
        if let Some(scan) = mounts.listed {
            writer.list(scan);
        }
        let _timed = self.timed("snapshot.decide");
        let (mut decided, root, scopes) =
            (Decisions::default(), Source::WorkingTree, &mounts.scopes);
        let in_root = |_: &str, l: Option<&LogicalPath>| in_scope(scopes, &root, l);
        let board = board_model::Board {
            repository: repo.path().to_path_buf(),
            source: Source::WorkingTree,
        };
        decided.read_kept(writer, (&board, &slot), need, scope.map(|_| &in_root as _))?;
        decided
            .keys
            .push((Source::WorkingTree, slot, Some(row.key)));
        writer.reach(&root, Some(&slot), None)?;
        let empty = BlobSet::default();
        Ok(Some(self.finish_decide(
            writer,
            mounts,
            &empty,
            need,
            (decided, *work, Vec::new()),
            None,
        )?))
    }

    /// Runs mounted sources, records mounts, prunes if needed, and packs the snapshot result.
    fn finish_decide(
        &self,
        writer: &Writer,
        mounts: Mounts,
        plain: &BlobSet,
        need: Need,
        (mut decided, mut work, mut walked): (Decisions, Refreshed, Walked),
        save: Option<(&Slotted, Option<ObjectId>, String, String)>,
    ) -> Run<(CheckReport, Vec<Referenced>, Walked, Keys)> {
        for mounted in &mounts.sources {
            let read = (writer, plain, &mounts.scopes, &mounts.cycles);
            self.decide_source(read, mounted, need, (&mut decided, &mut work))?;
        }
        record(&mounts, writer, self.repository())?;
        if let Some((s, head, token, stamp)) = save
            && writer.slot_key(&s.slot)?.as_deref() == Some(s.now.key.as_str())
        {
            let state = (token, s.now.key.clone(), head, stamp, self.decision_build());
            if let Err(err) = writer.put_fsmonitor(&s.slot, &state)
                && !matches!(err, IndexError::Busy { .. })
            {
                return Err(err.into());
            }
        }
        if writer.wrote()? {
            work.pruned = writer.prune_step()?;
        }
        work.decided = decided.decided;
        let report = CheckReport {
            entries: decided.checked,
            work,
            ..CheckReport::default()
        };
        walked.extend(
            (mounts.sources.into_iter())
                .filter_map(|m| Some((Source::Commit(m.commit), m.walked?.0))),
        );
        Ok((
            (report, decided.references, walked, decided.keys),
            decided.resolved,
        ))
    }

    /// Decides each entry, and returns the report, the references, the
    /// files each source's walk listed, the key of each mounted source read
    /// from kept rows, and the rows of `resolved`.
    fn decide(
        &self,
        writer: &Writer,
        scope: Option<&LogicalPath>,
        need: Need,
    ) -> Run<(CheckReport, Vec<Referenced>, Walked, Keys)> {
        let mut pre_work = Refreshed::default();
        if need.reads_kept()
            && let Some(hit) = self.try_fsmonitor(writer, scope, need, &mut pre_work)?
        {
            return Ok(hit);
        }
        let pre_walk = self.repository().fsmonitor_query("").and_then(|r| {
            let (FsMonitorReply::Clean(t) | FsMonitorReply::Dirty(t)) = r;
            Some((t, self.repository().git_stamp()?))
        });
        let mut refresh = self.refresh_lazy(writer)?;
        refresh.work.add(pre_work);
        let timed = self.timed("snapshot.mounts");
        let mounts = self.repositories().walk_mounts(
            &refresh.entries,
            &refresh.facts,
            &mut Indexing {
                writer,
                work: &mut refresh.work,
                board: self,
            },
            (&self.decision_build(), need.reads_kept()),
            scope,
        )?;
        if let Some(scan) = mounts.listed {
            writer.list(scan);
        }
        drop(timed);
        let _timed = self.timed("snapshot.decide");
        // A scoped run computes the slot as an unscoped one does, since the
        // key holds every entry and every mount however far its walk went.
        let slotted = self.slotted(
            writer,
            &mounts,
            (&refresh.entries, &refresh.listings),
            refresh.head,
            need.reads_kept(),
        )?;
        let held = slotted.as_ref().is_some_and(Slotted::held);
        let unkept_mount =
            (mounts.sources.iter()).any(|m| m.walked.is_some() && !(need.reads_kept() && m.kept));
        let need_facts = !(held && need.reads_kept()) || unkept_mount;
        if need_facts {
            self.ensure_facts(writer, &mut refresh)?;
        }
        let (mut decided, root, scopes) =
            (Decisions::default(), Source::WorkingTree, &mounts.scopes);
        let in_root = |_: &str, logical: Option<&LogicalPath>| in_scope(scopes, &root, logical);
        let keep: Keep<'_> = scope.map(|_| &in_root as _);
        let (validating, kept) =
            if let Some(slotted) = slotted.as_ref().filter(|_| held && need.reads_kept()) {
                unvalidated(&refresh.kept, &mut refresh.work);
                decided.read_kept(writer, (&slotted.board, &slotted.slot), need, keep)?;
                writer.reach(&root, Some(&slotted.slot), None)?;
                (None, Some(refresh.kept))
            } else {
                (Some(Validating::new(self.repository(), refresh.kept)), None)
            };
        let mut listings = Some(refresh.listings);
        let plain = if need_facts {
            let walked_facts = (mounts.sources.iter()).filter_map(|m| Some(&m.walked.as_ref()?.1));
            plain(std::iter::once(&refresh.facts).chain(walked_facts))
        } else {
            BlobSet::default()
        };
        if let Some(mut validating) = validating
            && let Some(listings) = listings.take()
        {
            let listed = (
                refresh.entries.as_slice(),
                &mut refresh.facts,
                listings,
                refresh.head,
            );
            let read = (writer, &plain, scopes, &mounts.cycles);
            let (into, deciding) = ((&mut decided, &mut refresh.work), (need, &mut validating));
            if let Some(keep) = keep {
                self.decide_scoped(read, listed, slotted.as_ref(), deciding, into, keep)?;
            } else {
                self.decide_slotted(read, listed, (slotted.as_ref(), held), deciding, into)?;
            }
            validating.finish(&mut refresh.work);
        }
        release((listings, refresh.facts, kept));
        let walked = vec![(Source::WorkingTree, refresh.entries)];
        let save = pre_walk
            .zip(slotted.as_ref())
            .map(|((token, stamp), s)| (s, refresh.head, token, stamp));
        self.finish_decide(
            writer,
            mounts,
            &plain,
            need,
            (decided, refresh.work, walked),
            save,
        )
    }

    /// The key of the working tree's decision and the mounts it may cross
    /// ([`board_tree::Reached::worktree_key`]): it holds every entry the
    /// walk listed as a decision reads it, each directory and submodule the
    /// walk saw, which a resolution can reach though it holds no entry, and
    /// the tree `HEAD` names, which says whether each entry is committed.
    fn worktree_key(
        &self,
        mounts: &Mounts,
        (entries, listings): (&[Entry], &Listings),
        head: Option<ObjectId>,
    ) -> Option<(Digest, HashSet<board_tree::Crossing>)> {
        let fields = |fields: &mut FieldHasher| {
            fields.field(head.as_ref().map_or(&[], ObjectId::as_bytes));
            fields.field(&(entries.len() as u64).to_le_bytes());
            for entry in entries {
                listed(entry, fields);
            }
            listings.hash_seen_directories(fields);
        };
        mounts.worktree_key(&self.decision_build(), self.repository(), fields)
    }

    /// Decides the working tree, and keeps its rows in the slot when they
    /// may be kept: after a change, only the entries the change could alter
    /// when the slot allows ([`Board::again`]), else every entry. A run whose
    /// tree the slot holds (`held`) keeps nothing more.
    fn decide_slotted(
        &self,
        read: (&Writer, &BlobSet, &Scopes, &Cycles),
        (entries, facts, listings, head): (&[Entry], &mut Facts, Listings, Option<ObjectId>),
        (slotted, in_slot): (Option<&Slotted>, bool),
        (need, validating): (Need, &mut Validating<'_>),
        (decided, work): (&mut Decisions, &mut Refreshed),
    ) -> Result<(), RefreshError> {
        let writer = read.0;
        let partial = match slotted.filter(|_| need.reads_kept() && !in_slot) {
            Some(slotted) => Self::again(writer, slotted, entries, facts)?,
            None => None,
        };
        let partial = match (partial, slotted) {
            (Some(again), Some(slotted)) => {
                let heads = self.heads(writer, (slotted, head), (entries, &again.only), work)?;
                heads.map(|(heads, flipped)| (again, heads, flipped, slotted))
            }
            _ => None,
        };
        // A run whose tree the slot holds keeps nothing, so it records no
        // reads.
        let crossings = slotted
            .filter(|_| !in_slot)
            .map(|slotted| &slotted.crossings);
        if let Some((again, mut heads, flipped, slotted)) = partial {
            let Again { only, removed } = again;
            let plan = (Some(&only), crossings, &mut *validating);
            let listed = (entries, &mut *facts, listings, &mut heads);
            let rows = self.decide_worktree(read, listed, plan, decided, work)?;
            if rows.storable {
                let gone: Vec<&str> = (only.iter().chain(&removed)).map(String::as_str).collect();
                let kept = (&rows.inputs[..], &flipped[..]);
                Self::keep_slot(writer, (slotted, Some(&gone)), kept, decided)?;
                Self::report_slot(writer, slotted, need, decided, None)?;
            }
            return Ok(());
        }
        let timed = self.timed("snapshot.head");
        let mut heads = Heads::Listed(self.head(writer, head, &mut work.trees)?);
        drop(timed);
        let listed = (entries, facts, listings, &mut heads);
        let plan = (None, crossings, validating);
        let rows = self.decide_worktree(read, listed, plan, decided, work)?;
        match slotted {
            Some(slotted) if in_slot => {
                decided.resolved.clear();
                writer.reach(&Source::WorkingTree, Some(&slotted.slot), None)?;
            }
            Some(slotted) if rows.storable => {
                let kept = (&rows.inputs[..], &[][..]);
                Self::keep_slot(writer, (slotted, None), kept, decided)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Decides each entry of the working tree in scope into `decided`, or
    /// with `only` each entry it names, checking each record it decides
    /// against its schema first, and says whether the rows may be kept:
    /// nothing failed to read, no two names share a path, no file could not
    /// be read, and each mount the resolutions crossed is among `crossings`.
    /// When the entries `only` names may not be kept, every other entry is
    /// decided too, and the rows are not kept. Only with `crossings` does it
    /// record what each decision read.
    fn decide_worktree(
        &self,
        (writer, plain, scopes, cycles): (&Writer, &BlobSet, &Scopes, &Cycles),
        (entries, facts, listings, heads): (&[Entry], &mut Facts, Listings, &mut Heads<'_>),
        (only, crossings, validating): (
            Option<&HashSet<String>>,
            Option<&HashSet<board_tree::Crossing>>,
            &mut Validating<'_>,
        ),
        decided: &mut Decisions,
        work: &mut Refreshed,
    ) -> Result<Rows, RefreshError> {
        let first = |path: &str| only.is_none_or(|only| only.contains(path));
        validating.validate(writer, facts, &first, &mut work.validated)?;
        let mut known = known(entries, &mut work.hashed);
        let reads = crossings.map(|_| Reads::default());
        let resolver = self.repositories().resolver(&mut known, listings)?;
        // A decision prints no name near a path that names nothing.
        let resolver = resolver.knowing(plain).unranked();
        let mut resolver = match &reads {
            Some(reads) => resolver.reading(Rc::clone(reads)),
            None => resolver,
        };
        let wanted =
            |entry: &&Entry| in_scope(scopes, &Source::WorkingTree, entry.logical.as_ref());
        let whole = entries.iter().all(|entry| wanted(&entry));
        let mut inputs = Vec::new();
        let start = decided.resolved.len();
        let failed = {
            let facts = &*facts;
            let root = self.decider((writer, entries, facts, cycles), &mut resolver);
            for entry in (entries.iter().filter(wanted)).filter(|entry| first(&entry.path)) {
                let reads = reads.as_ref();
                Self::decide_entry(&root, (entry, facts), (heads, reads), decided, &mut inputs)?;
            }
            root.failed.get()
        };
        let crossed = resolver.crossed();
        let held = |crossed: &board_tree::Crossing| crossings.is_some_and(|c| c.contains(crossed));
        // The working tree's key holds no object store, so a file in it
        // that cannot be read keeps nothing.
        let mut storable = keepable(whole && !failed, &decided.resolved[start..])
            == Keepable::Whole
            && crossed.iter().all(held);
        if let Some(only) = only.filter(|_| !storable) {
            let rest = |path: &str| !only.contains(path);
            validating.validate(writer, facts, &rest, &mut work.validated)?;
            let facts = &*facts;
            let root = self.decider((writer, entries, facts, cycles), &mut resolver);
            let rest = |entry: &&Entry| !only.contains(&entry.path);
            for entry in entries.iter().filter(wanted).filter(rest) {
                let reads = reads.as_ref();
                Self::decide_entry(&root, (entry, facts), (heads, reads), decided, &mut inputs)?;
            }
            drop(root);
            decided.sort_from(start);
            storable = false;
        }
        work.pointers_read += resolver.pointers_read();
        Ok(Rows { storable, inputs })
    }

    /// What deciding the working tree's entries reads, resolving through
    /// `resolver`.
    fn decider<'d>(
        &'d self,
        (writer, entries, facts, cycles): (&'d Writer, &'d [Entry], &'d Facts, &'d Cycles),
        resolver: &'d mut board_tree::Resolver<'_, '_>,
    ) -> Decide<'d> {
        Decide {
            board: self,
            mounted: None,
            writer,
            listed: entries,
            facts,
            resolve: RefCell::new(Box::new(move |path: &LogicalPath| resolver.resolve(path))),
            reader: RefCell::new(self.repositories().root().reader()),
            failed: Cell::new(false),
            remotes: OnceCell::new(),
            cycles,
        }
    }

    /// Decides the working tree's `entry` into `decided`. With `reads`, it
    /// records in `inputs` its digest and what its decision read: what
    /// `reads` holds of its resolutions, its schema's path and each
    /// directory above it, and for a repo record every repo record's
    /// `remote`.
    fn decide_entry(
        root: &Decide<'_>,
        (entry, facts): (&Entry, &Facts),
        (heads, reads): (&mut Heads<'_>, Option<&Reads>),
        decided: &mut Decisions,
        inputs: &mut Vec<Input>,
    ) -> Result<(), RefreshError> {
        let change = partial::change(heads, entry)?;
        let logical = entry.logical.clone();
        let Some(reads) = reads else {
            return Ok(decided.push(root, &Source::WorkingTree, entry, logical, change)?);
        };
        reads.borrow_mut().clear();
        decided.push(root, &Source::WorkingTree, entry, logical, change)?;
        let mut names = std::mem::take(&mut *reads.borrow_mut());
        let indexed = facts.get(&entry.path);
        if let Some(schema) = indexed.and_then(crate::index::schema_type) {
            let path = schema.schema_path();
            let above = path.rmatch_indices('/').map(|(at, _)| &path[..at]);
            names.extend(
                std::iter::once(&path[..])
                    .chain(above)
                    .map(board_tree::reads::named),
            );
        }
        if is_repo(facts, &entry.path) {
            names.push(REMOTES.to_owned());
        }
        names.sort_unstable();
        names.dedup();
        inputs.push(Input {
            path: entry.path.clone(),
            entry: partial::digest(entry),
            reads: names,
        });
        Ok(())
    }

    /// Decides each entry of `mounted` in scope into `decided`, and keeps
    /// its rows in the index under its key when they are its whole decision
    /// and nothing failed to read. Rows the index keeps leave `decided`'s
    /// rows, as the views read them from the index. Returns the pointers its
    /// resolver read.
    fn decide_mounted(
        &self,
        (writer, plain, scopes, cycles): (&Writer, &BlobSet, &Scopes, &Cycles),
        mounted: &Mounted<Facts>,
        (entries, facts): &(Vec<Entry>, Facts),
        decided: &mut Decisions,
    ) -> Result<usize, RefreshError> {
        let source = Source::Commit(mounted.commit);
        let repository = self.repositories().open_at(&mounted.repository)?;
        let in_commit = (self.repositories()).in_commit(&repository, mounted.commit)?;
        let mut in_commit = in_commit.knowing(plain).unranked();
        let decide = Decide {
            board: self,
            mounted: Some(mounted),
            writer,
            listed: entries,
            facts,
            resolve: RefCell::new(Box::new(|path: &LogicalPath| in_commit.resolve(path))),
            reader: RefCell::new(self.repositories().root().reader()),
            failed: Cell::new(false),
            remotes: OnceCell::new(),
            cycles,
        };
        let start = decided.resolved.len();
        let checked = decided.checked.len();
        let first_reference = decided.references.len();
        for entry in entries {
            if !in_scope(scopes, &source, entry.logical.as_ref()) {
                continue;
            }
            let logical = entry
                .logical
                .as_ref()
                .and_then(|logical| mounted.display(logical));
            decided.push(&decide, &source, entry, logical, Change::Committed)?;
        }
        let failed = decide.failed.get();
        drop(decide);
        // A mount no probe holds, such as one in a file not listed as a
        // pointer, may change without changing the key.
        let probed =
            (in_commit.crossed().iter()).all(|crossed| mounted.crossings.contains(crossed));
        let rows = &decided.resolved[start..];
        // Rows that hold a file that cannot be read are kept under the key
        // that also holds each object store they read.
        let storable = match keepable(mounted.whole && probed && !failed, rows) {
            Keepable::Whole => mounted.key.as_ref(),
            Keepable::Lacking => mounted.lacking.as_ref(),
            Keepable::Never => None,
        };
        let key = match (mounted.key.as_ref(), storable) {
            (Some(key), _) if mounted.kept => Some(key),
            (Some(_), Some(key)) => {
                let details = decided.checked[checked..].iter().map(crate::check::to_kept);
                let place = board_index::Place::Mount(&mounted.route);
                writer.put_decision(key, place, rows.iter().zip(details))?;
                let references = decided.references[first_reference..].iter();
                let each = references.map(|referenced| (&referenced.path[..], &referenced.reached));
                writer.put_references(key, &decide::board(mounted), each)?;
                Some(key)
            }
            _ => None,
        };
        if key.is_some() {
            decided.resolved.truncate(start);
        }
        writer.reach(&source, key, Some(&mounted.scan))?;
        Ok(in_commit.pointers_read())
    }
}

/// The blob of each file `entries` saw as it is now, so it need not be
/// hashed again; each file it did not see as it is now counts in `hashed`.
fn known<'e>(
    entries: &'e [Entry],
    hashed: &'e mut usize,
) -> impl FnMut(&str, &Stat) -> Option<ObjectId> + 'e {
    let stats: HashMap<&str, (Stat, Option<ObjectId>)> = entries
        .iter()
        .filter_map(|entry| Some((entry.path.as_str(), (entry.stat?, entry.blob))))
        .collect();
    move |path, stat| {
        let seen = stats.get(path).filter(|(seen, _)| seen == stat);
        *hashed += usize::from(seen.is_none());
        seen.and_then(|(_, blob)| *blob)
    }
}

/// Whether a source's decided `rows` may be kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Keepable {
    /// Under the source's key.
    Whole,
    /// Only under a key that also holds each object store the rows read,
    /// as one holds a file that could not be read, which may be read once
    /// a store changes.
    Lacking,
    Never,
}

/// Whether a source's decided `rows` may be kept, given that it was
/// decided whole and nothing failed to read (`whole`). Names that are not
/// UTF-8 can share a path, which the index keeps only once.
fn keepable(whole: bool, rows: &[Resolved]) -> Keepable {
    let mut paths = HashSet::new();
    if !whole || !rows.iter().all(|row| paths.insert(row.path.as_str())) {
        return Keepable::Never;
    }
    let lacks = |row: &Resolved| row.code == Some(Code::RepoUnreadable);
    if rows.iter().any(lacks) {
        Keepable::Lacking
    } else {
        Keepable::Whole
    }
}

/// Drops `value` on a thread of its own, which the process does not wait
/// for: freeing a walk's large maps is work no answer waits on, and at exit
/// the operating system frees what is left. When no thread can be started,
/// it is dropped here.
fn release<T: Send + 'static>(value: T) {
    let _ = std::thread::Builder::new().spawn(move || drop(value));
}

/// Whether the working tree's rows may be kept, and each entry's input.
struct Rows {
    storable: bool,
    inputs: Vec<Input>,
}

/// Every mounted source, with what the index holds about its entries.
type Mounts = board_tree::Reached<Facts>;

/// Each mount pointer that would repeat a board above it, by source and
/// physical path, with that board's route.
type Cycles = HashMap<(Source, String), LogicalPath>;

/// The index as the cache a walk through mounts reads and fills, reading
/// each mounted board's files as its own `types` say.
struct Indexing<'w> {
    writer: &'w Writer,
    work: &'w mut Refreshed,
    board: &'w Board,
}

// A cache read that fails counts as a miss: the index is disposable.
impl Cache for Indexing<'_> {
    type Error = RefreshError;
    type Facts = Facts;

    fn has_tree(&mut self, tree: ObjectId) -> bool {
        self.writer.has_tree(tree).unwrap_or(false)
    }

    fn put_tree(&mut self, tree: &TreeRows) -> Result<(), RefreshError> {
        self.writer.put_tree(tree)?;
        self.work.trees += 1;
        Ok(())
    }

    fn rows(&mut self, tree: ObjectId) -> Option<Vec<TreeRow>> {
        self.writer.tree(tree).ok().flatten()
    }

    fn facts(
        &mut self,
        repository: &Repository,
        source: &Source,
        route: &LogicalPath,
        entries: &[Entry],
    ) -> Result<Facts, RefreshError> {
        // Each walk asks for its facts once.
        self.work.walked += 1;
        let mount = route.as_str();
        let mut kept = Kept::new(self.board.built_in_names().to_vec())
            .with_pack_prefixes(self.board.pack_prefixes(repository.path(), source));
        let types = self
            .board
            .types_listed(repository, source, Some(mount), entries);
        let mut facts = facts(
            self.writer,
            (repository, source, &types),
            entries,
            self.work,
            &mut kept,
        )?;
        let overlay = self.board.config().types.overlay_for_mount(mount);
        let fallback = (!overlay.is_empty()).then_some((self.board.repository(), &overlay));
        validated(
            self.writer,
            repository,
            source,
            &mut facts,
            kept,
            fallback,
            self.work,
        )?;
        Ok(facts)
    }

    fn is_pointer(facts: &Facts, path: &str) -> bool {
        facts.get(path).is_some_and(|indexed| {
            indexed.fact.kind == Kind::Pointer && indexed.fact.code.is_none()
        })
    }

    fn complete(facts: &Facts, entries: &[Entry]) -> bool {
        entries.iter().all(|entry| {
            entry.blob.is_none()
                || Role::of(&entry.path).is_none()
                || facts.contains_key(&entry.path)
        })
    }

    fn pointers(&mut self, scan: &Digest) -> Option<Vec<Held>> {
        self.writer.pointers(scan).ok().flatten()
    }

    fn put_pointers(&mut self, scan: &Digest, held: &[Held]) -> Result<(), RefreshError> {
        Ok(self.writer.put_pointers(scan, held)?)
    }

    fn kept(&mut self, key: &Digest) -> bool {
        self.writer.has_decision(key).unwrap_or(false)
    }

    fn probe(&mut self, stamp: &Digest) -> Option<Result<Probed, Code>> {
        self.writer.probe(stamp).ok().flatten()
    }

    fn put_probe(
        &mut self,
        stamp: &Digest,
        probed: &Result<Probed, Code>,
    ) -> Result<(), RefreshError> {
        Ok(self.writer.put_probe(stamp, probed)?)
    }
}

/// Whether the entry at the physical `path` holds a valid repo record, with
/// a checkout or without.
fn is_repo(facts: &Facts, path: &str) -> bool {
    facts.get(path).is_some_and(|indexed| {
        let fact = &indexed.fact;
        fact.code.is_none() && fact.record_type.as_ref().map(RecordType::as_str) == Some(REPO_TYPE)
    })
}

/// Stores every source, the root's repository first, and every mount.
fn record(mounts: &Mounts, writer: &Writer, root: &Repository) -> Result<(), IndexError> {
    let mut sources = vec![(
        Source::WorkingTree,
        root.head_tree().ok().flatten(),
        root.path(),
    )];
    sources.extend(mounts.sources.iter().map(|mounted| {
        (
            Source::Commit(mounted.commit),
            Some(mounted.root),
            mounted.repository.as_path(),
        )
    }));
    writer.set_mounts(&sources, &mounts.points)
}

#[cfg(test)]
mod tests;
