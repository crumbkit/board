//! The folder a `--new` put with no folder writes in: the one its record's
//! type declares in its schema's `x-board-folder`, with each `{name}`
//! filled from `--var` (docs/architecture/paths/writes.md).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use board_model::{Content, LogicalPath, RecordType};

use super::new::{drawn, folder_text};
use super::{Prepared, PutError, PutReport, Schemas, checked};
use crate::board::Board;

/// The value each `--var` gives a placeholder, by its name.
pub type Vars = BTreeMap<String, String>;

/// A `--var` that names no placeholder of `folder`, the folder the type
/// `record_type` declares, which the board that writes the record judges
/// at the folder it lands in there ([`Board::warn_unused`]).
#[derive(Clone, Debug)]
pub(crate) struct UnusedVar {
    pub(crate) var: String,
    pub(crate) folder: String,
    pub(crate) record_type: RecordType,
}

impl UnusedVar {
    /// The refusal a strict put, or a `refuse` list, keeps.
    pub(crate) fn refusal(&self) -> PutError {
        PutError::VarUnused {
            var: self.var.clone(),
            folder: self.folder.clone(),
        }
    }
}

impl Board {
    /// Writes the record `bytes` at a new name under the folder its type
    /// declares, with `vars` filled in. A `--var` that names no placeholder
    /// changes nothing, so the write carries a warning for it, unless the
    /// put is strict or the `refuse` list of the board that writes the
    /// record names `board::put::var_unused` at the folder it lands in
    /// there.
    pub fn put_declared_waiting(
        &self,
        vars: &Vars,
        bytes: &[u8],
        wait: Duration,
    ) -> Result<PutReport, PutError> {
        let (record_type, folder, unused) = self.declared_folder(vars, bytes)?;
        let unused = match unused {
            Some(PutError::VarUnused { var, folder }) => Some(UnusedVar {
                var,
                folder,
                record_type,
            }),
            _ => None,
        };
        self.put_named_unused(&folder, bytes, wait, &mut drawn(), unused.as_ref())
    }

    /// `prepared`, with a warning for `unused`, a `--var` that names no
    /// placeholder, unless the put is strict or this board's `refuse` list
    /// names `board::put::var_unused` at the folder the record lands in.
    pub(crate) fn warn_unused(
        &self,
        mut prepared: Prepared,
        unused: Option<&UnusedVar>,
    ) -> Result<Prepared, PutError> {
        if let Some(unused) = unused {
            let file = prepared.target.path.as_str();
            let folder = file.rsplit_once('/').map_or("", |(folder, _)| folder);
            let record_type = Some(unused.record_type.clone());
            let warning = self.warned(unused.refusal(), folder, record_type)?;
            prepared.warnings.push(warning);
        }
        Ok(prepared)
    }

    /// The type of the record `bytes`, the folder its type declares, filled
    /// from `vars`, and the refusal of a `--var` that names no placeholder.
    pub(crate) fn declared_folder(
        &self,
        vars: &Vars,
        bytes: &[u8],
    ) -> Result<(RecordType, LogicalPath, Option<PutError>), PutError> {
        let (record_type, declared) = self.declared(bytes)?;
        let (text, unused) = filled(&record_type, &declared, vars)?;
        Ok((record_type, folder_text(&text).parse()?, unused))
    }

    /// The type of the record `bytes` and the folder its schema declares.
    /// The record is checked first, after a command-line put's drops, as the put that follows checks it, so one that no put admits
    /// or writes with a warning keeps its code. Known cost: the put that follows drops and checks the
    /// record and compiles its schema again under its lock, because each
    /// name it draws takes the lock afresh.
    fn declared(&self, bytes: &[u8]) -> Result<(RecordType, String), PutError> {
        let unplaced = |refused| PutError::Unplaced { refused };
        let mut schemas = Schemas::default();
        let applied = self.dropped(&mut schemas, bytes);
        let classified = checked(&applied.bytes).map_err(unplaced)?;
        let record_type = match &classified.content {
            Content::Record { record_type, .. } | Content::Pointer { record_type, .. } => {
                Some(record_type.clone())
            }
            _ => None,
        };
        // A record that only warns is placed, and the put that follows
        // writes it with its warning, or refuses it under the board's
        // `refuse` list once it knows the path.
        // A record with no type name has no folder, so it keeps its code.
        if let Err(fault) = self.admit(&mut schemas, classified) {
            let refused = applied.refused(fault.into());
            if self.writing.strict || !refused.warns() || record_type.is_none() {
                return Err(unplaced(refused));
            }
        }
        let record_type =
            record_type.expect("`admit` refuses every content but a record or a pointer");
        let declared = (schemas.held.get(&record_type))
            .and_then(|schema| schema.as_ref().ok())
            .and_then(|schema| schema.document().get("x-board-folder")?.as_str());
        match declared {
            Some(declared) => Ok((record_type, declared.to_owned())),
            None => Err(PutError::NoFolder { record_type }),
        }
    }
}

/// `declared` with each `{name}` replaced by the value `vars` gives it,
/// and the refusal of the first of `vars` that names no placeholder, which
/// changes nothing. A `{` with no `}` after it is kept as written.
pub(crate) fn filled(
    record_type: &RecordType,
    declared: &str,
    vars: &Vars,
) -> Result<(String, Option<PutError>), PutError> {
    let (mut text, mut rest, mut used) = (String::new(), declared, BTreeSet::new());
    while let Some((before, after)) = rest.split_once('{')
        && let Some((name, after)) = after.split_once('}')
    {
        let value = vars.get(name).ok_or_else(|| PutError::FolderUnfilled {
            record_type: record_type.clone(),
            folder: declared.to_owned(),
            var: name.to_owned(),
        })?;
        text.push_str(before);
        text.push_str(value);
        used.insert(name);
        rest = after;
    }
    text.push_str(rest);
    let unused =
        (vars.keys().find(|var| !used.contains(var.as_str()))).map(|var| PutError::VarUnused {
            var: var.clone(),
            folder: declared.to_owned(),
        });
    Ok((text, unused))
}
