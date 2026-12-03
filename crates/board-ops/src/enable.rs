//! `plugin enable`: adding a plugin to a board with the schemas it ships
//! (docs/plugins.md, Installing and enabling).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use board_model::{Code, PluginName, RecordType, Source, TYPES_DIRECTORY, canonical_json};
use board_plugin::{
    Alias, DiscoveryError, Installed, MANIFEST_FILE, Manifest, ManifestError, Origin,
};
use board_tree::{LOCK_WAIT, WriteError};
use serde_json::Value;

use crate::Board;
use crate::board::config_file;
use crate::check::CheckError;
use crate::put::{Expect, Failure, PutError, PutReport, Removal, Schemas};
use crate::query::INNER_QUERY_TIME;
use crate::snapshot::Need;
use crate::types::{Held, schema_at, stamp};
use crate::version::Version;

/// What `plugin enable` wrote: each schema the board lacked or held
/// otherwise, then `.board/board.json` when it did not name the plugin or
/// named it by a former name the enable replaced.
#[derive(Debug)]
pub struct EnableReport {
    pub name: PluginName,
    pub put: PutReport,
    /// Each schema the board held otherwise, by its path from the root.
    pub replaced: Vec<String>,
    /// Each schema in the plugin's namespace that it no longer ships and no
    /// record uses, which enable removed, by its path from the root.
    pub removed: Vec<String>,
    /// Each schema in the plugin's namespace that it no longer ships, which
    /// enable kept because records in the board's own tree still use it.
    pub kept: Vec<Kept>,
}

/// A schema the plugin no longer ships, kept for the records that use it.
#[derive(Debug, PartialEq, Eq)]
pub struct Kept {
    /// The schema's path from the root.
    pub schema: String,
    pub record_type: RecordType,
    /// How many records in the board's own tree have the type.
    pub records: u64,
}

impl Board {
    /// Whether `plugin enable` stamps a schema with its release: the
    /// board's `min_board` admits only Boards that tolerate a newer stamped
    /// schema. The configuration is read fresh, so a `min_board` that
    /// `upgrade apply` raised in this run decides.
    fn stamps(&self) -> bool {
        (config_file(self.repositories()).ok())
            .and_then(|(_, _, current)| current.min_board)
            .is_some_and(|floor| floor.admits_stamps())
    }

    /// Enables the plugin `name` installed in `plugins`: writes each schema
    /// it ships to `.board/types/`, removes each schema in its namespace that
    /// it no longer ships, then adds it to `plugins` in `.board/board.json`,
    /// as one put. Given the plugin's own name, a former name `plugins`
    /// lists is replaced by it in place. Once `min_board` is at or above
    /// 0.1.10, each schema written is stamped with this Board's release in
    /// `x-board-release`.
    /// A schema the board already holds, stamped or
    /// not, is left as it is; a different one is replaced, since the
    /// plugin's copy is the source, unless a newer Board stamped it, which
    /// refuses the enable. A
    /// schema to remove that a record in the working tree still names is
    /// kept, found through the index kept under `cache`, so the record stays
    /// valid until the plugin migrates it. The board is read under the lock
    /// the write holds. An alias that is one of `commands`, Board's built-in
    /// commands, or another enabled plugin's name or alias, is refused.
    pub fn plugin_enable(
        &self,
        plugins: Option<&Path>,
        cache: Option<&Path>,
        name: &PluginName,
        commands: &[&str],
    ) -> Result<EnableReport, EnableError> {
        self.plugin_enable_with(plugins, cache, name, commands, self.stamps())
    }

    /// `plugin_enable`, stamping each schema it writes when `stamps` is
    /// true, as `upgrade apply` decides before it raises `min_board`.
    pub(crate) fn plugin_enable_with(
        &self,
        plugins: Option<&Path>,
        cache: Option<&Path>,
        name: &PluginName,
        commands: &[&str],
        stamps: bool,
    ) -> Result<EnableReport, EnableError> {
        // A former name enables the renamed plugin under the name given, which
        // a board's `plugins` reaches it by (docs/plugins/calling/commands.md).
        let named = |installed: &Installed| {
            installed.name == name.as_str()
                || (installed.manifest.as_ref())
                    .is_ok_and(|manifest| manifest.former_names.contains(name))
        };
        let (found, others): (Vec<_>, Vec<_>) =
            (self.offered(plugins)?.into_iter()).partition(named);
        let found = (found.into_iter().next())
            .ok_or_else(|| EnableError::NotInstalled { name: name.clone() })?;
        if let Some(directory) = found.origin.shadows() {
            return Err(EnableError::Duplicate {
                name: name.clone(),
                directory: directory.to_path_buf(),
            });
        }
        if let Err(source) = found.manifest {
            return Err(EnableError::Manifest {
                name: name.clone(),
                source,
            });
        }
        if let Ok(manifest) = &found.manifest {
            self.alias_free(name, manifest, &found.origin, commands, others)?;
        }
        let lock = self.repositories().lock(LOCK_WAIT)?;
        let mut view = self.repositories().snapshot().map_err(WriteError::from)?;
        let (mut prepared, mut replaced) = (Vec::new(), Vec::new());
        let reader = &mut self.repository().reader();
        let running = &self.running.version;
        for (record_type, shipped) in &found.schemas {
            let expect = match Self::held(reader, record_type, shipped, running)? {
                Held::Same(_) | Held::Linked => continue,
                Held::Absent => Expect::Absent,
                // No older Board downgrades a board.
                Held::Newer(release) => return Err(EnableError::newer(name, record_type, release)),
                Held::Annotated | Held::Other | Held::Unparsed(_) => {
                    replaced.push(record_type.schema_path());
                    Expect::Any
                }
            };
            let path = schema_at(record_type).map_err(|_| EnableError::Schema {
                name: name.clone(),
                record_type: record_type.clone(),
            })?;
            let written = if stamps {
                &stamp(shipped, running)
            } else {
                shipped
            };
            prepared.push(Self::schema(&lock, &mut view, path, expect, written)?);
        }
        let (removed, kept) = self.unused(self.orphans(name, &found.schemas)?, cache)?;
        // The configuration is read again here, so a plugin another process
        // enabled since the board was opened is kept.
        let changed = || EnableError::Changed { name: name.clone() };
        let (blob, mut config, current) =
            config_file(self.repositories()).map_err(|_| changed())?;
        if let Some(enabled) = listing(&found, name, &current.plugins) {
            let fields = config.as_object_mut().ok_or_else(changed)?;
            fields.insert("plugins".to_owned(), serde_json::json!(enabled));
            let path = "/.board/board".parse().map_err(|_| changed())?;
            prepared.push(self.prepare(
                &lock,
                &mut view,
                &mut Schemas::default(),
                &path,
                Expect::Blob(blob),
                &canonical_json(&config).into_bytes(),
            )?);
        }
        let removed_paths = removed.iter().map(|removal| removal.file.clone()).collect();
        if prepared.is_empty() && removed.is_empty() {
            return Ok(EnableReport {
                name: name.clone(),
                put: PutReport::new(Vec::new(), None),
                replaced,
                removed: removed_paths,
                kept,
            });
        }
        let message = format!("Enable the {name} plugin");
        // Replacing or removing schemas rewrites records others wrote, so
        // that commit is marked as a bulk one.
        let message = match crate::Bulk::new(&format!("plugin enable {name}")) {
            Ok(bulk) if !replaced.is_empty() || !removed.is_empty() => bulk.mark(&message),
            _ => message,
        };
        let put = self
            .write_all(lock, &prepared, &removed, &message)
            .map_err(|failure| match failure {
                Failure::Error(error) => EnableError::Put(error),
                Failure::Lines(_) => EnableError::Changed { name: name.clone() },
            })?;
        Ok(EnableReport {
            name: name.clone(),
            put,
            replaced,
            removed: removed_paths,
            kept,
        })
    }

    /// Refuses `manifest`'s alias when it is one of `commands`, Board's
    /// built-in commands, or the name or alias of an enabled plugin among
    /// `others`.
    fn alias_free(
        &self,
        name: &PluginName,
        manifest: &Manifest,
        origin: &Origin,
        commands: &[&str],
        others: Vec<Installed>,
    ) -> Result<(), EnableError> {
        let Some(alias) = &manifest.alias else {
            return Ok(());
        };
        let other = || {
            let enabled = self.aliased(others);
            let named = (enabled.iter()).find(|other| other.name.as_str() == alias.as_str());
            if let Some(other) = named {
                return Some(format!(
                    "the name of the {} plugin, which the board enables",
                    other.name
                ));
            }
            let other = (enabled.iter()).find(|other| other.alias.as_ref() == Some(alias))?;
            Some(format!(
                "the alias of the {} plugin, which the board enables",
                other.name
            ))
        };
        let command = commands.iter().find(|command| **command == alias.as_str());
        let with = command.map(|command| format!("Board's built-in command {command}"));
        let Some(with) = with.or_else(other) else {
            return Ok(());
        };
        let manifest = match origin {
            Origin::Directory(directory) => directory.join(MANIFEST_FILE).display().to_string(),
            Origin::BuiltIn { .. } => "Board's own copy".to_owned(),
        };
        Err(EnableError::AliasConflict {
            name: name.clone(),
            alias: alias.clone(),
            manifest,
            with,
        })
    }

    /// Each schema file in the namespace of the plugin `name` whose type it
    /// does not ship among `shipped`, with that type. A symlink is left alone, since no put
    /// writes through one.
    fn orphans(
        &self,
        name: &PluginName,
        shipped: &[(RecordType, Value)],
    ) -> Result<Vec<(Removal, RecordType)>, EnableError> {
        let directory = format!("{TYPES_DIRECTORY}{name}");
        let entries = (self.repository())
            .walk_under(&Source::WorkingTree, &directory)
            .map_err(WriteError::from)?;
        let orphan = |entry: board_tree::Entry| {
            let record_type = RecordType::of_schema(&entry.path)?;
            let blob = entry.blob.filter(|_| entry.link.is_none())?;
            let held = shipped.iter().any(|(shipped, _)| *shipped == record_type);
            let removal = Removal {
                path: entry.logical?,
                file: entry.path,
                blob,
            };
            (!held).then_some((removal, record_type))
        };
        Ok(entries.into_iter().filter_map(orphan).collect())
    }

    /// Splits `orphans` into the schemas no record in the working tree
    /// uses, and those it keeps for the records that do.
    fn unused(
        &self,
        orphans: Vec<(Removal, RecordType)>,
        cache: Option<&Path>,
    ) -> Result<(Vec<Removal>, Vec<Kept>), EnableError> {
        if orphans.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let quoted: Vec<String> = orphans.iter().map(|(_, t)| format!("'{t}'")).collect();
        // A record type holds only lowercase letters, digits, `-` and `/`,
        // so it needs no escaping inside quotes.
        let sql = format!(
            "SELECT type, count(*) FROM records \
             WHERE source = 'worktree' AND type IN ({}) GROUP BY type",
            quoted.join(", ")
        );
        let index = self.index(cache).map_err(CheckError::from)?;
        let view = self.view(self.snapshot(index, None, Need::View)?.decided);
        let rows = (view.and_then(|view| view.query(&sql, orphans.len(), None, INNER_QUERY_TIME)))
            .map_err(CheckError::from)?
            .rows;
        let used: HashMap<&str, u64> = (rows.iter())
            .filter_map(|row| Some((row[0].as_str()?, row[1].as_u64()?)))
            .collect();
        let (mut removed, mut kept) = (Vec::new(), Vec::new());
        for (removal, record_type) in orphans {
            match used.get(record_type.as_str()) {
                Some(&records) => kept.push(Kept {
                    schema: removal.file,
                    record_type,
                    records,
                }),
                None => removed.push(removal),
            }
        }
        Ok((removed, kept))
    }
}

/// The `plugins` that `.board/board.json` lists once `name` enables
/// `found`, or `None` when the list stays as it is. A board that lists the
/// plugin under no name gets `name` appended. Given the plugin's own name, a
/// former-name entry is replaced in place, so the board stops reaching it by
/// the former name. Given a former name, the entry listed stays.
fn listing(found: &Installed, name: &PluginName, listed: &[PluginName]) -> Option<Vec<PluginName>> {
    let manifest = found.manifest.as_ref().ok()?;
    let mut enabled = listed.to_vec();
    match manifest.enabling(listed) {
        None => enabled.push(name.clone()),
        Some(entry) if entry != name && found.name == name.as_str() => {
            let at = listed.iter().position(|one| one == entry)?;
            enabled[at] = name.clone();
        }
        Some(_) => return None,
    }
    Some(enabled)
}

/// An enable that wrote nothing.
#[derive(Debug, thiserror::Error)]
pub enum EnableError {
    #[error(transparent)]
    Discovery(#[from] DiscoveryError),
    #[error("no plugin named {name} is installed")]
    NotInstalled { name: PluginName },
    #[error("plugin {name} is built into Board and also installed at {}", directory.display())]
    Duplicate {
        name: PluginName,
        directory: PathBuf,
    },
    #[error("the {name} plugin's manifest is refused: {source}")]
    Manifest {
        name: PluginName,
        source: ManifestError,
    },
    #[error(
        "the {name} plugin ships {record_type}, whose path in the board, {}, is too long; shorten the type's name",
        record_type.schema_path()
    )]
    Schema {
        name: PluginName,
        record_type: RecordType,
    },
    #[error(
        "the board holds the {name} plugin's {record_type} at {} as Board {release} wrote it, which is newer than this Board, so nothing was written; run `board upgrade check`, which prints the step that installs the newer Board",
        record_type.schema_path()
    )]
    Newer {
        name: PluginName,
        record_type: RecordType,
        /// The release of the Board that wrote the board's copy.
        release: String,
    },
    #[error(
        "the board changed while the {name} plugin was being enabled, so nothing was written; run the enable again"
    )]
    Changed { name: PluginName },
    #[error("the {name} plugin's alias {alias}, set in {manifest}, is also {with}")]
    AliasConflict {
        name: PluginName,
        alias: Alias,
        /// Where the manifest is, as a message names it.
        manifest: String,
        with: String,
    },
    #[error(transparent)]
    Records(#[from] CheckError),
    #[error(transparent)]
    Put(#[from] PutError),
}

impl EnableError {
    fn newer(name: &PluginName, record_type: &RecordType, release: Version) -> Self {
        Self::Newer {
            name: name.clone(),
            record_type: record_type.clone(),
            release: release.to_string(),
        }
    }

    pub fn code(&self) -> Code {
        match self {
            Self::Discovery(error) => error.code(),
            Self::NotInstalled { .. } => Code::PluginNotInstalled,
            Self::Duplicate { .. } => Code::PluginDuplicate,
            Self::Manifest { source, .. } => source.code(),
            Self::Schema { .. } => Code::PluginBadManifest,
            Self::Newer { .. } => Code::PluginSchemaNewer,
            Self::AliasConflict { .. } => Code::PluginAliasConflict,
            Self::Changed { .. } => Code::PutStale,
            Self::Records(error) => error.code(),
            Self::Put(error) => error.code(),
        }
    }
}

impl From<WriteError> for EnableError {
    fn from(error: WriteError) -> Self {
        Self::Put(error.into())
    }
}

#[cfg(test)]
mod tests;
