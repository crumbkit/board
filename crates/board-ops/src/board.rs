//! Finding and opening a board (docs/architecture.md, Boards and entries).

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use board_model::{Code, Location, LogicalPath, Object, ObjectId, PluginName, Source, Types};
use board_tree::{Checkout, Repositories, Repository, ResolveError, latest};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use crate::guard::Asker;
use crate::host::BuiltIn;
use crate::id::CONFIG_FILE;
use crate::trace::Trace;
use crate::version::{MinBoard, Running};
pub use listed::{Named, Refuse};
pub use open::OpenError;
use open::{CONFIG_PATH, config_problem, parse_config};
pub(crate) use open::{config_file, read_config};

/// The top-level fields this version of Board recognises in `.board/board.json`.
const KNOWN_CONFIG_FIELDS: &[&str] = &[
    "$type",
    "commit_on_put",
    "plugins",
    "plugin_paths",
    "store",
    "min_board",
    "types",
    "refuse",
    "leave_out",
];

/// `.board/board.json`, a `board/config/v1`, `v2` or `v3` record.
#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(rename = "$type")]
    _tag: IgnoredAny,
    #[serde(default = "commits_on_put")]
    pub commit_on_put: bool,
    #[serde(default)]
    pub plugins: Vec<PluginName>,
    /// Logical board paths (such as `"/repos/team-plugins/plugins"`) whose
    /// subdirectories provide shared Starlark plugin folders (mounted plugin
    /// packs). Evaluated after board-local `/plugins/` and user-global plugins,
    /// and ahead of built-in plugins.
    #[serde(default)]
    pub plugin_paths: Vec<LogicalPath>,
    /// Where bytes held outside the tree go (docs/architecture/attachments.md).
    #[serde(default)]
    pub store: Option<Store>,
    /// The oldest Board that may write this board, which every older Board
    /// refuses to write or sync (docs/architecture/writes/minimum.md).
    #[serde(default)]
    pub min_board: Option<MinBoard>,
    /// The path patterns that give this board's own Markdown and JSON files
    /// a type (docs/architecture/records/typing.md).
    #[serde(default)]
    pub types: Types,
    /// The codes this board keeps as refusals although Board would write
    /// the record and warn (docs/architecture/writes.md, Warnings). Only a
    /// `board/config/v2` holds it.
    #[serde(default)]
    pub refuse: Vec<Refuse>,
    /// The degraded entries `check` leaves out; only a `board/config/v3` holds it.
    #[serde(default)]
    pub leave_out: Vec<Refuse>,
    /// Unknown top-level fields present in `.board/board.json` that this
    /// version of Board ignored on open, sorted and deduplicated.
    #[serde(skip)]
    pub unknown_fields: Vec<String>,
}

/// The object store a board uploads large and binary files to.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Store {
    pub backend: Backend,
    /// For `directory`, the directory's path, absolute or relative to the
    /// board's root.
    pub location: String,
}

/// The backends Board offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    Directory,
}

fn commits_on_put() -> bool {
    true
}

impl Config {
    /// The board's own id, which `min_board` holds once it is written
    /// (docs/architecture/records/board-id.md).
    pub fn board_id(&self) -> Option<&board_model::BoardId> {
        self.min_board.as_ref().and_then(MinBoard::board_id)
    }

    /// Whether `refuse` keeps `code` a refusal at the physical `path`, as
    /// `listed` matches it.
    pub fn refuses(&self, code: Code, path: &str) -> bool {
        listed::listed(&self.refuse, code, path)
    }

    /// Whether `value` is a strictly valid configuration for this Board: a
    /// `board/config` record that [`Config::from_value`] admits and whose
    /// top-level fields are all known to this version of Board.
    pub(crate) fn holds(value: &Value) -> bool {
        (value.get("$type").and_then(Value::as_str)).is_some_and(board_model::is_config_type)
            && Self::from_value(value).is_some_and(|config| config.unknown_fields.is_empty())
    }

    /// The configuration a parsed `board/config` record holds. Unknown
    /// top-level fields are accepted and recorded in `unknown_fields` so older
    /// Boards can still open boards configured by newer versions. A plugin
    /// enabled twice is refused, and so are duplicate `plugin_paths`,
    /// `plugin_paths` naming `/` or anything under `/.board`, a `refuse` list
    /// in a v1 record, a `leave_out` list before v3 and a `leave_out` entry
    /// with no paths.
    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let mut config = Self::deserialize(value).ok()?;
        let v3 = value["$type"] == board_model::CONFIG_V3_TYPE;
        let unfit = |entry: &Refuse| !v3 || entry.paths.as_ref().is_none_or(Vec::is_empty);
        if (value["$type"] == board_model::CONFIG_TYPE && !config.refuse.is_empty())
            || config.leave_out.iter().any(unfit)
        {
            return None;
        }
        let mut plugins: Vec<&PluginName> = config.plugins.iter().collect();
        plugins.sort();
        plugins.dedup();
        if plugins.len() != config.plugins.len() {
            return None;
        }
        let invalid_pack = |path: &LogicalPath| {
            path.as_str() == "/"
                || path
                    .segments()
                    .any(|segment| segment.eq_ignore_ascii_case(".board"))
        };
        if config.plugin_paths.iter().any(invalid_pack) {
            return None;
        }
        let mut pack_paths: Vec<&LogicalPath> = config.plugin_paths.iter().collect();
        pack_paths.sort();
        pack_paths.dedup();
        if pack_paths.len() != config.plugin_paths.len() {
            return None;
        }
        if let Some(object) = value.as_object() {
            let mut unknown: Vec<String> = object
                .keys()
                .filter(|key| !KNOWN_CONFIG_FIELDS.contains(&key.as_str()))
                .cloned()
                .collect();
            unknown.sort();
            unknown.dedup();
            config.unknown_fields = unknown;
        }
        Some(config)
    }
}

/// Cached `Types` keyed by optional commit and optional mount path.
type TypesCache = HashMap<(Option<ObjectId>, Option<String>), Arc<Types>>;

/// An open board: the working tree of its repository, the repositories its
/// mounts name, and its configuration.
#[derive(Debug)]
pub struct Board {
    repositories: Repositories,
    config: Config,
    pub(crate) trace: RefCell<Trace>,
    pub(crate) asker: Asker,
    pub(crate) built_in: BuiltIn,
    pub(crate) user_plugins_dir: Option<PathBuf>,
    /// The names of `built_in`, read once: see [`Board::built_in_names`].
    pub(crate) built_in_names: OnceCell<Vec<String>>,
    /// What built the code that decides, keying index decisions.
    pub(crate) build: &'static str,
    /// The Board this run is, which `min_board` is compared with.
    pub(crate) running: Running,
    /// The mount whose checkout this run started in, when Board found the
    /// board through it: see [`Board::started_in`].
    started: Option<(LogicalPath, PathBuf)>,
    /// How this run's puts write, which a put through a mount takes whole.
    pub(crate) writing: Writing,
    /// Runs before each attempt to move HEAD for a put's commit. Nothing in
    /// production; a test uses it to move HEAD at that moment.
    pub(crate) between: Between,
    /// Where a put reads the index to refresh a plugin's schemas: see
    /// [`Board::index_in`].
    pub(crate) cache: Option<PathBuf>,
    /// How a write is scanned for credentials: see [`Board::scan_with`].
    /// None scans nothing.
    pub(crate) credentials: Option<crate::put::Credentials>,
    /// The `types` of the working tree, under `(None, None)`, and of each
    /// commit and optional mount path a run has read them in: see
    /// [`Board::types_for`].
    types: RefCell<TypesCache>,
    /// How long a run waits for a busy index's write lock: see
    /// [`Board::lock_limit`]. A test shortens it.
    pub(crate) lock_wait: crate::index::LockWait,
}

/// How a run's puts write: what marks their commits, what they drop and
/// whether they warn, and the warnings each commit carries. A put through
/// a mount gives the mounted board the whole of it, so a field added here
/// reaches that put too.
#[derive(Clone, Debug, Default)]
pub(crate) struct Writing {
    /// Why this run's commits touch many files, which each commit gives in
    /// a `Board-Bulk:` trailer: see [`Board::mark_bulk`].
    pub(crate) bulk: Option<crate::Bulk>,
    /// The plugin whose starlark writes this run's commits hold, which each
    /// commit gives in a `Board-Plugin:` trailer: see
    /// [`Board::mark_traced`].
    pub(crate) traced: Option<crate::PluginTrailer>,
    /// Whether a put drops each field its schema does not name: see
    /// [`Board::drop_unnamed_fields`].
    pub(crate) drops_unnamed_fields: bool,
    /// Whether a put refuses what it would otherwise write with a warning:
    /// see [`Board::put_strictly`].
    pub(crate) strict: bool,
    /// A `--bulk` reason no trailer can hold, which the board that writes
    /// judges against its own `refuse` list: see
    /// [`Board::refuses_bulk_reason`].
    pub(crate) bad_bulk_reason: Option<String>,
    /// The warning for that reason, which each commit's first write
    /// carries: see [`Board::mark_bulk_reason`].
    pub(crate) bulk_warning: Option<crate::put::Warning>,
    /// In a board a put reaches through a mount, the paths its warnings
    /// show the caller: see [`Board::warned`].
    pub(crate) through: Option<crate::put::ShownThrough>,
}

/// What a put runs, given the attempt number, after staging its commit and
/// before moving HEAD to it.
pub(crate) struct Between(Box<dyn Fn(usize) + Send>);

impl Between {
    pub(crate) fn new(run: impl Fn(usize) + Send + 'static) -> Self {
        Self(Box::new(run))
    }

    pub(crate) fn run(&self) -> &dyn Fn(usize) {
        &*self.0
    }
}

impl Default for Between {
    fn default() -> Self {
        Self::new(|_| {})
    }
}

impl std::fmt::Debug for Between {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Between")
    }
}

// Board must stay `Send` so that a caller can move it to another thread, as
// a server adapter would. gix's `parallel` feature makes its repositories
// `Send`; without it this fails to compile. A Board is not `Sync`: gix keeps
// per-repository caches in `RefCell`s.
const _: () = {
    const fn send<T: Send>() {}
    send::<Board>();
};

impl Board {
    /// Opens the board whose root is `start` or the nearest directory above
    /// it holding `.board/board.json`. That directory must be the root of its
    /// repository's working tree. `home` is what a mount's `~/` means.
    pub fn open(start: &Path, home: Option<PathBuf>) -> Result<Self, OpenError> {
        let not_found = || {
            let start = start.to_path_buf();
            match board_tree::repository_root(&start) {
                Some(_) => OpenError::NotFound { start },
                None => OpenError::NoRepository { start },
            }
        };
        let root = board_tree::discover(start).ok_or_else(not_found)?;
        if !board_tree::is_repository_root(&root) {
            return Err(not_found());
        }
        let repositories =
            Repositories::open(&root, home).map_err(|source| OpenError::Git { source })?;
        if repositories.root().path() != root {
            return Err(not_found());
        }
        let config = match config_file(&repositories) {
            Ok((_, _, config)) => config,
            // A symlink on the way is named, rather than the configuration.
            Err(Some(source @ ResolveError::Symlink { .. })) => {
                return Err(OpenError::Symlink { root, source });
            }
            Err(_) => {
                let detail = config_problem(&repositories);
                return Err(OpenError::Config { root, detail });
            }
        };
        let mut board = Self {
            repositories,
            config,
            trace: RefCell::default(),
            asker: Asker::default(),
            built_in: BuiltIn::default(),
            user_plugins_dir: None,
            built_in_names: OnceCell::new(),
            build: "",
            running: crate::version::declared(),
            started: None,
            writing: Writing::default(),
            between: Between::default(),
            cache: None,
            credentials: None,
            types: RefCell::default(),
            lock_wait: crate::index::LockWait::DEFAULT,
        };
        board.gate_writes();
        Ok(board)
    }

    /// Opens the same board again, reusing its already-opened repositories
    /// while re-reading `.board/board.json`. Falls back to [`Self::open_beside`]
    /// if the configuration cannot be read, so error reporting stays identical.
    pub(crate) fn reopen_self(&self) -> Result<Self, OpenError> {
        let repositories = self.repositories.reopen();
        let Ok((_, _, config)) = config_file(&repositories) else {
            let mut board = self.open_beside(self.repository().path())?;
            board.built_in = self.built_in;
            board.build = self.build;
            board.writing.traced.clone_from(&self.writing.traced);
            board.lock_wait = self.lock_wait;
            if let Some(checkout) = self.repositories.checkout().cloned() {
                board.read_checkout(checkout);
            }
            return Ok(board);
        };
        let mut board = Self {
            repositories,
            config,
            trace: RefCell::default(),
            asker: Asker::default(),
            built_in: self.built_in,
            user_plugins_dir: self.user_plugins_dir.clone(),
            built_in_names: OnceCell::new(),
            build: self.build,
            running: self.running.clone(),
            started: None,
            writing: Writing {
                traced: self.writing.traced.clone(),
                ..Writing::default()
            },
            between: Between::default(),
            cache: self.cache.clone(),
            credentials: self.credentials.clone(),
            types: RefCell::default(),
            lock_wait: self.lock_wait,
        };
        board.gate_writes();
        Ok(board)
    }

    /// Opens the board at `start` as this one is running, preserving write gates.
    pub(crate) fn open_beside(&self, start: &Path) -> Result<Self, OpenError> {
        let home = self.repositories().home().map(Into::into);
        let mut board = Self::open(start, home)?;
        board.running_as(self.running.clone());
        board.cache.clone_from(&self.cache);
        board.credentials.clone_from(&self.credentials);
        board.user_plugins_dir.clone_from(&self.user_plugins_dir);
        Ok(board)
    }

    /// Names the Board this run is. A board whose `min_board` this Board is
    /// older than refuses every write and sync from now on.
    pub(crate) fn running_as(&mut self, running: Running) {
        self.running = running;
        self.gate_writes();
    }

    /// Refuses writes in the repositories when `min_board` is newer than
    /// the running version, and lifts the refusal when it is not.
    fn gate_writes(&mut self) {
        let gate = (self.config.min_board.as_ref()).and_then(|minimum| minimum.gate(&self.running));
        self.repositories.gate_writes(gate);
    }

    /// Reads the index kept under `cache` when a put must find the records
    /// that need a plugin's older schemas, rather than one built in memory.
    pub fn index_in(&mut self, cache: Option<PathBuf>) {
        self.cache = cache;
    }

    /// Marks every commit this board makes from now on as a bulk one,
    /// whose message ends in the trailer `Board-Bulk: <reason>`.
    pub fn mark_bulk(&mut self, bulk: crate::Bulk) {
        self.writing.bulk = Some(bulk);
    }

    /// Marks each commit this board makes as caused by the starlark code of the plugin
    /// `code`, with a `Board-Plugin:` trailer.
    pub fn mark_traced(&mut self, code: crate::PluginTrailer) {
        self.writing.traced = Some(code);
    }

    pub fn repository(&self) -> &Repository {
        self.repositories.root()
    }

    pub fn repositories(&self) -> &Repositories {
        &self.repositories
    }

    /// Reads the mount pointer `checkout` names at its commit for the rest
    /// of this run, instead of the commit the pointer pins, and refuses
    /// every write.
    pub(crate) fn read_checkout(&mut self, checkout: Checkout) {
        self.repositories.read_at(checkout);
    }

    /// Records that this run started in `directory`, in a checkout of the
    /// repository the mount at `mount` reads.
    pub(crate) fn started_from(&mut self, mount: LogicalPath, directory: PathBuf) {
        self.started = Some((mount, directory));
    }

    /// The checkout of a mounted repository this run started in, when Board
    /// found the board through that mount and reads it at its pin. A run
    /// under `--checkout`, or one started in the board's own tree, has
    /// none. HEAD is read on each call, and the working tree only when
    /// [`StartedIn::uncommitted`] is asked.
    pub fn started_in(&self) -> Option<StartedIn> {
        if self.repositories.checkout().is_some() {
            return None;
        }
        let (mount, directory) = self.started.as_ref()?;
        Some(StartedIn {
            mount: mount.clone(),
            head: board_tree::head_of(directory)?,
            directory: directory.clone(),
        })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Unknown top-level fields in `.board/board.json` ignored by this version
    /// of Board on open, sorted and deduplicated.
    pub fn unknown_config_fields(&self) -> &[String] {
        &self.config.unknown_fields
    }

    /// The `types` that `location`'s board gives its files, overlaid with
    /// this board's matching `under` items when `location` lies under a mount.
    ///
    /// When the same commit is mounted at multiple paths, `walk_mounts`
    /// deduplicates identical commits by their canonical first mount route.
    pub(crate) fn types_for(&self, location: &board_model::Location) -> Arc<Types> {
        let mount = location.mounts().pop();
        self.types_at(&location.board, mount.as_ref().map(LogicalPath::as_str))
    }

    /// The `types` that `board` gives its own files, overlaid with this
    /// board's matching `under` items when `mount` is given.
    pub(crate) fn types_at(&self, board: &board_model::Board, mount: Option<&str>) -> Arc<Types> {
        self.types_from(&board.source, mount, |commit| {
            Some(self.read_config_at(board, commit)?.types)
        })
    }

    /// The `$type` of the record `blob` holds at `location`, read with the
    /// `types` of the board that holds it.
    pub(crate) fn read_type(
        &self,
        root: &mut board_tree::Reader<'_>,
        location: &board_model::Location,
        blob: ObjectId,
    ) -> Option<board_model::RecordType> {
        let types = self.types_for(location);
        crate::snapshot::read_type(self.repositories(), root, (location, blob, &types))
    }

    /// [`Board::types_at`] for `source`, a source in `repository` whose
    /// walk listed `entries`, reading its configuration's blob from them so
    /// that no tree is read again.
    ///
    /// `walk_mounts` deduplicates identical commits by their canonical first
    /// mount route, so `mount` is that route when a commit is mounted more
    /// than once.
    pub(crate) fn types_listed(
        &self,
        repository: &Repository,
        source: &Source,
        mount: Option<&str>,
        entries: &[board_tree::Entry],
    ) -> Arc<Types> {
        self.types_from(source, mount, |_| {
            let entry = entries.iter().find(|entry| entry.path == CONFIG_FILE)?;
            let contents = repository.reader().read(source, CONFIG_FILE, entry.blob?);
            Some(parse_config(CONFIG_FILE, &contents.ok()??.bytes)?.types)
        })
    }

    /// The `types` of `source`, from the cache, else this board's own for
    /// its working tree and what `read` gives for a commit, overlaid with
    /// matching `under` items when `mount` is given.
    fn types_from(
        &self,
        source: &Source,
        mount: Option<&str>,
        read: impl FnOnce(ObjectId) -> Option<Types>,
    ) -> Arc<Types> {
        let commit = match source {
            Source::Commit(commit) => Some(*commit),
            Source::WorkingTree => None,
        };
        let overlay = mount.filter(|_| self.config.types.has_mounted());
        let key = (commit, overlay.map(str::to_owned));
        if let Some(types) = self.types.borrow().get(&key) {
            return Arc::clone(types);
        }
        let own = match commit {
            Some(commit) => {
                let base_key = (Some(commit), None);
                if let Some(base) = self.types.borrow().get(&base_key) {
                    (**base).clone()
                } else {
                    let loaded = read(commit).unwrap_or_default();
                    if overlay.is_some() {
                        self.types
                            .borrow_mut()
                            .insert(base_key, Arc::new(loaded.clone()));
                    }
                    loaded
                }
            }
            None => self.config.types.clone(),
        };
        let types = Arc::new(match overlay {
            Some(mount_path) => self.config.types.merged_for_mount(mount_path, &own),
            None => own,
        });
        self.types.borrow_mut().insert(key, Arc::clone(&types));
        types
    }

    /// Where `path` is when it lies in another board that enables
    /// `plugin`: that board's root, and `path` as that board names it. Of
    /// the boards mounted on the way, it is the last one that does. `None`
    /// when no mounted board does, or this board comes after it.
    pub(crate) fn elsewhere(
        &self,
        path: &LogicalPath,
        plugin: &str,
    ) -> Option<(PathBuf, LogicalPath)> {
        let location = self.locate(path).ok()?;
        let here = self.repository().path();
        let enables = |board: &board_model::Board| {
            let Source::Commit(commit) = board.source else {
                return false;
            };
            (self.read_config_at(board, commit))
                .is_some_and(|config| config.plugins.iter().any(|each| each.as_str() == plugin))
        };
        let (mount, board) = (location.mounted().into_iter().rev())
            .find(|(_, board)| board.repository == here || enables(board))?;
        let shown = location.display_path()?;
        let inside = match shown.as_str().strip_prefix(mount.as_str())? {
            "" => LogicalPath::root(),
            rest => rest.parse().ok()?,
        };
        (board.repository != here).then(|| (board.repository.clone(), inside))
    }

    /// The configuration `commit` holds in `board`'s repository, or `None`
    /// when it holds none that reads.
    fn read_config_at(&self, board: &board_model::Board, commit: ObjectId) -> Option<Config> {
        let repositories = self.repositories();
        let repository = repositories.repository(board).ok()?;
        let path: LogicalPath = CONFIG_PATH.parse().ok()?;
        let location = repositories.resolve_in(&repository, commit, &path).ok()?;
        let Object::Blob(blob) = location.object else {
            return None;
        };
        let root = &mut repositories.root().reader();
        let contents = latest(repositories.read(root, &location, blob)).ok()??;
        parse_config(&location.path, &contents.bytes)
    }

    /// Names the build deciding for this board, such as board-cli's
    /// version, so the index keeps no decision across builds.
    pub fn built_by(&mut self, build: &'static str) {
        self.build = build;
    }

    /// What a decision the index keeps depends on beyond the tree: the
    /// build that decided it and the plugins built into it, whose manifests
    /// alone may leave `run` out. Empty when the build is unnamed, which
    /// keeps no decision.
    pub(crate) fn decision_build(&self) -> String {
        if self.build.is_empty() {
            return String::new();
        }
        let mut decider = self.build.to_owned();
        for name in self.built_in_names() {
            decider.push('\0');
            decider.push_str(name);
        }
        if self.config.types.has_mounted() {
            decider.push_str(&self.config.types.mounted_signature());
            for record_type in self.config.types.mounted_types() {
                decider.push('\0');
                decider.push_str(record_type.as_str());
                decider.push('=');
                if let Ok(blob) = self.repository().working_blob(record_type.schema_path()) {
                    decider.push_str(&blob.to_string());
                }
            }
        }
        if !self.config.plugin_paths.is_empty() {
            decider.push_str("\0plugin_paths");
            for path in &self.config.plugin_paths {
                decider.push('\0');
                decider.push_str(path.as_str());
                match self.resolve_pack_path(path) {
                    Some(location) => {
                        decider.push_str("=resolved\0");
                        decider.push_str(&location.board.repository.to_string_lossy());
                        decider.push('\0');
                        match location.board.source {
                            Source::WorkingTree => decider.push_str("wt"),
                            Source::Commit(commit) => {
                                decider.push_str("commit:");
                                decider.push_str(&commit.to_string());
                            }
                        }
                        decider.push('\0');
                        decider.push_str(&location.path);
                    }
                    None => decider.push_str("=absent"),
                }
            }
        }
        decider
    }

    /// Resolves a configured `plugin_paths` entry from the root working tree,
    /// returning `None` unless it lands on a directory outside `.board`, never
    /// on the root board's own `/` directory, and never on the root board's
    /// `/plugins` directory (which is already Layer 1 board-local).
    pub(crate) fn resolve_pack_path(&self, pack_path: &LogicalPath) -> Option<Location> {
        let location = self
            .repositories
            .resolve(&Source::WorkingTree, pack_path)
            .ok()?;
        if location.object != Object::Directory {
            return None;
        }
        if location
            .path
            .split('/')
            .any(|segment| segment.eq_ignore_ascii_case(".board"))
        {
            return None;
        }
        let trimmed = location.path.trim_end_matches('/');
        if location.board.source == Source::WorkingTree
            && (trimmed.is_empty() || trimmed.eq_ignore_ascii_case("plugins"))
        {
            return None;
        }
        Some(location)
    }

    /// Relative directory prefixes (empty or ending with `/`) within
    /// `(repository, source)` configured via `plugin_paths`, so `board check`
    /// admits valid plugin pack manifests there.
    pub(crate) fn pack_prefixes(&self, repository: &Path, source: &Source) -> Vec<String> {
        let mut prefixes = Vec::new();
        for pack in &self.config.plugin_paths {
            let Some(location) = self.resolve_pack_path(pack) else {
                continue;
            };
            if location.board.source != *source || location.board.repository != repository {
                continue;
            }
            let trimmed = location.path.trim_end_matches('/');
            let prefix = if trimmed.is_empty() {
                String::new()
            } else {
                format!("{trimmed}/")
            };
            if !prefixes.contains(&prefix) {
                prefixes.push(prefix);
            }
        }
        prefixes
    }

    /// The name of each plugin built into this Board. Each name comes from
    /// parsing the plugin's manifest, so this parses them on the first call
    /// only.
    pub fn built_in_names(&self) -> &[String] {
        self.built_in_names.get_or_init(|| self.built_in.names())
    }
}

/// A checkout of a mounted repository that a run started in, while the
/// run reads the mount at the commit its pointer pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartedIn {
    /// The mount's display path, such as `/repos/lib`.
    pub mount: LogicalPath,
    /// The commit HEAD names in the checkout.
    pub head: ObjectId,
    /// The directory the run started in.
    directory: PathBuf,
}

impl StartedIn {
    /// Whether a file git tracks in the checkout differs from HEAD, as
    /// `board_tree::uncommitted` reads it, or `None` when git's files
    /// cannot be read. It reads every tracked file's metadata, so a caller
    /// asks only when the answer can change what it reports.
    pub fn uncommitted(&self) -> Option<bool> {
        board_tree::uncommitted(&self.directory)
    }
}

pub(crate) mod listed;
mod open;
