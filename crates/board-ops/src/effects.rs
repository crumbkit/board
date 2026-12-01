//! Effects: what only the owner may write, and the pending effects and
//! answers the personal board holds (docs/architecture/writes/effects.md).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use board_model::{
    Answer, Code, EFFECT_TYPE, EFFECT_TYPES, Effect, Fields, LogicalPath, MAX_DECIDE_BYTES,
    MAX_RECORD_BYTES, ObjectId, PUT_OP, PathError, PluginName, RM_OP, Refusal, SEEN_TYPE, Seen,
    canonical_json, record_without_id,
};
use board_tree::{GitError, Removes, Target, Working, WriteError};
use serde_json::Value;

use crate::board::{Board, OpenError};
use crate::put::{Expect, PutError};
use crate::verdict::Admitted;

/// Who asks, and where their pending effects and answers go.
#[derive(Clone, Debug, Default)]
pub struct Asker {
    /// `BOARD_PLUGIN`: the plugin a Board runs inside, if any.
    pub plugin: Option<PluginName>,
    /// The personal board's root, if the known boards file names one. With
    /// none, a plugin's decide is refused.
    pub personal: Option<PathBuf>,
    /// What a mount's `~/` means in the personal board.
    pub home: Option<PathBuf>,
    /// How an approval is signed and checked.
    pub signing: Signing,
    /// Whether the owner's own put under `effects/` needs their
    /// signature (docs/architecture/writes/effects.md). `board put` sets
    /// it; Board's own writes of pending effects and answers do not.
    pub sign_owner_writes: bool,
    /// How the personal board's writes are scanned for credentials, as the
    /// board that asks scans its own, allowing no rule.
    pub credentials: Option<crate::put::Credentials>,
}

/// How the owner signs an approval, and the keys a signature must verify
/// against (docs/architecture/writes/signing.md).
#[derive(Clone, Debug, Default)]
pub struct Signing {
    /// The program run as `<signer> approve <statement-file>`, or `<signer>
    /// sign <statement-file>` for an order, which shows the statement and
    /// prints an SSH signature after Touch ID.
    pub signer: Option<OsString>,
    /// The allowed signers file that lists the owner's key for approvals,
    /// owner's writes and orders.
    pub allowed: Option<PathBuf>,
    /// The attention allowed signers file, which an order is checked
    /// against when Board's own file does not admit its key, for one more
    /// release.
    pub attention_allowed: Option<PathBuf>,
    /// The run's cache directory, where the statement file is written and
    /// where the personal board's index is kept, as the run's other boards
    /// keep theirs.
    pub cache: Option<PathBuf>,
    /// All the signer sees of the environment.
    pub environment: Vec<(&'static str, OsString)>,
}

/// The directories of pending effects, answers and answered effects in the
/// personal board.
const PENDING: &str = "effects/pending";
const SEEN: &str = "effects/seen";
const ANSWERED: &str = "effects/answered";
/// The directory that holds them, in any board.
const EFFECTS: &str = "effects";

/// A request refused by the effects check, or one it could not finish.
#[derive(Debug, thiserror::Error)]
pub enum EffectError {
    #[error("plugin {plugin} may not {op} {path} until the owner answers pending effect {id}")]
    Asked {
        plugin: PluginName,
        op: String,
        path: LogicalPath,
        id: String,
    },
    #[error("plugin {plugin} may not {op} {path}: the owner refused pending effect {id}")]
    Refused {
        plugin: PluginName,
        op: String,
        path: LogicalPath,
        id: String,
    },
    #[error("plugin {plugin} may not {what}; only the owner may, outside a plugin")]
    FromPlugin {
        plugin: PluginName,
        path: Option<LogicalPath>,
        what: String,
    },
    #[error(
        "{path} lands at a file with no logical path, so no pending effect can name it: {source}"
    )]
    Unlanded {
        path: LogicalPath,
        source: PathError,
    },
    #[error("{what}, but the known boards file names no personal board")]
    NoPersonal { what: String },
    #[error("the record at {path} in the personal board is over {MAX_RECORD_BYTES} bytes")]
    TooLarge { path: String },
    #[error("{why}")]
    Unshown { code: Code, why: String },
    #[error("{source}")]
    Resolve { source: Box<WriteError> },
    #[error("no pending effect {id} is in the personal board")]
    NotFound { id: String },
    #[error("the record at /{PENDING}/{id} is not the pending effect {id} names: {why}")]
    Forged { id: String, why: String },
    #[error("pending effect {id} has no good approval signature: {why}")]
    Unsigned { id: String, why: String },
    #[error(
        "the owner's {op} of {path} changes an effect or the board's config and has no good signature: {why}"
    )]
    OwnerUnsigned {
        op: &'static str,
        path: String,
        why: String,
    },
    #[error("the records in {} cannot be read: {source}", directory)]
    Read { directory: String, source: GitError },
    #[error("the personal board cannot be opened: {source}")]
    Open { source: OpenError },
    #[error("the personal board refused a write: {source}")]
    Write { source: Box<PutError> },
    #[error(
        "the put of {path} stores a credential, so it waits for the owner to approve pending effect {id}"
    )]
    CredentialAsked {
        path: LogicalPath,
        id: String,
        superseded: Option<Superseded>,
    },
    /// A put reached through a mount that needs the owner's approval: the
    /// put through the mount files the pending effect once the root board's
    /// lock is released, and refuses with [`EffectError::CredentialAsked`].
    /// It never leaves board-ops.
    #[error(
        "the put of {} stores a credential and waits to ask the owner once the root board's lock is released",
        .0.path()
    )]
    CredentialUnfiled(Box<credential::Asked>),
    #[error("the put of {path} stores a credential, and the owner refused pending effect {id}")]
    CredentialRefused { path: LogicalPath, id: String },
    #[error(
        "the put of {path} stores a credential, and the owner's approval cannot show it: {why}"
    )]
    CredentialUnshown {
        path: LogicalPath,
        code: Code,
        why: String,
    },
}

/// Why the owner's earlier approval of a put that stores a credential no
/// longer applies, so Board asks again with a new effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Superseded {
    /// The content at the path changed since Board asked.
    Stale,
    /// 24 hours passed since Board asked.
    Lapsed,
}

impl EffectError {
    pub fn code(&self) -> Code {
        match self {
            Self::Asked { .. } | Self::CredentialAsked { .. } | Self::CredentialUnfiled(_) => {
                Code::SettingsAsked
            }
            Self::Refused { .. } | Self::CredentialRefused { .. } => Code::SettingsRefused,
            Self::FromPlugin { .. } => Code::SettingsFromPlugin,
            Self::NoPersonal { .. } => Code::SettingsNoPersonal,
            Self::Unlanded { source, .. } => source.code(),
            Self::TooLarge { .. } => Code::JsonTooLarge,
            Self::Unshown { code, .. } | Self::CredentialUnshown { code, .. } => *code,
            Self::Resolve { source } => source.code(),
            Self::NotFound { .. } | Self::Forged { .. } => Code::SettingsNotFound,
            Self::Unsigned { .. } | Self::OwnerUnsigned { .. } => Code::SettingsUnsigned,
            Self::Read { source, .. } => source.code(),
            Self::Open { source } => source.code(),
            Self::Write { source } => source.code(),
        }
    }

    pub fn fields(&self) -> Fields {
        match self {
            Self::Asked {
                plugin, path, id, ..
            }
            | Self::Refused {
                plugin, path, id, ..
            } => Fields {
                plugin: Some(plugin.clone()),
                effect: Some(id.clone()),
                ..Fields::at(path)
            },
            Self::FromPlugin { plugin, path, .. } => Fields {
                plugin: Some(plugin.clone()),
                path: path.clone(),
                ..Fields::default()
            },
            Self::Unlanded { path, .. } | Self::CredentialUnshown { path, .. } => Fields::at(path),
            Self::CredentialUnfiled(asked) => Fields::at(asked.path()),
            Self::CredentialAsked { path, id, .. } | Self::CredentialRefused { path, id } => {
                Fields {
                    effect: Some(id.clone()),
                    ..Fields::at(path)
                }
            }
            Self::NotFound { id } | Self::Forged { id, .. } | Self::Unsigned { id, .. } => Fields {
                effect: Some(id.clone()),
                ..Fields::default()
            },
            Self::OwnerUnsigned { path, .. } => Fields {
                path: path.parse().ok(),
                ..Fields::default()
            },
            Self::Open { source } => source.fields(),
            Self::Write { source } => source.fields(),
            Self::Resolve { source } => source.fields(),
            Self::Read { .. }
            | Self::NoPersonal { .. }
            | Self::TooLarge { .. }
            | Self::Unshown { .. } => Fields::default(),
        }
    }

    pub fn refusal(&self) -> Refusal {
        let refusal = Refusal::new(self.code(), self, &self.fields());
        let shown = [Code::JsonTooLarge, Code::RecordNotARecord].contains(&self.code());
        match self {
            Self::Unshown { .. } if shown => refusal.with_hint(format!("a decide shows the owner a JSON object, or UTF-8 text, of at most {MAX_DECIDE_BYTES} bytes; give the content the op will write")),
            Self::CredentialAsked { id, superseded, .. } => {
                let earlier = match superseded {
                    Some(Superseded::Stale) => "the earlier approval no longer applies, because the content at the path changed since Board asked; ",
                    Some(Superseded::Lapsed) => "the earlier approval no longer applies, because 24 hours passed since Board asked; ",
                    None => "",
                };
                refusal.with_hint(format!("{earlier}the owner runs `board answer {id} approve`, which asks for Touch ID, or `board answer {id} refuse`; then run the same put again within 24 hours"))
            }
            Self::CredentialUnshown { .. } => refusal.with_hint(format!("the owner's approval shows the put's UTF-8 text, with each credential redacted, in at most {MAX_DECIDE_BYTES} bytes; store a shorter UTF-8 file, or remove the value; nothing was written")),
            Self::CredentialRefused { id, .. } => refusal.with_hint(format!("remove the credential. The refusal binds only pending effect {id}: it does not stop a later put of the same bytes, which asks again with a new effect once its ask record is gone or 24 hours have passed. To approve this effect instead, the owner removes /effects/seen/{id} in the personal board and runs the same put again, which files pending effect {id} again while its ask record stands and has not lapsed, then answers it")),
            // The personal board's own writes allow no rule.
            Self::Write { source } if source.code() == Code::PutCredential => refusal.with_hint("remove the credential from the answer's reason or the text the decide shows; the personal board's writes of answers and pending effects take no --allow-credential"),
            _ => refusal,
        }
    }
}

/// The record at `relative` in `board`'s working tree, if it reads as JSON
/// of type `record_type`.
fn read_record(
    board: &Board,
    relative: &str,
    record_type: &str,
) -> Result<Option<Value>, EffectError> {
    Ok(read_held(board, relative, record_type)?.map(|(value, _)| value))
}

/// [`read_record`], with the blob the file holds. The record's `$id`, which
/// a board whose ids are on gives it, is left out, as a get leaves it out,
/// so that an effect or an answer reads as its type.
fn read_held(
    board: &Board,
    relative: &str,
    record_type: &str,
) -> Result<Option<(Value, ObjectId)>, EffectError> {
    let read = board.repository().read_working(format!("{relative}.json"));
    let failed = |source| EffectError::Read {
        directory: relative.to_owned(),
        source,
    };
    Ok(match read.map_err(failed)? {
        Working::Read(contents) => record_without_id(&contents.bytes)
            .ok()
            .filter(|value| value.get("$type").and_then(Value::as_str) == Some(record_type))
            .map(|value| (value, contents.blob)),
        Working::Missing => None,
        Working::TooLarge => {
            return Err(EffectError::TooLarge {
                path: format!("/{relative}"),
            });
        }
    })
}

impl Asker {
    /// The personal board, opened, which `what` needs. Its puts read the
    /// index kept under the run's cache, as the run's other boards do, so
    /// that writing an effect or an answer into a board whose ids are on
    /// refreshes a warm index rather than building one in memory.
    pub(crate) fn personal(&self, what: impl FnOnce() -> String) -> Result<Board, EffectError> {
        let root =
            (self.personal.as_ref()).ok_or_else(|| EffectError::NoPersonal { what: what() })?;
        let mut board =
            Board::open(root, self.home.clone()).map_err(|source| EffectError::Open { source })?;
        board.index_in(self.signing.cache.clone());
        if let Some(credentials) = &self.credentials {
            board.scan_with(credentials.clone());
        }
        Ok(board)
    }
}

/// The owner's answer to `effect`, if they gave one. An approval counts
/// only with the owner's signature of it, checked against `allowed`.
fn seen(
    personal: &Board,
    effect: &Effect,
    allowed: Option<&Path>,
) -> Result<Option<Answer>, EffectError> {
    let id = effect.id();
    let value = read_record(personal, &format!("{SEEN}/{id}"), SEEN_TYPE)?;
    let Some(seen) = value.and_then(|value| Seen::from_value(&value).ok()) else {
        return Ok(None);
    };
    if seen.answer == Answer::Approve {
        let signature = seen.signature.as_deref().unwrap_or_default();
        verified(effect, allowed, signature)?;
    }
    Ok(Some(seen.answer))
}

/// Checks that `signature` is the owner's signature of `effect`'s
/// approval, by a key the allowed signers file lists.
#[expect(
    clippy::disallowed_methods,
    reason = "board-ops's effects module is the one caller of the verifier"
)]
fn verified(effect: &Effect, allowed: Option<&Path>, signature: &str) -> Result<(), EffectError> {
    let unsigned = |why: String| EffectError::Unsigned {
        id: effect.id(),
        why,
    };
    if signature.is_empty() {
        return Err(unsigned("the answer holds no signature".to_owned()));
    }
    let allowed = allowed.ok_or_else(|| unsigned("no allowed signers file is named".to_owned()))?;
    board_plugin::verify(allowed, &effect.approval(), signature)
        .map_err(|error| unsigned(error.to_string()))
}

/// Writes `effect` at its id in the personal board, unless an effect is
/// already there or the owner has answered it, which they may have done
/// since the answer was read.
fn hold(personal: &Board, effect: &Effect) -> Result<String, EffectError> {
    let id = effect.id();
    let answered = read_record(personal, &format!("{SEEN}/{id}"), SEEN_TYPE)?.is_some();
    if !answered && read_record(personal, &format!("{PENDING}/{id}"), EFFECT_TYPE)?.is_none() {
        let path: LogicalPath = format!("/{PENDING}/{id}")
            .parse()
            .expect("an effect id is 64 hex digits, so the path is well formed");
        let value = serde_json::to_value(effect).expect("an effect serializes");
        personal
            .put(&path, Expect::Any, canonical_json(&value).as_bytes())
            .map_err(|source| EffectError::Write {
                source: Box::new(source),
            })?;
    }
    Ok(id)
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

/// What a checked write does to the file it lands in: puts `canonical`,
/// admitted as `admitted` in `shape`, or removes the file.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Change<'a> {
    Put(&'a [u8], &'a Admitted, Shape),
    Remove(Removes),
}

impl Change<'_> {
    const fn op(self) -> &'static str {
        match self {
            Self::Put(..) => PUT_OP,
            Self::Remove { .. } => RM_OP,
        }
    }

    /// The shape of the file at `on_disk`: a removed file is a record when
    /// its name is one.
    fn shape(self, on_disk: &str) -> Shape {
        match self {
            Self::Put(_, _, shape) => shape,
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

/// What a plugin's put or removal would do that only the owner does,
/// given the path it was given, the file it lands in and its logical path:
/// change a path that is not ASCII, change where [`protected`] says, put or
/// remove a link or mount, or put an effect or seen record in any board.
fn owners(
    (given, on_disk, path): (&str, &str, &LogicalPath),
    change: Change<'_>,
) -> Option<String> {
    let verb = change.verb();
    if !given.is_ascii() {
        return Some(format!("{verb} /{given}, whose path is not ASCII"));
    }
    if let Some(area) = protected(on_disk, change.shape(on_disk)) {
        return Some(format!("{verb} {path}, in {area}"));
    }
    let (admitted, shape) = match change {
        Change::Put(_, admitted, shape) => (admitted, shape),
        Change::Remove(removes) => {
            return (removes == Removes::Pointer)
                .then(|| format!("remove the link or mount {path}"));
        }
    };
    if admitted.pointer {
        return Some(format!("put the link or mount {path}"));
    }
    let kind = admitted.value.get("$type").and_then(Value::as_str);
    kind.filter(|kind| shape == Shape::Record && EFFECT_TYPES.contains(kind))
        .map(|kind| format!("put {path}, a {kind} record"))
}

/// The logical path of the file at `on_disk`, a working-tree path, put as
/// `shape`: a record's file without its `.json`.
fn landed(on_disk: &str, shape: Shape) -> String {
    let record = on_disk
        .strip_suffix(".json")
        .filter(|_| shape != Shape::File);
    format!("/{}", record.unwrap_or(on_disk))
}

/// Whether the owner's put of the file given as `given`, which lands at
/// `on_disk`, both working-tree paths, changes the pending effects or
/// answers, and so needs their signature: a file under `effects/`, in any
/// case, or one whose first directory is not ASCII, which a file system may
/// fold to `effects`. It holds in every board, because which board is the
/// personal one is named by a file the caller chooses.
fn owner_signs(given: &str, on_disk: &str) -> bool {
    [given, on_disk].into_iter().any(|file| {
        let file = file.to_ascii_lowercase();
        let mut parts = file.split('/');
        let first = parts.next().unwrap_or_default();
        (first == EFFECTS || !first.is_ascii()) && parts.next().is_some()
    })
}

/// Whether `change`, to the file given as `given` that lands at `on_disk`,
/// removes the board's config, `.board/board.json`, in any case. Without
/// it the board no longer opens.
fn removes_config(change: &Change<'_>, given: &str, on_disk: &str) -> bool {
    matches!(change, Change::Remove(_))
        && [given, on_disk]
            .iter()
            .any(|file| file.eq_ignore_ascii_case(".board/board.json"))
}

/// Where only the owner writes, when the file at `file`, a working-tree
/// path, lies there: `.board/` in any board, which holds its config,
/// types and plugins, apart from a new schema a batch line adds to
/// `.board/types/`, and `effects/` in any board, as [`owner_signs`] matches
/// it, because which board is the personal one is named by a file the caller
/// chooses. `None` elsewhere.
fn protected(file: &str, shape: Shape) -> Option<&'static str> {
    let lower = file.to_ascii_lowercase();
    let under = |directory: &str| lower.starts_with(&format!("{directory}/"));
    if under(".board") && !(shape == Shape::Schema && under(".board/types")) {
        Some(".board")
    } else if owner_signs(file, file) {
        Some("effects, which holds the owner's pending effects and answers")
    } else {
        None
    }
}

impl Board {
    /// Who asks, when a plugin does.
    pub fn ask_as(&mut self, mut asker: Asker) {
        if asker.credentials.is_none() {
            asker.credentials = self
                .credentials
                .as_ref()
                .map(crate::put::Credentials::unallowed);
        }
        self.asker = asker;
    }

    /// Checks `change`, a put or removal of `target`, the file it lands in.
    /// Under `BOARD_PLUGIN` it is refused where only the owner writes, which
    /// is decided on disk, so a path spelled in another case reaches the file
    /// it writes. Without a plugin the change is made, once the owner signs
    /// it if [`owner_signs`].
    pub(crate) fn gate(&self, target: &Target, change: Change<'_>) -> Result<(), PutError> {
        let Some(plugin) = &self.asker.plugin else {
            return self.owner_put(target, change);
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

    /// Checks the owner's own `change` to `target`. One that
    /// [`owner_signs`] or [`removes_config`] needs the owner to sign
    /// [`Effect::owner_write`] now,
    /// with Touch ID, while the put holds the lock; Board keeps no
    /// signature of it. A put whose content holds a credential is refused
    /// before the statement is built, so the statement never holds one.
    #[expect(
        clippy::disallowed_methods,
        reason = "board-ops's effects module builds the owner-write statement it signs"
    )]
    fn owner_put(&self, target: &Target, change: Change<'_>) -> Result<(), PutError> {
        if !self.asker.sign_owner_writes {
            return Ok(());
        }
        let on_disk = self.repository().landing(&target.path);
        if !owner_signs(&target.path, &on_disk) && !removes_config(&change, &target.path, &on_disk)
        {
            return Ok(());
        }
        let landed = landed(&on_disk, change.shape(&on_disk));
        let unsigned = |why: String| EffectError::OwnerUnsigned {
            op: change.op(),
            path: landed.clone(),
            why,
        };
        if let Change::Put(canonical, ..) = change {
            let shown = (landed.parse().ok()).unwrap_or_else(LogicalPath::root);
            self.refuse_any_credential(&shown, &target.path, canonical)?;
        }
        let (mut record, mut text) = (None, None);
        if let Change::Put(canonical, admitted, shape) = change {
            if shape == Shape::File {
                text = Some(std::str::from_utf8(canonical).map_err(|_| {
                    unsigned("its bytes are not UTF-8, so no statement can show them".to_owned())
                })?);
            } else {
                record = Some(&admitted.value);
            }
        }
        let root = root(self);
        let statement = Effect::owner_write(&root, change.op(), &landed, record, text);
        decide::signature(&self.asker.signing, Path::new(&root), &statement)
            .map(|_| ())
            .map_err(|why| unsigned(why).into())
    }
}

/// The root of a board, as an effect names it: its canonical directory.
fn root(board: &Board) -> String {
    board.repository().path().display().to_string()
}

mod credential;
mod decide;
mod order;
mod write;

pub(crate) use credential::Approval;
pub use decide::{AnswerReport, DecideReport, Shown, answer};
pub use order::{SignOrderError, VerifyOrderError};
pub(crate) use order::{legacy, order_signers, sign_order, verify_order};
pub use write::OwnerWriteError;
pub(crate) use write::{sign_owner_write, verify_owner_write};

#[cfg(test)]
mod tests;
