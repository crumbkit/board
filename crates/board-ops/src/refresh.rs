//! Refreshing a board's copies of a built-in plugin's schemas when no
//! stored record needs the older copy (docs/plugins/lifecycle/updating.md).

use std::collections::HashMap;

use board_model::{Code, LogicalPath, PluginName, RecordType, Refusal, parse_json};
use board_plugin::Origin;
use board_tree::{LOCK_WAIT, Working, WriteError};
use board_validate::Schema;
use serde_json::Value;

use crate::Board;
use crate::check::CheckError;
use crate::put::{Expect, Failure, PutError};
use crate::query::INNER_QUERY_TIME;
use crate::snapshot::Need;
use crate::types::{Held, schema_at, stamp};
use references::Following;

/// The most paths a refusal names among the records that need the board's
/// older copy of a schema.
pub const NEEDED_LISTED: usize = 10;

/// A schema a refresh writes: the shipped one, stamped with the running
/// release, over what `expect` says the board holds.
#[derive(Debug)]
pub(crate) struct Line {
    pub(crate) record_type: RecordType,
    pub(crate) schema: Value,
    pub(crate) expect: Expect,
}

/// What a refresh found for one plugin.
pub(crate) enum Planned {
    /// No schema the plugin ships is absent or stale in the board.
    Current,
    /// Each absent or stale schema, with the shipped one compiled.
    Lines(Vec<(Line, Schema)>),
    Needed(Needed),
}

/// What a call's refresh did.
pub(crate) enum Refreshed {
    Current,
    Wrote,
    Needed(Needed),
}

/// The records in the board's own tree that the board's copy of a schema
/// admits and the shipped schema refuses, so no schema of the plugin was
/// replaced.
#[derive(Debug, PartialEq, Eq)]
pub struct Needed {
    pub plugin: PluginName,
    /// The first type whose copy a record needs.
    pub record_type: RecordType,
    /// The first [`NEEDED_LISTED`] such records, by type then path.
    pub needed_by: Vec<LogicalPath>,
    /// How many records need an older copy, of every type.
    pub needed: usize,
}

impl Needed {
    /// The `schema_differs` refusal of a call to the plugin: the records in
    /// `fields.needed_by` and their count in `fields.needed`, and a hint
    /// that says to edit them.
    pub(crate) fn refusal(&self, message: &str) -> Refusal {
        let Self {
            plugin,
            record_type,
            needed_by,
            needed,
        } = self;
        let fields = board_model::Fields {
            plugin: Some(plugin.clone()),
            record_type: Some(record_type.clone()),
            schema: Some(record_type.schema_path()),
            ..board_model::Fields::default()
        };
        let mut refusal = Refusal::new(Code::PluginSchemaDiffers, message, &fields);
        let paths = needed_by
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        refusal.fields.insert("needed_by".to_owned(), paths.into());
        refusal.fields.insert("needed".to_owned(), (*needed).into());
        refusal.with_hint(format!(
            "edit each record in `fields.needed_by` ({needed} in all) until the {plugin} plugin's shipped schema admits it, then run the call again, which replaces the board's copies; when no value satisfies both the board's copy and the shipped schema, such as a field the shipped schema requires and the copy does not name, run `board plugin enable {plugin}` first, which replaces the copies and leaves those records degraded, then edit them"
        ))
    }
}

/// A refresh that could not finish, so nothing was written.
#[derive(Debug, thiserror::Error)]
pub enum RefreshFailed {
    #[error(transparent)]
    Put(#[from] PutError),
    #[error(transparent)]
    Records(#[from] CheckError),
}

impl From<WriteError> for RefreshFailed {
    fn from(error: WriteError) -> Self {
        Self::Put(error.into())
    }
}

impl RefreshFailed {
    pub fn code(&self) -> Code {
        match self {
            Self::Put(error) => error.code(),
            Self::Records(error) => error.code(),
        }
    }

    pub fn refusal(&self) -> Refusal {
        match self {
            Self::Put(error) => Refusal::new(error.code(), error, &error.fields()),
            Self::Records(error) => error.refusal(),
        }
    }
}

impl Board {
    /// Refreshes the board's copies of the schemas `schemas` that the
    /// built-in plugin `plugin` at `origin` ships, under the board's put
    /// lock, as one commit of their own. Takes no lock when no copy is
    /// absent or stale.
    pub(crate) fn refresh_schemas(
        &self,
        plugin: &PluginName,
        origin: &Origin,
        schemas: &[(RecordType, Value)],
    ) -> Result<Refreshed, RefreshFailed> {
        if self.stale(origin, schemas).is_empty() {
            return Ok(Refreshed::Current);
        }
        let lock = self.repositories().lock(LOCK_WAIT)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let lines = match self.plan(plugin, origin, schemas)? {
            Planned::Current => return Ok(Refreshed::Current),
            Planned::Needed(needed) => return Ok(Refreshed::Needed(needed)),
            Planned::Lines(lines) => lines,
        };
        let mut prepared = Vec::with_capacity(lines.len());
        for (line, _) in lines {
            let path = schema_at(&line.record_type).map_err(PutError::from)?;
            prepared.push(Self::schema(
                &lock,
                &mut view,
                path,
                line.expect,
                &line.schema,
            )?);
        }
        let message = format!("Refresh the {plugin} plugin's schemas");
        // Replacing schemas rewrites files others wrote, as enable's
        // replacement does, so the commit is marked as a bulk one.
        let message = match crate::Bulk::new(&format!("schema refresh {plugin}")) {
            Ok(bulk) => bulk.mark(&message),
            Err(_) => message,
        };
        self.write_all(lock, &prepared, &[], &message)
            .map_err(Failure::one)?;
        Ok(Refreshed::Wrote)
    }

    /// Each type an enabled built-in plugin ships, with its index.
    pub(crate) fn shipped_types(&self) -> HashMap<RecordType, usize> {
        let enabled = &self.config().plugins;
        let mut shipped = HashMap::new();
        for (index, plugin) in self.built_in.0.iter().enumerate() {
            let manifest = plugin.manifest();
            if manifest.enabling(enabled).is_some() {
                for record_type in manifest.types {
                    shipped.entry(record_type).or_insert(index);
                }
            }
        }
        shipped
    }

    /// The types among `schemas` whose copy in the board is absent or
    /// differs and was not stamped by a newer Board, as a call finds them.
    pub(crate) fn stale(
        &self,
        origin: &Origin,
        schemas: &[(RecordType, Value)],
    ) -> Vec<RecordType> {
        let reader = &mut self.repository().reader();
        (self.problems(reader, origin, schemas).into_iter())
            .filter(|problem| {
                matches!(
                    problem.code,
                    Code::PluginSchemaMissing | Code::PluginSchemaDiffers
                )
            })
            .map(|problem| problem.record_type)
            .collect()
    }

    /// What a refresh of the schemas `schemas` that `plugin` ships writes,
    /// read afresh under the lock the caller holds.
    pub(crate) fn plan(
        &self,
        plugin: &PluginName,
        origin: &Origin,
        schemas: &[(RecordType, Value)],
    ) -> Result<Planned, RefreshFailed> {
        let stale = self.stale(origin, schemas);
        if stale.is_empty() {
            return Ok(Planned::Current);
        }
        let reader = &mut self.repository().reader();
        let running = &self.running.version;
        let (mut lines, mut copies) = (Vec::new(), Vec::new());
        for (record_type, shipped) in schemas {
            if !stale.contains(record_type) {
                continue;
            }
            let compile = || {
                Schema::compile(shipped.clone()).map_err(|_| PutError::Line {
                    code: Code::PluginBadManifest,
                    reason: format!(
                        "the {plugin} plugin's schema for {record_type} does not compile"
                    ),
                })
            };
            let compiled = compile()?;
            let held = Self::held(reader, record_type, shipped, running)?;
            let Some(expect) = held.expect() else {
                continue;
            };
            // Only another schema can admit what the shipped one refuses: a
            // copy that differs only in its folder admits the same records,
            // and one that is not JSON admits none.
            if let Held::Other = held
                && let Some(copy) = copy(reader, record_type)?
            {
                copies.push((record_type.clone(), copy, compile()?));
            }
            let schema = stamp(shipped, running);
            let record_type = record_type.clone();
            let line = Line {
                record_type,
                schema,
                expect,
            };
            lines.push((line, compiled));
        }
        if let Some(needed) = self.needed(plugin, &copies)? {
            return Ok(Planned::Needed(needed));
        }
        Ok(Planned::Lines(lines))
    }

    /// The records in the board's own tree, found through the index, that
    /// a type's copy in `copies` admits and its shipped schema refuses, or
    /// admits with a reference that `board check` then fails.
    fn needed(
        &self,
        plugin: &PluginName,
        copies: &[(RecordType, Schema, Schema)],
    ) -> Result<Option<Needed>, RefreshFailed> {
        if copies.is_empty() {
            return Ok(None);
        }
        let quoted: Vec<String> = copies.iter().map(|(t, _, _)| format!("'{t}'")).collect();
        // A record type holds only lowercase letters, digits, `-` and `/`,
        // so it needs no escaping inside quotes.
        let sql = format!(
            "SELECT logical, path, type, body FROM records \
             WHERE source = 'worktree' AND type IN ({}) ORDER BY type, path",
            quoted.join(", ")
        );
        let rows = (|| -> Result<_, CheckError> {
            let index = self.index(self.cache.as_deref())?;
            let view = self.view(self.snapshot(index, None, Need::View)?.decided)?;
            Ok(view.query(&sql, usize::MAX, None, INNER_QUERY_TIME)?.rows)
        })()?;
        let by_type: HashMap<&str, (&Schema, &Schema)> = (copies.iter())
            .map(|(record_type, copy, shipped)| (record_type.as_str(), (copy, shipped)))
            .collect();
        let mut resolver = self.repositories().snapshot().map_err(WriteError::from)?;
        let mut following = Following {
            repositories: self.repositories(),
            resolve: &mut |path: &LogicalPath| resolver.resolve(path),
            root: &mut self.repositories().root().reader(),
        };
        let (mut first, mut needed_by, mut needed) = (None, Vec::new(), 0);
        for row in &rows {
            let [logical, path, record_type, body] = &row[..] else {
                continue;
            };
            let (Some(record_type), Some(body)) = (record_type.as_str(), body.as_str()) else {
                continue;
            };
            let (Some((copy, shipped)), Ok(value)) =
                (by_type.get(record_type), parse_json(body.as_bytes()))
            else {
                continue;
            };
            if copy.validate(&value).is_err()
                || (shipped.validate(&value).is_ok() && !following.narrowed(copy, shipped, &value))
            {
                continue;
            }
            needed += 1;
            first.get_or_insert_with(|| record_type.to_owned());
            let shown = (logical.as_str().map(str::to_owned))
                .or_else(|| path.as_str().map(|path| format!("/{path}")));
            if needed_by.len() < NEEDED_LISTED
                && let Some(shown) = shown.and_then(|shown| shown.parse().ok())
            {
                needed_by.push(shown);
            }
        }
        let Some(record_type) = first.and_then(|first| first.parse().ok()) else {
            return Ok(None);
        };
        Ok(Some(Needed {
            plugin: plugin.clone(),
            record_type,
            needed_by,
            needed,
        }))
    }
}

/// The board's copy of `record_type`'s schema compiled, or `None` when it
/// does not compile, since such a copy admits no record.
fn copy(
    reader: &mut board_tree::Reader<'_>,
    record_type: &RecordType,
) -> Result<Option<Schema>, WriteError> {
    let (working, _) = reader.read_through(&record_type.schema_path())?;
    let Working::Read(contents) = working else {
        return Ok(None);
    };
    Ok((parse_json(&contents.bytes).ok()).and_then(|value| Schema::compile(value).ok()))
}

mod references;

#[cfg(test)]
mod tests;
