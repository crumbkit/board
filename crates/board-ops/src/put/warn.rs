//! Writes that warn: a record or file Board writes although a check fails
//! (docs/architecture/writes.md, Warnings).

use std::collections::BTreeMap;

use board_model::{Code, Fields, LogicalPath};

use super::refused::Said;
use super::{PutError, Refused, credential};
use crate::board::Board;
use crate::put::Bulk;
use crate::verdict::{Fault, SchemaFound};

/// What a check found wrong with a record or file that a put wrote anyway.
#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub code: Code,
    /// What failed, as the refusal states the fault, with no word that says
    /// the record was refused: Board wrote it.
    pub message: String,
    /// The refusal a strict put gives in place of this warning.
    pub refusal: String,
    pub fields: Fields,
}

/// The paths a put through a mount shows its caller: each record's path
/// from the caller's root by the path it lands at in the mounted board.
#[derive(Clone, Debug)]
pub(crate) struct ShownThrough {
    pub(crate) paths: BTreeMap<LogicalPath, LogicalPath>,
}

impl ShownThrough {
    /// `error` naming the record or file it refuses by the caller's path.
    fn shown(&self, mut error: PutError) -> PutError {
        if let PutError::Record { path, .. } | PutError::Nul { path, .. } = &mut error
            && let Some(shown) = self.paths.get(path)
        {
            path.clone_from(shown);
        }
        error
    }
}

impl Refused {
    /// Whether Board writes the record and warns, rather than refusing it:
    /// a record of a user's type that fails its schema or has no usable
    /// one, a record with no `$type` or one that is not a type name, and a
    /// plugin manifest or repository record that does not read. Every
    /// other refusal keeps it: among them a record of another of Board's
    /// own types that does not read as that type, a `board` type Board
    /// does not know, and a record whose `$type` a command-line put's drops
    /// removed.
    pub(crate) fn warns(&self) -> bool {
        match self {
            Self::NoType | Self::NotAnObject => true,
            // A record whose `$type` the drops removed would be stored
            // untyped, out of reach of every later check.
            Self::AfterDrops { refused, .. } => {
                !matches!(**refused, Self::NoType) && refused.warns()
            }
            Self::Fault(fault) => match fault {
                Fault::Record(_) | Fault::Manifest(_) | Fault::Repository(_) => true,
                Fault::NoSchema { found, .. } => !matches!(found, SchemaFound::Symlink(_)),
                Fault::Code(code) => *code == Code::RecordBadType,
                Fault::Schema(_) => false,
            },
            Self::Json(_) | Self::Frontmatter(_) | Self::Empty | Self::Typed => false,
        }
    }
}

impl Board {
    /// Makes every put of this board, and of a board it puts through a
    /// mount, refuse what it would otherwise write with a warning.
    pub const fn put_strictly(&mut self) {
        self.writing.strict = true;
    }

    /// Marks every commit this board makes from now on as a bulk one, with
    /// the trailer `Board-Bulk: <reason>`. A reason no trailer can hold is
    /// left off, and each commit's first write carries a warning
    /// for it, unless the put is strict, which refuses it here, or the
    /// `refuse` list of the board that writes names
    /// `board::put::bulk_reason` with no paths, which refuses the write.
    pub fn mark_bulk_reason(&mut self, reason: &str) -> Result<(), PutError> {
        match Bulk::new(reason) {
            Ok(bulk) => self.mark_bulk(bulk),
            Err(error) => {
                // The reason is left off the commit, so no scan reads it:
                // the warning, and a strict refusal, show a credential in it
                // as `*`, as a refusal does.
                if self.writing.strict {
                    return Err(self.echoless(error));
                }
                let mut warning = self.warning(&error);
                let shown = self.echoless(PutError::BulkReason {
                    reason: reason.to_owned(),
                });
                (warning.message, warning.fields) = (shown.to_string(), shown.fields());
                warning.refusal.clone_from(&warning.message);
                self.writing.bad_bulk_reason = Some(reason.to_owned());
                self.writing.bulk_warning = Some(warning);
            }
        }
        Ok(())
    }

    /// The refusal of a `--bulk` reason no trailer can hold, when this
    /// board's `refuse` list names `board::put::bulk_reason` with no paths.
    /// The board that writes judges it, so a put through a mount is judged
    /// by the mounted board's list alone, as a put made there is.
    pub(crate) fn refuses_bulk_reason(&self) -> Option<PutError> {
        let reason = self.writing.bad_bulk_reason.as_ref()?;
        (self.config().refuses(Code::PutBulkReason, "")).then(|| {
            self.echoless(PutError::BulkReason {
                reason: reason.clone(),
            })
        })
    }

    /// `error`, a refusal of a write that lands at the physical `file`, as
    /// a warning, when its class warns and neither a strict put, the
    /// board's `refuse` list nor a `file` under `.board/` keeps it a
    /// refusal; otherwise `error`. The
    /// warning shows each span gitleaks finds a credential in as `*`, as
    /// the refusal would (`Board::echoless`), so neither its message nor
    /// its fields echo one. Through a mount it names
    /// the record by its path from the caller's root, as
    /// a strict put's refusal names the record.
    pub(crate) fn warned(&self, error: PutError, file: &str) -> Result<Warning, PutError> {
        if !error.warns() {
            return Err(error);
        }
        if let Some(kept) = self.kept(error.code(), file) {
            return Err(error.kept_for(kept));
        }
        let error = match &self.writing.through {
            Some(through) => through.shown(error),
            None => error,
        };
        Ok(self.warning(&error))
    }

    /// The warning in place of `error`, a refusal whose class warns, with
    /// each span gitleaks finds a credential in shown as `*`. A command
    /// the mask changes is said in words.
    fn warning(&self, error: &PutError) -> Warning {
        let said = Said::of(error);
        let mut fields = error.fields();
        // A warning states one fault, so its hint lists none.
        fields.faults.clear();
        let mut warning = Warning {
            code: error.code(),
            message: said.with.clone(),
            refusal: error.to_string(),
            fields,
        };
        self.redacting(&mut |each| {
            each(&mut warning.message);
            each(&mut warning.refusal);
            credential::field_texts(&mut warning.fields, each);
        });
        if said.hidden(&warning.message) {
            warning.message = said.without;
            self.redacting(&mut |each| each(&mut warning.message));
        }
        warning
    }
}
