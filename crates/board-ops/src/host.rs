//! Plugins built into Board, and what Board offers them
//! (docs/plugins/built-in.md).

use std::path::{Path, PathBuf};
use std::time::Duration;

use board_model::{CapabilityName, Fields, LogicalPath, ObjectId, PluginName, RecordType, Refusal};
use board_plugin::child::{Exited, ProcessError};
use board_plugin::{CallReport, Manifest, Target};
pub use board_tree::Origin;
use serde_json::Value;

use crate::known;
use crate::mount::{MountError, MountUpdateReport};
use crate::put::{PutError, PutReport};
use crate::query::{QueryError, QueryReport};
use crate::read::{GetReport, ReadError};
use crate::refs::{Absent, RefsError, RefsReport};
use crate::sync::{SyncError, Synced};

mod built_in;
mod error;
mod hosted;
mod limit;
mod memo;
mod settings;
pub use built_in::BuiltIn;
pub use error::PluginError;
pub(crate) use hosted::{HostBoard, Hosted};
use hosted::{opened, prefixes};
pub use limit::{Limit, literal};
pub(crate) use memo::Memo;
use settings::cache_place;
pub use settings::{Run, Settings, Variables};

/// How many programs [`Host::run_each_hiding`] runs at a time on Board's
/// host.
pub(crate) const RUN_EACH_AT_ONCE: usize = 8;

/// A plugin compiled into Board, which runs in Board's own process.
pub trait Plugin: Sync {
    /// Its manifest, which `Manifest::built_in` reads.
    fn manifest(&self) -> Manifest;
    /// The schema it ships for each type its manifest declares.
    fn schemas(&self) -> Vec<(RecordType, Value)>;
    /// Runs `capability` with `input`, which its input schema admitted.
    /// Board checks what it returns as it checks a process plugin's reply.
    fn call(
        &self,
        host: &dyn Host,
        capability: &CapabilityName,
        input: Value,
    ) -> Result<Value, PluginError>;
    /// The starlark code it ships, which its `call` runs through
    /// [`crate::run_shipped`] and `board plugin copy` copies into a board.
    fn starlark(&self) -> Option<&'static crate::Shipped> {
        None
    }
}

/// What Board offers a built-in plugin while it runs a capability.
pub trait Host {
    /// Runs `sql` as `board query` does, returning at most `limit` rows.
    fn query(&self, sql: &str, limit: Limit) -> Result<QueryReport, QueryError>;
    /// Answers `paths` as `board refs` does, each in order, through one
    /// snapshot, reading each reference's target at `fields`, JSON
    /// pointers, as `board refs --field` does.
    fn refs(
        &self,
        paths: &[LogicalPath],
        absent: Absent,
        fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError>;
    /// Reads `paths` as `board get` does, each in order, through one
    /// snapshot.
    fn get_each(
        &self,
        paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError>;
    /// Writes `lines`, each one line of `board put --batch`, as that
    /// command does under `BOARD_PLUGIN`: every line checked, the owner's
    /// paths checked as the plugin's, and one commit or nothing.
    fn put(&self, lines: &[Value]) -> Result<PutReport, PutError>;
    /// Writes `lines` as [`Host::put`] does, with the trailer
    /// `Board-Bulk: <reason>` that `bulk` gives on its commit. A host that
    /// makes no commit, as a test's does, writes as [`Host::put`] does.
    fn put_bulk(&self, lines: &[Value], _bulk: &crate::Bulk) -> Result<PutReport, PutError> {
        self.put(lines)
    }
    /// The blob git gives `bytes` in this host's board. A host with no
    /// repository, as a test's, gives git's default SHA-1 blob.
    fn blob_id(&self, bytes: &[u8]) -> ObjectId {
        board_tree::default_blob_id(bytes)
    }
    /// Writes `lines` as [`Host::put`] does, as the starlark code of the
    /// plugin `name` whose code manifest has the blob `code`: the commit
    /// carries the trailer `Board-Plugin: <name>@<code>`. A host that
    /// makes no commit, as a test's does, writes as [`Host::put`] does.
    fn put_traced(
        &self,
        lines: &[Value],
        _name: &PluginName,
        _code: &ObjectId,
    ) -> Result<PutReport, PutError> {
        self.put(lines)
    }
    /// Checks `lines` as [`Host::put`] would, against the schema of each
    /// record's type and the rest of its checks, and writes nothing. A host
    /// with no schemas, as a test's, finds nothing wrong.
    fn check(&self, _lines: &[Value]) -> Result<(), PutError> {
        Ok(())
    }
    /// Runs `target` with `input` as the plugin's own `board call` does:
    /// one call deeper, under the `BOARD_PLUGIN` it would set, with only
    /// the capability's declared `env` among the variables. Board's
    /// refusal, or the called plugin's, is returned as `board call` prints
    /// it.
    fn call(&self, target: &Target, input: &Value) -> Result<CallReport, Box<Refusal>>;
    /// Calls `target` as [`Host::call`] does, for the starlark code of the
    /// plugin `name` whose code manifest has the blob `code`: each commit
    /// the call causes carries the trailer `Board-Plugin: <name>@<code>`,
    /// unless a plugin it reaches traces its own. A host that makes no
    /// commit, as a test's does, calls as [`Host::call`] does.
    fn call_traced(
        &self,
        target: &Target,
        input: &Value,
        _name: &PluginName,
        _code: &ObjectId,
    ) -> Result<CallReport, Box<Refusal>> {
        self.call(target, input)
    }
    /// The board that `board --personal` or `board -C <directory>` opens
    /// when the plugin runs it, as the same plugin at the same depth. It
    /// reads each of its mounts at its pin and may write, even when this
    /// run reads a mount at a checkout, because `--checkout` names a mount
    /// of the board this run opened and no other.
    fn board(&self, elsewhere: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>>;
    /// Syncs this host's board as `board sync` does, or as `board sync
    /// --no-push` without `push`, within `deadline`: it waits for the board
    /// lock no longer than `board sync` does, and git still fetching or
    /// pushing when the deadline passes is stopped, which is
    /// `board::sync::timeout`. A plugin syncs a notes clone on the host
    /// [`Host::board`] gives for the clone's directory, as `board -C <clone>
    /// sync` does.
    fn sync(&self, push: bool, deadline: Duration) -> Result<Synced, SyncError>;
    /// As [`Host::sync`], but a sync of the same clone already running is
    /// waited for up to `wait` before this one is refused as
    /// `board::sync::busy`. A host with no such lock ignores `wait`.
    fn sync_waiting(
        &self,
        push: bool,
        deadline: Duration,
        _wait: Duration,
    ) -> Result<Synced, SyncError> {
        self.sync(push, deadline)
    }
    /// As [`Host::sync_waiting`], but without `push` a clone fetched less
    /// than `within` ago, whose HEAD holds what that fetch brought, is not
    /// fetched again, as [`crate::Board::sync_unless_fetched`] does. The default
    /// always syncs, for a host with no clone of its own.
    fn sync_unless_fetched(
        &self,
        push: bool,
        _within: Duration,
        deadline: Duration,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        self.sync_waiting(push, deadline, wait)
    }
    /// Moves the mount at `path` to the commit its `follow` names, as
    /// `board mount update` does, waiting for the board lock no longer than
    /// `deadline` or that command, whichever is shorter; past it, the update
    /// is `board::put::locked`.
    fn mount_update(
        &self,
        path: &LogicalPath,
        deadline: Duration,
    ) -> Result<MountUpdateReport, MountError>;
    fn settings(&self) -> &Settings;
    /// The repository path of the board this host acts on, as `board refs /`
    /// gives it, read without a snapshot. A test's host names none.
    fn board_root(&self) -> Option<&Path> {
        None
    }
    /// The id in this host's board's settings (docs/architecture/records/board-id.md).
    fn board_id(&self) -> Option<board_model::BoardId> {
        self.board_root().and_then(|root| self.board_id_at(root))
    }
    /// The id in the settings of the board whose root is `root`, if any.
    fn board_id_at(&self, root: &Path) -> Option<board_model::BoardId> {
        crate::board_id_at(root)
    }
    /// Says that a walk passed over a path for what `refusal` names. Each
    /// distinct warning is printed once after the call, beside its output
    /// or its refusal.
    /// A host with nowhere to print it drops it.
    fn warn(&self, _refusal: &Refusal) {}
    /// Says what a write of the call's put warned of. Each warning of the
    /// put's report is printed, also when two print the same line, as
    /// `board put` prints them.
    fn warn_written(&self, refusal: &Refusal) {
        self.warn(refusal);
    }
    /// The checkout of a mounted repository the run started in, when Board
    /// found the board through that mount and reads it at its pin, as
    /// [`crate::Board::started_in`] gives it. A host with no such checkout, such
    /// as one [`Host::board`] opened, has none.
    fn started_in(&self) -> Option<crate::StartedIn> {
        None
    }
    /// The `origin` of the git repository holding the caller's directory,
    /// as `git remote get-url origin` there gives it, read from git's
    /// config so no process starts. Without a caller, or outside a
    /// repository, it is [`Origin::Outside`]; a repository that gives no
    /// origin is [`Origin::Unread`], saying why.
    fn caller_remote(&self) -> Origin {
        let Some(directory) = &self.settings().caller else {
            return Origin::Outside;
        };
        match board_tree::origin(directory) {
            Origin::Unread(why) => Origin::Unread(format!(
                "git gave no origin for {}: {why}",
                directory.display()
            )),
            read => read,
        }
    }
    /// Whether the caller's directory is in the called board's own git
    /// working tree, not a repository nested in it. By default it is not.
    fn caller_in_board(&self) -> bool {
        false
    }
    /// The `origin` of the git repository at `clone` itself, as `git remote
    /// get-url origin` gives it there with `GIT_CEILING_DIRECTORIES` set to
    /// the clone's parent, read from git's config so no process starts. A
    /// directory that is not a repository is [`Origin::Outside`], even inside
    /// another repository; a repository that gives no origin is
    /// [`Origin::Unread`], saying why.
    fn clone_origin(&self, clone: &Path) -> Origin {
        board_tree::own_origin(clone)
    }
    /// Runs `run` through board-plugin's process module with the settings'
    /// `environment` and nothing else, as the leader of its own process
    /// group. Every process still in the group is killed when it exits, past
    /// its deadline or when Board is stopped. It is [`Host::run_hiding`]
    /// hiding nothing, so a host that runs processes its own way, such as a
    /// test's, overrides `run_hiding` alone.
    fn run(&self, run: &Run<'_>) -> Result<Exited, ProcessError> {
        self.run_hiding(run, &[])
    }
    /// [`Host::run`] without the variables `hidden` names, such as model
    /// credentials that only a nested call needs. The settings' other
    /// variables are kept.
    fn run_hiding(&self, run: &Run<'_>, hidden: &[&str]) -> Result<Exited, ProcessError> {
        self.settings().run_hidden(run, hidden)
    }
    /// Runs each of `runs` as [`Host::run_hiding`] does and gives what each
    /// did, in their order. By default they run in turn, as a test's host
    /// needs; Board's host runs up to 8 at a time.
    fn run_each_hiding(
        &self,
        runs: &[Run<'_>],
        hidden: &[&str],
    ) -> Vec<Result<Exited, ProcessError>> {
        (runs.iter())
            .map(|run| self.run_hiding(run, hidden))
            .collect()
    }
    /// The absolute path of the gitleaks a plugin's secret scan runs,
    /// never one found on `PATH`: [`crate::gitleaks::TRUSTED`], or a test's
    /// scratch program, or none when the caller named none, which a scan
    /// treats as gitleaks missing.
    fn gitleaks(&self) -> Option<String> {
        Some(crate::gitleaks::TRUSTED.to_owned())
    }
    /// The logical path of `directory` at each mount of this board whose
    /// repository holds it, or else whose repository has its repository's
    /// origin, as `board refs <directory>` would name it, or
    /// `board::path::malformed` when one of them is too long to be a logical
    /// path. A host with no board of its own, such as a test's, finds none.
    fn places(&self, _directory: &Path) -> Result<Vec<LogicalPath>, Box<Refusal>> {
        Ok(Vec::new())
    }
    /// The value cached under `digest` in `place`, a directory under the
    /// cache home such as `board-rules/judged`, or none when there is
    /// none, it cannot be read, or the cache home is unknown.
    fn cached(&self, place: &str, digest: &[u8]) -> Option<Vec<u8>> {
        board_index::cached(&cache_place(self.settings(), place)?, digest)
    }
    /// Caches `value` under `digest` in `place`. Deleting the cache loses
    /// nothing but the time to compute the value again. With no cache home,
    /// or a `place` that is not plain relative names, nothing is cached.
    fn cache(&self, place: &str, digest: &[u8], value: &[u8]) -> std::io::Result<()> {
        match cache_place(self.settings(), place) {
            Some(directory) => board_index::cache(&directory, digest, value),
            None => Ok(()),
        }
    }
    /// Where `path` is when it lies in another board that enables `plugin`
    /// and that this board reaches through a mount: that board's root, as
    /// `board -C` takes it, and `path` as that board names it. A host with
    /// no board of its own, such as a test's, gives none.
    fn elsewhere(&self, _path: &LogicalPath, _plugin: &str) -> Option<(PathBuf, LogicalPath)> {
        None
    }
    /// Foreign refs made and read through the board this host acts on, as
    /// `board foreign` makes and reads them. A host with no board of its
    /// own, such as a test's, gives none.
    fn foreign(&self) -> Option<crate::foreign::Foreign<'_>> {
        None
    }
}

/// Another board a built-in plugin acts on, as its own `board` opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Elsewhere {
    /// `--personal`: the personal board the known boards file names.
    Personal,
    /// `-C <directory>`: the board holding the directory, read against
    /// the called board's root, or the one known board that mounts it.
    Directory(PathBuf),
}

/// `refusal` as the one line a warning prints: its code, what it says and
/// its hint.
pub(crate) fn warning_line(refusal: &Refusal) -> String {
    let hint = refusal.hint.as_deref().unwrap_or("no next step is known");
    format!("{}: {}; {hint}", refusal.code.as_str(), refusal.message)
}

impl Host for Hosted<'_> {
    fn query(&self, sql: &str, limit: Limit) -> Result<QueryReport, QueryError> {
        (self.memo).query(&self.board, self.plugins.cache, sql, limit.0)
    }

    fn refs(
        &self,
        paths: &[LogicalPath],
        absent: Absent,
        fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        (self.memo).refs(&self.board, self.plugins.cache, paths, absent, fields)
    }

    fn get_each(
        &self,
        paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        self.memo.get_each(&self.board, paths)
    }

    fn places(&self, directory: &Path) -> Result<Vec<LogicalPath>, Box<Refusal>> {
        let places = (self.board.places(directory, self.plugins.cache))
            .map_err(|error| Box::new(Refusal::new(error.code(), &error, &Fields::default())))?;
        prefixes(&places)
    }

    /// Opens the board again as the plugin, as a put through a mount opens
    /// the mounted board, so every check reads the plugin where it already
    /// does.
    fn put(&self, lines: &[Value]) -> Result<PutReport, PutError> {
        self.memo.forget();
        self.put_marked(lines, None)
    }

    fn put_bulk(&self, lines: &[Value], bulk: &crate::Bulk) -> Result<PutReport, PutError> {
        self.memo.forget();
        self.put_marked(lines, Some(bulk))
    }

    fn blob_id(&self, bytes: &[u8]) -> ObjectId {
        self.board.repository().blob_id(bytes)
    }

    fn put_traced(
        &self,
        lines: &[Value],
        name: &PluginName,
        code: &ObjectId,
    ) -> Result<PutReport, PutError> {
        self.memo.forget();
        let (mut board, text) = self.batch_of(lines, None)?;
        board.mark_traced(crate::PluginTrailer {
            name: name.clone(),
            blob: *code,
        });
        board.put_batch(&mut text.as_bytes())
    }

    fn check(&self, lines: &[Value]) -> Result<(), PutError> {
        let (board, text) = self.batch_of(lines, None)?;
        board.check_batch(&mut text.as_bytes())
    }

    /// Shares this call's snapshots with a read-only capability, and
    /// drops them before any other.
    fn call(&self, target: &Target, input: &Value) -> Result<CallReport, Box<Refusal>> {
        let board = self.again().map_err(|error| Box::new(opened(&error)))?;
        self.call_on(&board, target, input)
    }

    fn call_traced(
        &self,
        target: &Target,
        input: &Value,
        name: &PluginName,
        code: &ObjectId,
    ) -> Result<CallReport, Box<Refusal>> {
        let mut board = self.again().map_err(|error| Box::new(opened(&error)))?;
        board.mark_traced(crate::PluginTrailer {
            name: name.clone(),
            blob: *code,
        });
        self.call_on(&board, target, input)
    }

    fn warn(&self, refusal: &Refusal) {
        self.add_warning(warning_line(refusal));
    }

    fn warn_written(&self, refusal: &Refusal) {
        self.add_written(warning_line(refusal));
    }

    /// The canonical working-tree roots above each are the same one.
    fn caller_in_board(&self) -> bool {
        let caller = self
            .settings
            .caller
            .as_deref()
            .and_then(board_tree::repository_root);
        caller.is_some_and(|caller| board_tree::repository_root(self.root) == Some(caller))
    }

    fn board(&self, elsewhere: &Elsewhere) -> Result<Box<dyn Host + '_>, Box<Refusal>> {
        let home = self.board.repositories().home();
        let known = self.plugins.known.cloned().unwrap_or_default();
        let start = match elsewhere {
            Elsewhere::Personal => known.personal(home)?,
            Elsewhere::Directory(directory) => {
                known::entered(self.root, &[directory.as_os_str().to_owned()])?
            }
        };
        let built_in = self.board.built_in;
        let (mut board, _) = known::open(&start, home, self.plugins.cache, || Ok(known), built_in)?;
        board.built_by(self.board.build);
        board.running_as(self.board.running.clone());
        board.scan_like(&self.board);
        let memo = Memo::opened(&self.memo, &self.board, &board);
        Ok(Box::new(Hosted {
            board: HostBoard::Opened(Box::new(board)),
            settings: self.settings.clone(),
            plugin: self.plugin.clone(),
            plugins: self.plugins.clone(),
            root: self.root,
            warnings: self.warnings,
            written: self.written,
            memo,
        }))
    }

    fn sync(&self, push: bool, deadline: Duration) -> Result<Synced, SyncError> {
        self.memo.forget();
        self.board.sync(push, deadline)
    }

    fn sync_waiting(
        &self,
        push: bool,
        deadline: Duration,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        self.memo.forget();
        self.board.sync_waiting(push, deadline, wait)
    }

    fn sync_unless_fetched(
        &self,
        push: bool,
        within: Duration,
        deadline: Duration,
        wait: Duration,
    ) -> Result<Synced, SyncError> {
        self.memo.forget();
        (self.board).sync_unless_fetched(push, within, deadline, wait)
    }

    fn mount_update(
        &self,
        path: &LogicalPath,
        deadline: Duration,
    ) -> Result<MountUpdateReport, MountError> {
        self.memo.forget();
        self.board.mount_update(path, deadline)
    }

    fn elsewhere(&self, path: &LogicalPath, plugin: &str) -> Option<(PathBuf, LogicalPath)> {
        self.board.elsewhere(path, plugin)
    }

    fn foreign(&self) -> Option<crate::foreign::Foreign<'_>> {
        Some(self.board.foreign(self.plugins.known, self.plugins.cache))
    }

    fn settings(&self) -> &Settings {
        &self.settings
    }

    fn board_root(&self) -> Option<&Path> {
        Some(self.board.repository().path())
    }

    fn run_hiding(&self, run: &Run<'_>, hidden: &[&str]) -> Result<Exited, ProcessError> {
        (self.memo).forget_running(&self.board, run.directory);
        self.settings.run_hidden(run, hidden)
    }

    /// Forgets what each run may change, as [`Host::run_hiding`] does, then
    /// runs them on scoped threads, up to [`RUN_EACH_AT_ONCE`] at a time,
    /// each under its own deadline.
    fn run_each_hiding(
        &self,
        runs: &[Run<'_>],
        hidden: &[&str],
    ) -> Vec<Result<Exited, ProcessError>> {
        for run in runs {
            (self.memo).forget_running(&self.board, run.directory);
        }
        let settings = &self.settings;
        let mut exited = Vec::with_capacity(runs.len());
        for batch in runs.chunks(RUN_EACH_AT_ONCE) {
            std::thread::scope(|scope| {
                let started: Vec<_> = (batch.iter())
                    .map(|run| scope.spawn(move || settings.run_hidden(run, hidden)))
                    .collect();
                for thread in started {
                    exited.push(thread.join().unwrap_or_else(|panic| {
                        std::panic::resume_unwind(panic);
                    }));
                }
            });
        }
        exited
    }

    fn gitleaks(&self) -> Option<String> {
        let program = self.plugins.environment.gitleaks.as_ref()?;
        Some(program.to_string_lossy().into_owned())
    }

    fn started_in(&self) -> Option<crate::StartedIn> {
        match &self.board {
            HostBoard::Called(board) => board.started_in(),
            HostBoard::Opened(_) => None,
        }
    }
}

#[cfg(test)]
mod tests;
