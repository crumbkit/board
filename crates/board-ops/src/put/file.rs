//! `board put --file`: writing a file as given, or, past the inline
//! limit with a store, its attachment record (docs/architecture/attachments.md).

use std::time::Duration;

use board_model::{
    BINARY_NAME, Classified, LogicalPath, MAX_RECORD_BYTES, Role, frontmatter, parse_json,
};
use board_tree::{LOCK_WAIT, Lock, Resolver, WriteError};
use board_validate::Reference;
use serde_json::Value;

use super::{Drops, Expect, Failure, Prepared, PutError, PutReport, Refused, Schemas};
use crate::board::Board;
use crate::guard::{Change, Shape};
use crate::verdict::Admitted;

impl Board {
    /// Takes the lock, waiting up to [`LOCK_WAIT`], and writes `bytes` as
    /// given to the file whose whole name is `path`, only if the file is
    /// what `expect` says.
    pub fn put_file(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<PutReport, PutError> {
        self.put_file_waiting(path, expect, bytes, LOCK_WAIT)
    }

    /// [`Board::put_file`], waiting up to `wait` for the lock.
    pub fn put_file_waiting(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        // A file is never sent on through a mount, so a refusal to write
        // one there is scanned for its path like any other.
        (self.put_bytes(path, expect, bytes, wait))
            .map_err(|error| self.echoless(self.unechoed_path(path, error)))
    }

    fn put_bytes(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        // Under --checkout the put is refused before its bytes reach the store.
        self.repositories().writable()?;
        if let Some((record, upload)) = self.attach(path, bytes)? {
            // The bytes go to the store, not through `write_all`, so they
            // are scanned here, before the upload.
            self.refuse_attached_credential(path, bytes)?;
            if self.asker.plugin.is_some() {
                self.check_attachment(path, &record, wait)?;
            }
            upload()?;
            return self.put_waiting(path, expect, &record, wait);
        }
        let lock = self.repositories().lock(wait)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let schemas = &mut Schemas::refreshing();
        let prepared = self.prepare_file(&lock, &mut view, schemas, path, expect, bytes)?;
        let message = format!("{BINARY_NAME} put {path}");
        let prepared = self.file_tasks(&lock, &mut view, schemas, vec![prepared], &[]);
        let mut prepared = schemas.beside(&lock, &mut view, prepared)?;
        self.write_all(lock, &mut prepared, &[], &message)
            .map_err(Failure::one)
    }

    /// Takes the lock, waiting up to [`LOCK_WAIT`], and stores `bytes`
    /// unchanged at the record file `path` names (`put --as-is`), only if
    /// the file is what `expect` says. Nothing parses or checks the bytes,
    /// no field is dropped and no task is filed: the write carries one
    /// `board::put::unchecked` warning. An object with a `$type` is a
    /// record and is refused, and the credential scan, the lock, the size
    /// limit, `.board/` and the plugin gate apply as to any put. Like a
    /// file, it is never sent on through a mount.
    pub fn put_as_is(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<PutReport, PutError> {
        self.put_as_is_waiting(path, expect, bytes, LOCK_WAIT)
    }

    /// [`Board::put_as_is`], waiting up to `wait` for the lock.
    pub fn put_as_is_waiting(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        (self.put_unchecked(path, expect, bytes, wait))
            .map_err(|error| self.echoless(self.unechoed_path(path, error)))
    }

    fn put_unchecked(
        &self,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        self.repositories().writable()?;
        let lock = self.repositories().lock(wait)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let prepared = self.prepare_as_is(&mut view, path, expect, bytes)?;
        let message = format!("{BINARY_NAME} put {path}");
        self.write_all(lock, &mut vec![prepared], &[], &message)
            .map_err(Failure::one)
    }

    /// Finds where the record file `path` names lands in `view`, for
    /// `bytes` stored unchanged, under the lock the write will hold.
    fn prepare_as_is(
        &self,
        view: &mut Resolver<'_, '_>,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<Prepared, PutError> {
        if bytes.len() > MAX_RECORD_BYTES {
            return Err(PutError::TooLarge {
                path: path.clone(),
                bytes: bytes.len(),
            });
        }
        let value = parse_json(bytes).ok();
        let typed = (value.as_ref().and_then(Value::as_object))
            .is_some_and(|object| object.contains_key("$type"));
        if typed {
            return Err(PutError::Record {
                path: path.clone(),
                refused: Refused::Typed,
            });
        }
        let target = view.target(path, false)?;
        let unchecked = PutError::Unchecked {
            path: path.clone(),
            json: value.is_some(),
            kept: None,
        };
        let warning = self.warned(unchecked, &target.path, None)?;
        let admitted = Admitted {
            value: value.unwrap_or(Value::Null),
            pointer: false,
            references: Vec::new(),
        };
        self.gate(&target, Change::Put(&admitted, Shape::Record))?;
        Ok(Prepared {
            path: path.clone(),
            expect,
            canonical: bytes.to_vec(),
            target,
            admitted,
            drops: Drops::default(),
            warnings: vec![warning],
            filed: None,
        })
    }

    /// Checks a plugin's put of the attachment `record` at `path` before
    /// its bytes reach the store: here, or in the mounted board the path
    /// leads into, which the put itself reports on otherwise.
    fn check_attachment(
        &self,
        path: &LogicalPath,
        record: &[u8],
        wait: Duration,
    ) -> Result<(), PutError> {
        let lock = self.repositories().lock(wait)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let schemas = &mut Schemas::default();
        match self.prepare(&lock, &mut view, schemas, path, Expect::Any, record) {
            Err(PutError::Write(WriteError::ThroughMount {
                inside: Some(inside),
                path: through,
                mount,
                ..
            })) => {
                drop(lock);
                if inside.repository == self.repository().path() {
                    return Ok(());
                }
                let mut mounted = self.open_mounted(&inside.repository, &through, &mount)?;
                mounted.ask_as(self.asker.clone());
                mounted.check_attachment(&inside.path, record, wait)
            }
            Ok(_) | Err(PutError::Write(WriteError::ThroughMount { .. })) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Finds where the file whose whole name is `path` lands in `view`, for
    /// `bytes` written as given, under the lock that the write will hold.
    /// They need only fit the size limit, unless they are a Markdown file
    /// with frontmatter that claims a `$type`, which must parse and be a
    /// valid record. A Markdown file's links are its references, after
    /// any its frontmatter makes, so the report says what `check` will.
    pub(super) fn prepare_file<'b>(
        &'b self,
        lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<Prepared, PutError> {
        (self.prepare_bytes(lock, view, schemas, path, expect, bytes))
            .map_err(|error| self.unechoed(path, error))
    }

    fn prepare_bytes<'b>(
        &'b self,
        _lock: &Lock,
        view: &mut Resolver<'_, '_>,
        schemas: &mut Schemas<'b>,
        path: &LogicalPath,
        expect: Expect,
        bytes: &[u8],
    ) -> Result<Prepared, PutError> {
        if bytes.len() > MAX_RECORD_BYTES {
            return Err(PutError::TooLarge {
                path: path.clone(),
                bytes: bytes.len(),
            });
        }
        // Bytes that are not UTF-8 are binary, where NUL is ordinary.
        let nul = std::str::from_utf8(bytes)
            .ok()
            .and_then(|text| text.find('\0'));
        let target = view.file_target(path)?;
        let mut warnings = Vec::new();
        if let Some(offset) = nul {
            let error = PutError::Nul {
                path: path.clone(),
                offset,
            };
            warnings.push(self.warned(error, &target.path, None)?);
        }
        // Read from where the file lands, as `check` reads it, and not from
        // a path through a link.
        let mut admitted = Admitted {
            value: Value::Null,
            pointer: false,
            references: Vec::new(),
        };
        if Role::of(&target.path) == Some(Role::Markdown) {
            let refused = |refused| PutError::Record {
                path: path.clone(),
                refused,
            };
            match self.markdown_record(schemas, bytes) {
                Some(Ok(record)) => admitted = record,
                Some(Err(record)) => {
                    let record_type = (frontmatter(bytes).ok().flatten())
                        .and_then(|value| value.get("$type")?.as_str()?.parse().ok());
                    warnings.push(self.warned(refused(record), &target.path, record_type)?);
                }
                None => {}
            }
            if let Ok(landed) = format!("/{}", target.path).parse() {
                admitted.references.extend(references(&landed, bytes));
            }
        }
        let change = Change::Put(&admitted, Shape::File);
        self.gate(&target, change)?;
        Ok(Prepared {
            path: path.clone(),
            expect,
            canonical: bytes.to_vec(),
            target,
            admitted,
            drops: Drops::default(),
            warnings,
            filed: None,
        })
    }

    /// Checks the frontmatter of a Markdown file as `check` does, and the
    /// record it holds against its schema. `None` for a file with no
    /// frontmatter that claims a `$type`.
    fn markdown_record<'b>(
        &'b self,
        schemas: &mut Schemas<'b>,
        bytes: &[u8],
    ) -> Option<Result<Admitted, Refused>> {
        let classified = match frontmatter(bytes) {
            Ok(None) => return None,
            Err(error) => return Some(Err(error.into())),
            Ok(Some(value)) => Classified::frontmatter(value),
        };
        Some(self.admit(schemas, classified).map_err(Refused::from))
    }
}

/// The links in `bytes`, a Markdown file at `path`, as references, so a
/// link to nothing degrades the file in the report as `Decide::links` does
/// in `check`.
fn references(path: &LogicalPath, bytes: &[u8]) -> Vec<Reference> {
    board_model::links(bytes)
        .into_iter()
        .filter_map(|link| {
            Some(Reference {
                path: board_model::reached(path, &link)?,
                pointer: link,
                accepts: None,
                local: false,
            })
        })
        .collect()
}
