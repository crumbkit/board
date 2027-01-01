//! The keys a cache keeps mounted sources' decisions and pointer lists
//! under (docs/architecture/performance/warm/decisions.md).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use board_model::{Code, Digest, FieldHasher, LogicalPath, ObjectId, Source};

use super::{Cache, Crossing, Held, Reached, held, read_mounts, walk};
use crate::git::Repository;
use crate::repositories::Repositories;
use crate::walk::Entry;

/// A mount pointer as probed: what it names, and the repository it opened
/// or why it could not be read.
#[derive(Debug)]
pub(super) struct Probe {
    pub(super) from: Source,
    pub(super) path: String,
    pub(super) repo: String,
    pub(super) commit: ObjectId,
    pub(super) landed: Result<PathBuf, Code>,
}

/// The key of the pointers the tree `root` holds, as `build` lists them.
pub(super) fn scan(build: &str, root: ObjectId) -> Digest {
    hashed(&[b"pointers", build.as_bytes(), root.to_string().as_bytes()])
}

/// The key of the working tree's pointers `held`, as `build` lists them:
/// each one's physical path, logical path and blob.
fn worktree_scan(build: &str, held: &[Held]) -> Digest {
    let mut fields = FieldHasher::default();
    fields.field(b"worktree pointers").field(build.as_bytes());
    for held in held {
        let logical = held.logical.as_str().as_bytes();
        fields.field(held.path.as_bytes()).field(logical);
        fields.field(held.blob.as_bytes());
    }
    fields.digest()
}

/// The key a source's decision or pointer list, keyed `key`, is kept under
/// when a file in it cannot be read: `key` and `objects`, the stamp of its
/// repository's objects taken before it was walked, so a blob that arrives
/// there after that changes it.
pub(super) fn lacking(key: &Digest, objects: &Digest) -> Digest {
    hashed(&[
        b"lacking".as_slice(),
        key.hex().as_bytes(),
        objects.hex().as_bytes(),
    ])
}

/// A mounted source's pointers, and the key of their list.
pub(super) struct Listing<F> {
    pub(super) scan: Digest,
    /// The stamp of its repository's objects, taken before any walk of it
    /// read them, when its list was not kept under `scan` alone.
    pub(super) objects: Option<Digest>,
    /// Its entries and the cache's facts about them, when it was walked.
    pub(super) walked: Option<(Vec<Entry>, F)>,
    pub(super) held: Vec<Held>,
    /// Whether the blob of one of its pointers could not be read.
    pub(super) unread: bool,
}

impl Repositories {
    /// The working tree's pointers `held`, each with the mount it holds:
    /// from the list `cache` keeps under the key of their paths and blobs,
    /// or else read from their files. A list is kept only when every file
    /// still held the blob the walk saw, and with an empty `build` nothing
    /// is kept. Returns the list's key when the cache keeps it.
    pub(super) fn worktree_listing<C: Cache>(
        &self,
        cache: &mut C,
        (build, keeping): (&str, bool),
        mut held: Vec<Held>,
    ) -> Result<(Vec<Held>, Option<Digest>), C::Error> {
        let scan = keeping.then(|| worktree_scan(build, &held));
        if let Some(scan) = scan
            && let Some(kept) = cache.pointers(&scan)
        {
            return Ok((kept, Some(scan)));
        }
        let (unread, changed) = read_mounts(self.root(), &Source::WorkingTree, &mut held);
        let scan = scan.filter(|_| !unread && !changed);
        if let Some(scan) = scan {
            cache.put_pointers(&scan, &held)?;
        }
        Ok((held, scan))
    }

    /// The pointers in the source `commit`, whose tree is `root`, of the
    /// repository at `repository`, from the list `cache` keeps for it, or
    /// else by walking it, keeping the list it found when nothing failed to
    /// read. A list made while a file the repository lacks could not be
    /// read is kept under the key that also holds the repository's objects
    /// ([`lacking`]), stamped before the walk reads them; one made while a
    /// file it holds could not be read is not kept.
    pub(super) fn listing<C: Cache>(
        &self,
        cache: &mut C,
        (build, keeping): (&str, bool),
        (commit, root, repository, route): (ObjectId, ObjectId, &Path, &LogicalPath),
    ) -> Result<Listing<C::Facts>, C::Error> {
        let scan = scan(build, root);
        let mut objects = None;
        if keeping {
            // A kept list holds each pointer's mount, so the repository is
            // opened only to walk the source.
            let mut listed = cache.pointers(&scan).map(|held| (scan, held));
            if listed.is_none() {
                objects = super::probes::objects(repository).map(|fields| hashed(&fields));
                let key = objects.map(|objects| lacking(&scan, &objects));
                listed = key.and_then(|key| Some((key, cache.pointers(&key)?)));
            }
            if let Some((scan, held)) = listed {
                return Ok(Listing {
                    scan,
                    objects,
                    walked: None,
                    held,
                    unread: false,
                });
            }
        }
        let opened = self.open_at(repository)?;
        let (entries, facts, absent) = walk(&opened, commit, root, route, cache)?;
        let mut held = held(&entries, &|path| C::is_pointer(&facts, path));
        let (unread, _) = read_mounts(&opened, &Source::Commit(commit), &mut held);
        let objects = objects.filter(|_| absent);
        let key = if C::complete(&facts, &entries) {
            Some(scan)
        } else {
            objects.map(|objects| lacking(&scan, &objects))
        };
        let key = key.filter(|_| keeping && !unread);
        if let Some(key) = key {
            cache.put_pointers(&key, &held)?;
        }
        Ok(Listing {
            scan: key.unwrap_or(scan),
            objects,
            walked: Some((entries, facts)),
            held,
            unread,
        })
    }
}

impl<F> Reached<F> {
    /// Sets each source's key: the code that decides, its route, and what
    /// deciding it reads wherever it is mounted.
    pub(super) fn key(&mut self, build: &str) {
        let mut closures = HashMap::new();
        let keys: Vec<Option<Digest>> = (self.sources.iter())
            .map(|mounted| {
                let closure = self.closure(mounted.commit, &mut closures)?;
                let route = mounted.route.as_str().as_bytes();
                Some(hashed(&[
                    b"decision",
                    build.as_bytes(),
                    route,
                    closure.hex().as_bytes(),
                ]))
            })
            .collect();
        let crossings: Vec<HashSet<Crossing>> = (self.sources.iter())
            .map(|mounted| self.crossings(mounted.commit))
            .collect();
        for ((mounted, key), crossings) in self.sources.iter_mut().zip(keys).zip(crossings) {
            mounted.key = key;
            mounted.crossings = crossings;
        }
    }

    /// Says whether `cache` keeps each source's decision. One not kept
    /// under its key may be kept under the key that also holds its
    /// repository's objects, as one that lacks a blob is, and then that is
    /// its key.
    pub(super) fn kept<C: Cache>(&mut self, cache: &mut C) {
        for mounted in &mut self.sources {
            let Some(key) = mounted.key else {
                continue;
            };
            mounted.kept = cache.kept(&key);
            if mounted.kept {
                continue;
            }
            mounted.lacking = (mounted.objects).map(|objects| lacking(&key, &objects));
            if mounted.lacking.is_some_and(|lacking| cache.kept(&lacking)) {
                mounted.kept = true;
                mounted.key = mounted.lacking;
            }
        }
    }

    /// Each mount the probes of `commit`'s source and of every source it
    /// opens hold.
    fn crossings(&self, commit: ObjectId) -> HashSet<Crossing> {
        let Some(mounted) = (self.sources.iter()).find(|mounted| mounted.commit == commit) else {
            return HashSet::new();
        };
        let start = (Source::Commit(commit), mounted.repository.clone());
        self.crossings_from(start)
    }

    /// Each mount the probes of the source `from`, read in the repository
    /// at the path beside it, and of every source it opens hold.
    fn crossings_from(&self, from: (Source, PathBuf)) -> HashSet<Crossing> {
        let mut held = HashSet::new();
        let mut pending = vec![from];
        let mut seen = HashSet::new();
        while let Some((from, repository)) = pending.pop() {
            if !seen.insert(from.clone()) {
                continue;
            }
            for probe in self.probes.iter().filter(|probe| probe.from == from) {
                held.insert((repository.clone(), probe.repo.clone(), probe.commit));
                let child = (self.sources.iter()).find(|mounted| mounted.commit == probe.commit);
                if let (Ok(_), Some(child)) = (&probe.landed, child) {
                    let path = child.repository.clone();
                    pending.push((Source::Commit(probe.commit), path));
                }
            }
        }
        held
    }

    /// The key of the working tree's decision, when deciding it reads only
    /// what the key holds: `build`, the code that decides, then the fields
    /// `fields` gives, what the caller knows it reads, then what each of
    /// the working tree's mounts names and reaches, as a mounted source's
    /// key holds it. Also each mount its decision may cross because the key
    /// holds its probe. `None` as for a mounted source, or when `build` is
    /// empty.
    pub fn worktree_key(
        &self,
        build: &str,
        root: &Repository,
        fields: impl FnOnce(&mut FieldHasher),
    ) -> Option<(Digest, HashSet<Crossing>)> {
        if build.is_empty() {
            return None;
        }
        let probed = self.probed(&Source::WorkingTree, &mut HashMap::new())?;
        let mut all = FieldHasher::default();
        all.field(b"worktree").field(build.as_bytes());
        all.field(root.path().as_os_str().as_encoded_bytes());
        fields(&mut all);
        for field in &probed {
            all.field(field);
        }
        let start = (Source::WorkingTree, root.path().to_path_buf());
        Some((all.digest(), self.crossings_from(start)))
    }

    /// What deciding the source of `commit` reads, hashed: its root tree,
    /// the repository it was read from, and for each of its mounts what
    /// the pointer names and what it reached, or why not and, for a cycle,
    /// the route of the board it repeats. `None` when one of its
    /// pointers could not be read, when one of its mounts is not walked, or
    /// when one reaches a commit through a repository other than the one
    /// that commit was walked in.
    fn closure(
        &self,
        commit: ObjectId,
        closures: &mut HashMap<ObjectId, Option<Digest>>,
    ) -> Option<Digest> {
        if let Some(known) = closures.get(&commit) {
            return *known;
        }
        // Commits cannot form a cycle; were one found, it stays unkeyed.
        closures.insert(commit, None);
        let mounted = self
            .sources
            .iter()
            .find(|mounted| mounted.commit == commit)?;
        let from = Source::Commit(commit);
        let mut fields = vec![
            mounted.root.to_string().into_bytes(),
            mounted.repository.as_os_str().as_encoded_bytes().to_vec(),
        ];
        fields.extend(self.probed(&from, closures)?);
        let closure = hashed(&fields);
        closures.insert(commit, Some(closure));
        Some(closure)
    }
}

impl<F> Reached<F> {
    /// What each mount pointer of the source `from` names and what it
    /// reached, or why not and, for a cycle, the route of the board it
    /// repeats. `None` when one of its pointers could not be read, when one
    /// of its mounts is not walked, or when one reaches a commit through a
    /// repository other than the one that commit was walked in.
    fn probed(
        &self,
        from: &Source,
        closures: &mut HashMap<ObjectId, Option<Digest>>,
    ) -> Option<Vec<Vec<u8>>> {
        let each = self.probed_each(from, closures)?;
        Some(each.into_iter().flat_map(|(_, fields)| fields).collect())
    }

    /// What each mount pointer of the working tree names and reached, as
    /// its key holds it, hashed, by the pointer's physical path. `None`
    /// when the working tree's decision has no key.
    pub fn worktree_probes(&self) -> Option<Vec<(String, Digest)>> {
        let each = self.probed_each(&Source::WorkingTree, &mut HashMap::new())?;
        Some(
            (each.into_iter())
                .map(|(path, fields)| (path, hashed(&fields)))
                .collect(),
        )
    }

    /// [`Reached::probed`], by each pointer's physical path in path order.
    fn probed_each(
        &self,
        from: &Source,
        closures: &mut HashMap<ObjectId, Option<Digest>>,
    ) -> Option<Vec<(String, Vec<Vec<u8>>)>> {
        if self.unread.contains(from) {
            return None;
        }
        let mut probes: Vec<&Probe> = (self.probes.iter())
            .filter(|probe| probe.from == *from)
            .collect();
        probes.sort_by(|a, b| a.path.cmp(&b.path));
        let mut each = Vec::new();
        for probe in probes {
            let mut fields = Vec::new();
            fields.push(probe.path.clone().into_bytes());
            fields.push(probe.repo.clone().into_bytes());
            fields.push(probe.commit.to_string().into_bytes());
            match &probe.landed {
                Err(Code::PathMalformed) => return None,
                Err(code) => {
                    fields.extend([b"refused".to_vec(), code.as_str().into()]);
                    let at = (from.clone(), probe.path.clone());
                    if let Some(repeats) = self.cycles.get(&at) {
                        fields.push(repeats.as_str().into());
                    }
                }
                Ok(opened) => {
                    let child = self
                        .sources
                        .iter()
                        .find(|child| child.commit == probe.commit)?;
                    if child.repository != *opened {
                        return None;
                    }
                    let closure = self.closure(probe.commit, closures)?;
                    fields.push(b"opened".to_vec());
                    fields.push(opened.as_os_str().as_encoded_bytes().to_vec());
                    fields.push(closure.hex().into_bytes());
                }
            }
            each.push((probe.path.clone(), fields));
        }
        Some(each)
    }
}

/// The digest of `fields`, each preceded by its length so that no two
/// lists of fields give the same bytes.
pub(super) fn hashed<T: AsRef<[u8]>>(fields: &[T]) -> Digest {
    let mut hasher = FieldHasher::default();
    for field in fields {
        hasher.field(field.as_ref());
    }
    hasher.digest()
}

#[cfg(test)]
mod tests;
