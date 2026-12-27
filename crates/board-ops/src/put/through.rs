//! A put through one mount: an ordinary put in the mounted board, then the
//! mount's pin moved to the commit it made (docs/architecture/writes.md).

use std::collections::HashMap;
use std::time::Duration;

use board_model::{BINARY_NAME, Location, LogicalPath, Object, ObjectId, Source, repinned};
use board_tree::{Inside, Lock, PinError, Through, WriteError};

use super::batch::{message, naming, refused_lines, shown_as};
use super::{
    Checked, Expect, Failure, Prepared, PutError, PutReport, ReadLine, Schemas, ShownThrough,
    UnusedVar, Written,
};
use crate::board::{Board, OpenError};

/// A line that leads through a mount: its number, its path from the root,
/// the mount it passes and where it lands in the mounted board.
pub(crate) struct Crossing {
    pub(crate) number: usize,
    pub(crate) path: LogicalPath,
    pub(crate) mount: LogicalPath,
    pub(crate) inside: Inside,
}

/// What a put through a mount writes: one record, or the lines of a batch
/// as the mounted board reads them.
pub(crate) enum Sent<'a> {
    /// A record, with the `--var` that names no placeholder of the folder
    /// it was named in, if any.
    Record(Expect, &'a [u8], Option<&'a UnusedVar>),
    Batch(Vec<ReadLine>),
}

/// What the mounted board wrote: each item with the line it came from and
/// the blob at the pin, then each task and refreshed schema the put filed
/// with the blob it replaced, the commit they are in and the commit
/// message.
struct Mounted<'a> {
    prepared: Vec<Prepared>,
    crossed: Vec<&'a Crossing>,
    pinned: Vec<Option<ObjectId>>,
    filed: Vec<Option<ObjectId>>,
    commit: ObjectId,
    message: String,
}

impl Board {
    /// The board in the mounted repository at `repository`, opened as this
    /// Board is running, for a put to `path` through `mount`. A repository
    /// whose configuration is invalid is refused as that, and one with no
    /// board as a repository with no working tree with a board.
    pub(super) fn open_mounted(
        &self,
        repository: &std::path::Path,
        path: &LogicalPath,
        mount: &LogicalPath,
    ) -> Result<Board, PutError> {
        match self.open_beside(repository) {
            Ok(mounted) if mounted.repository().path() == repository => Ok(mounted),
            Err(error @ OpenError::Config { .. }) => Err(PutError::Open(Box::new(error))),
            _ => Err(refused(path, mount, Through::NotABoard)),
        }
    }

    /// Puts what `sent` holds through the mount every one of `crossings`
    /// passes, holding this board's `lock`, and waiting up to `wait` for
    /// the mounted board's. Each expect is compared with the pinned blob.
    pub(super) fn put_through(
        &self,
        lock: Lock,
        crossings: &[Crossing],
        sent: Sent<'_>,
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        // A refusal never prints a crossing's path that holds a credential.
        let shown = &crossings[0].path;
        (self.put_crossing(lock, crossings, sent, wait))
            .map_err(|error| self.unechoed(shown, error))
    }

    fn put_crossing(
        &self,
        lock: Lock,
        crossings: &[Crossing],
        sent: Sent<'_>,
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        let first = &crossings[0];
        let (mount, inside) = (&first.mount, &first.inside);
        if inside.repository == self.repository().path() {
            return Err(refused(&first.path, mount, Through::Own));
        }
        let mut mounted = self.open_mounted(&inside.repository, &first.path, mount)?;
        // The mounted board checks the put against its own settings, at the
        // path the put lands in there, and writes as this board does: with
        // its trailers, drops, strictness and pending warnings.
        mounted.ask_as(self.asker.clone());
        // A `--bulk` reason no trailer holds, and an unused `--var`, are
        // judged by the mounted board's `refuse` list alone, as the rest of
        // the put is.
        mounted.writing.clone_from(&self.writing);
        // Its warnings name each record and task by its path from this
        // board's root, as a strict put's refusal names the record.
        mounted.writing.through = Some(ShownThrough {
            mount: mount.clone(),
            paths: (crossings.iter())
                .map(|crossing| (crossing.inside.path.clone(), crossing.path.clone()))
                .collect(),
        });
        // The mounted board refreshes the schemas of the built-in plugins
        // it enables, as a put made in it would. `build_in` also resets the
        // names it cached, so it never judges a manifest by an empty list.
        mounted.build_in(self.built_in.0);
        // Refuses a `follow` that names nothing, as `mount update` does.
        let pin = self.repositories().pin(mount)?;
        let root = match sent {
            Sent::Record(..) => Some(format!("{BINARY_NAME} put {}", first.path)),
            Sent::Batch(_) => None,
        };
        let written = mounted.put_mounted(crossings, &pin.follow, sent, wait)?;
        let new = written.commit;
        // Repinned even when the pointer already names `new`, so a pin moved
        // by a put killed before the root committed it is committed now.
        let canonical = repinned(&pin.canonical, new).map_err(|error| PinError::Mount {
            path: mount.clone(),
            code: error.code(),
        })?;
        // A batch of one record names it by the path the caller gave.
        let message = root.unwrap_or_else(|| match written.crossed[..] {
            [crossing] => naming(&crossing.path),
            _ => written.message,
        });
        let commit = self
            .repin(lock, mount, pin.target, pin.blob, &canonical, &message)?
            .commit;
        let mut view = self.repositories().snapshot().ok();
        // References in each record are read in the mounted commit the root
        // now pins.
        let repositories = mounted.repositories();
        let resolve =
            &mut |path: &LogicalPath| repositories.resolve_in(repositories.root(), new, path);
        let root = &mut repositories.root().reader();
        let (items, filed) = written.prepared.split_at(written.crossed.len());
        let crossed = written.crossed.iter().zip(items);
        let dropped = (crossed.clone())
            .flat_map(|(crossing, item)| item.drops.at(&crossing.path))
            .collect();
        // Each record at the path the caller gave, then each task the put
        // filed beside them at its path from this board's root. The
        // schemas the mounted board refreshed are left out of the report,
        // as Board 0.2.0 leaves them out.
        let crossed = crossed
            .zip(written.pinned)
            .map(|((crossing, item), previous)| {
                let inside = &crossing.inside;
                (
                    item,
                    crossing.path.clone(),
                    &inside.path,
                    &inside.file,
                    previous,
                )
            });
        let tasks = filed_tasks(filed, written.filed);
        let beside = tasks.iter().map(|&(item, previous)| {
            let shown = (mount.beneath(&item.path)).unwrap_or_else(|_| item.path.clone());
            (item, shown, &item.path, &item.target.path, previous)
        });
        let mut writes = Vec::with_capacity(written.prepared.len());
        for (item, shown, landed, file, previous) in crossed.chain(beside) {
            let blob = mounted.repository().blob_id(&item.canonical);
            let location = (view.as_mut()).and_then(|view| view.resolve(&shown).ok());
            let location = location.unwrap_or_else(|| Location {
                board: board_model::Board {
                    repository: inside.repository.clone(),
                    source: Source::Commit(new),
                },
                path: file.clone(),
                object: Object::Blob(blob),
                pointers: Vec::new(),
                follow: None,
            });
            writes.push(Written {
                display: location.display_path().unwrap_or(shown),
                location,
                previous,
                blob,
                degraded: mounted.degraded((resolve, root), item, landed),
                warnings: item.warnings.clone(),
                temporary: None,
            });
        }
        // A task's path is shown as its warnings show it.
        self.show_tasks(
            &mut writes[items.len()..],
            tasks.iter().map(|&(item, _)| item),
        );
        // A `--bulk` reason the trailer cannot hold is left off the commit,
        // and its warning goes on the first write, as in a put made there.
        if let (Some(warning), Some(first)) = (&mounted.writing.bulk_warning, writes.first_mut()) {
            first.warnings.push(warning.clone());
        }
        Ok(self.shown_report(PutReport {
            dropped,
            ..PutReport::new(writes, commit)
        }))
    }

    /// In this board, mounted where `crossings` lead, puts what `sent`
    /// holds under its own lock: when HEAD is on the branch `follow` names
    /// and descends from the pin, and each file is the same at the pin and
    /// at HEAD, and in the working tree unless it already holds what is put.
    fn put_mounted<'a>(
        &self,
        crossings: &'a [Crossing],
        follow: &str,
        sent: Sent<'_>,
        wait: Duration,
    ) -> Result<Mounted<'a>, PutError> {
        let first = &crossings[0];
        let refuse = |path: &LogicalPath, why| refused(path, &first.mount, why);
        if !self.config().commit_on_put {
            return Err(refuse(&first.path, Through::Uncommitted));
        }
        let lock = self.repositories().lock(wait)?;
        let head = self
            .repository()
            .writable_head(follow, first.inside.commit)
            .map_err(WriteError::from)?
            .map_err(|why| refuse(&first.path, why))?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let batch = matches!(sent, Sent::Batch(_));
        let mut schemas = Schemas::refreshing();
        let (message, mut prepared, crossed) = match sent {
            Sent::Record(expect, bytes, unused) => {
                let inside = &first.inside.path;
                // This board judges an unused `--var` at the folder the
                // record lands in here, as a put made here does.
                let item = (self.prepare(&lock, &mut view, &mut schemas, inside, expect, bytes))
                    .and_then(|item| self.warn_unused(item, unused))
                    .map_err(|error| match error {
                        PutError::Write(WriteError::ThroughMount { .. }) => {
                            refuse(&first.path, Through::Nested)
                        }
                        error => shown_as(error, &first.path),
                    })?;
                let message = format!("{BINARY_NAME} put {}", first.inside.path);
                (message, vec![item], vec![first])
            }
            Sent::Batch(lines) => {
                match self.check_lines(&lock, &mut view, lines, &mut schemas)? {
                    // A removal is refused through a mount, so no removal and
                    // no absent path is here.
                    Checked::Here(prepared, _, _, numbers) => {
                        let crossed = by_number(crossings, &numbers);
                        (message(&prepared, &[]), prepared, crossed)
                    }
                    Checked::Through(..) => return Err(refuse(&first.path, Through::Nested)),
                }
            }
        };
        let (mut pinned, mut failures, mut committed) = (Vec::new(), Vec::new(), true);
        for (item, crossing) in prepared.iter_mut().zip(&crossed) {
            let (number, path, inside) = (crossing.number, &crossing.path, &crossing.inside);
            let [at_pin, at_head, working] = self
                .repository()
                .held(inside.commit, head, &inside.file)
                .map_err(WriteError::from)?;
            let found = match std::mem::replace(&mut item.expect, Expect::Any) {
                Expect::Any => true,
                Expect::Absent => at_pin.is_none(),
                Expect::Blob(blob) => at_pin == Some(blob),
            };
            let blob = Some(self.repository().blob_id(&item.canonical));
            // A put killed after its mounted commit left only the pin to move.
            let done = at_head == blob && working == blob;
            let unchanged = at_pin == at_head && (working == at_head || working == blob);
            if !found {
                let found = at_pin;
                failures.push((
                    number,
                    PutError::Stale {
                        path: path.clone(),
                        found,
                    },
                ));
            // A link in the working tree may lead elsewhere than at the pin.
            } else if item.target.path != inside.file || !(done || unchanged) {
                let file = inside.file.clone();
                failures.push((number, refuse(path, Through::Moved { file })));
            }
            committed &= done;
            pinned.push(at_pin);
        }
        if !failures.is_empty() {
            return Err(if batch {
                refused_lines(&failures)
            } else {
                failures.remove(0).1
            });
        }
        // The tasks and refreshed schemas follow the items that cross,
        // which `crossed` pairs with by position. The tasks are filed even
        // when the records are already committed, as a put made directly
        // in this board files them whether or not its records change.
        prepared = self.file_tasks(&lock, &mut view, &mut schemas, prepared, &[]);
        let unchanged = self.unchanged(head, &prepared[crossed.len()..])?;
        let (commit, filed) = if let (true, Some(unchanged)) = (committed, unchanged) {
            (head, unchanged)
        } else {
            prepared = schemas.beside(&lock, &mut view, prepared)?;
            let report =
                (self.write_all(lock, &mut prepared, &[], &message)).map_err(Failure::one)?;
            let filed = (report.writes.iter().skip(crossed.len()))
                .map(|written| written.previous)
                .collect();
            (report.commit.unwrap_or(head), filed)
        };
        Ok(Mounted {
            prepared,
            crossed,
            pinned,
            filed,
            commit,
            message,
        })
    }
}

impl Board {
    /// The blob of each of `tasks` when HEAD, at `head`, and the working
    /// tree already hold every one as it would be written, or `None`.
    pub(super) fn unchanged(
        &self,
        head: ObjectId,
        tasks: &[Prepared],
    ) -> Result<Option<Vec<Option<ObjectId>>>, PutError> {
        let mut blobs = Vec::with_capacity(tasks.len());
        for task in tasks {
            let [_, at_head, working] = (self.repository())
                .held(head, head, &task.target.path)
                .map_err(WriteError::from)?;
            let blob = Some(self.repository().blob_id(&task.canonical));
            if at_head != blob || working != blob {
                return Ok(None);
            }
            blobs.push(blob);
        }
        Ok(Some(blobs))
    }
}

/// Each task among `filed`, the items the mounted board wrote beside the
/// records, with the blob it replaced from `previous`, which pairs with
/// `filed` by position. An item is a task when it was filed for warnings,
/// wherever it sits among the refreshed schemas.
fn filed_tasks(
    filed: &[Prepared],
    previous: Vec<Option<ObjectId>>,
) -> Vec<(&Prepared, Option<ObjectId>)> {
    (filed.iter().zip(previous))
        .filter(|(item, _)| item.filed.is_some())
        .collect()
}

/// The crossing of each batch line in `numbers`, in their order.
fn by_number<'a>(crossings: &'a [Crossing], numbers: &[usize]) -> Vec<&'a Crossing> {
    let by_number: HashMap<usize, &Crossing> = (crossings.iter())
        .map(|crossing| (crossing.number, crossing))
        .collect();
    numbers.iter().map(|number| by_number[number]).collect()
}

/// A put to `path` through the mount at `mount` refused for `why`.
fn refused(path: &LogicalPath, mount: &LogicalPath, why: Through) -> PutError {
    PutError::Write(WriteError::ThroughMount {
        path: path.clone(),
        mount: mount.clone(),
        why: Box::new(why),
        inside: None,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use board_model::{Location, Object, ObjectId, Source};
    use board_tree::Target;
    use serde_json::Value;

    use super::filed_tasks;
    use crate::put::{Drops, Expect, Filed, Prepared};
    use crate::verdict::Admitted;

    /// An item the mounted board wrote at `path`, a task when `task`.
    fn item(path: &str, task: bool) -> Prepared {
        let blob = ObjectId::from_hex(&"ab".repeat(20)).unwrap();
        Prepared {
            path: path.parse().unwrap(),
            expect: Expect::Any,
            canonical: Vec::new(),
            target: Target {
                path: path.trim_start_matches('/').to_owned(),
                location: Location {
                    board: board_model::Board {
                        repository: PathBuf::from("/mounted"),
                        source: Source::Commit(blob),
                    },
                    path: path.trim_start_matches('/').to_owned(),
                    object: Object::Blob(blob),
                    pointers: Vec::new(),
                    follow: None,
                },
            },
            admitted: Admitted {
                value: Value::Null,
                pointer: false,
                references: Vec::new(),
            },
            drops: Drops::default(),
            warnings: Vec::new(),
            filed: task.then(|| Filed {
                shown: path.to_owned(),
            }),
        }
    }

    #[test]
    fn the_tasks_a_mounted_put_filed_are_its_tasks_in_whatever_order_it_wrote_them() {
        let filed = [
            item("/.board/types/lr/schema/v1.schema.json", false),
            item("/tasks/a.md", true),
            item("/types/other.schema.json", false),
            item("/tasks/b.md", true),
        ];
        let previous = [
            None,
            Some(ObjectId::from_hex(&"cd".repeat(20)).unwrap()),
            None,
            None,
        ];
        let tasks = filed_tasks(&filed, previous.to_vec());
        let shown: Vec<_> = (tasks.iter())
            .map(|(item, previous)| (item.path.as_str(), *previous))
            .collect();
        assert_eq!(shown, [("/tasks/a.md", previous[1]), ("/tasks/b.md", None)]);
    }
}
