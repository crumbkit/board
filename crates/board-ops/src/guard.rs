//! What a plugin may not write: `.board/` in any board, apart from a new
//! schema a batch line adds, a path that is not ASCII, and a link or mount.
//! Only a person, outside a plugin, writes there (docs/architecture/writes.md).

use board_model::{Code, Fields, LogicalPath, PluginName, Refusal};
use board_tree::{Removes, Target};

use crate::board::Board;
use crate::put::PutError;
use crate::verdict::Admitted;

/// Who writes, and how their writes are scanned for credentials.
#[derive(Clone, Debug, Default)]
pub struct Asker {
    /// `BOARD_PLUGIN`: the plugin a Board runs inside, if any.
    pub plugin: Option<PluginName>,
    /// How a board this one opens again scans its writes for credentials,
    /// as this board scans its own.
    pub credentials: Option<crate::put::Credentials>,
}

/// A plugin's write refused because only a person writes there.
#[derive(Debug, thiserror::Error)]
pub enum EffectError {
    #[error("plugin {plugin} may not {what}; only the owner may, outside a plugin")]
    FromPlugin {
        plugin: PluginName,
        path: Option<LogicalPath>,
        what: String,
    },
}

impl EffectError {
    pub fn code(&self) -> Code {
        match self {
            Self::FromPlugin { .. } => Code::SettingsFromPlugin,
        }
    }

    pub fn fields(&self) -> Fields {
        match self {
            Self::FromPlugin { plugin, path, .. } => Fields {
                plugin: Some(plugin.clone()),
                path: path.clone(),
                ..Fields::default()
            },
        }
    }

    pub fn refusal(&self) -> Refusal {
        Refusal::new(self.code(), self, &self.fields())
    }
}

/// What a checked put writes: a record, a file put with `--file`, or a
/// schema a batch line adds, which `prepare_type` has already refused if it
/// changes one the board holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Shape {
    Record,
    File,
    Schema,
}

/// What a checked write does to the file it lands in: puts a record or
/// file admitted as `admitted` in `shape`, or removes the file.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Change<'a> {
    Put(&'a Admitted, Shape),
    Remove(Removes),
}

impl Change<'_> {
    /// The shape of the file at `on_disk`: a removed file is a record when
    /// its name is one.
    fn shape(self, on_disk: &str) -> Shape {
        match self {
            Self::Put(_, shape) => shape,
            Self::Remove { .. } if board_model::is_json_file(on_disk) => Shape::Record,
            Self::Remove { .. } => Shape::File,
        }
    }

    const fn verb(self) -> &'static str {
        match self {
            Self::Put(..) => "write",
            Self::Remove { .. } => "remove",
        }
    }
}

/// The logical path of the file at `on_disk`, a working-tree path, put as
/// `shape`: a record's file without its `.json`.
fn landed(on_disk: &str, shape: Shape) -> String {
    let record = on_disk
        .strip_suffix(".json")
        .filter(|_| shape != Shape::File);
    format!("/{}", record.unwrap_or(on_disk))
}

/// Whether the file at `file`, a working-tree path, lies in `.board/`, in
/// any case, apart from a new schema a batch line adds to `.board/types/`.
fn protected(file: &str, shape: Shape) -> bool {
    let lower = file.to_ascii_lowercase();
    let under = |directory: &str| lower.starts_with(&format!("{directory}/"));
    under(".board") && !(shape == Shape::Schema && under(".board/types"))
}

/// What a plugin's put or removal would do that only a person does, given
/// the path it was given, the file it lands in and its logical path: change
/// a path that is not ASCII, change `.board/`, or put or remove a link or
/// mount.
fn owners(
    (given, on_disk, path): (&str, &str, &LogicalPath),
    change: Change<'_>,
) -> Option<String> {
    let verb = change.verb();
    if !given.is_ascii() {
        return Some(format!("{verb} /{given}, whose path is not ASCII"));
    }
    if protected(on_disk, change.shape(on_disk)) {
        return Some(format!("{verb} {path}, in .board"));
    }
    match change {
        Change::Put(admitted, _) => admitted
            .pointer
            .then(|| format!("put the link or mount {path}")),
        Change::Remove(removes) => {
            (removes == Removes::Pointer).then(|| format!("remove the link or mount {path}"))
        }
    }
}

impl Board {
    /// Who writes, when a plugin does.
    pub fn ask_as(&mut self, mut asker: Asker) {
        if asker.credentials.is_none() {
            asker.credentials.clone_from(&self.credentials);
        }
        self.asker = asker;
    }

    /// Checks `change`, a put or removal of `target`, the file it lands in.
    /// Under `BOARD_PLUGIN` it is refused where only a person writes, which
    /// is decided on disk, so a path spelled in another case reaches the file
    /// it writes. Without a plugin the change is made.
    pub(crate) fn gate(&self, target: &Target, change: Change<'_>) -> Result<(), PutError> {
        let Some(plugin) = &self.asker.plugin else {
            return Ok(());
        };
        let on_disk = self.repository().landing(&target.path);
        let landed = landed(&on_disk, change.shape(&on_disk));
        let Ok(path) = landed.parse::<LogicalPath>() else {
            return Err(EffectError::FromPlugin {
                plugin: plugin.clone(),
                path: None,
                what: format!("{} {landed}, which is not a logical path", change.verb()),
            }
            .into());
        };
        let landing = (target.path.as_str(), on_disk.as_str(), &path);
        match owners(landing, change) {
            Some(what) => Err(EffectError::FromPlugin {
                plugin: plugin.clone(),
                path: Some(path),
                what,
            }
            .into()),
            None => Ok(()),
        }
    }
}
