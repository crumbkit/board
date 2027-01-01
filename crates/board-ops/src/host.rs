//! Plugins built into Board, and what Board offers them
//! (docs/plugins/built-in.md).

use std::path::{Path, PathBuf};

use board_model::{CapabilityName, LogicalPath, ObjectId, PluginName, RecordType, Refusal};
use board_plugin::process::{Exited, ProcessError};
use board_plugin::{CallReport, Manifest, Target};
pub use board_tree::Origin;
use serde_json::Value;

use crate::history::{At, LogReport};
use crate::plugins::PluginState;
use crate::put::{PutError, PutReport};
use crate::query::{QueryError, QueryReport};
use crate::read::{GetReport, ReadError};
use crate::refs::{Absent, RefsError, RefsReport};

mod built_in;
mod error;
mod hosted;
mod limit;
mod memo;
mod settings;
pub use built_in::BuiltIn;
pub use error::PluginError;
pub(crate) use hosted::Hosted;
use hosted::opened;
pub use limit::{Limit, literal};
pub(crate) use memo::Memo;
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
    /// The commits that changed `path`, newest first, walked from `HEAD`.
    /// A host with no repository, as a test's, reports no history.
    fn log(&self, path: &LogicalPath) -> Result<LogReport, ReadError> {
        Err(ReadError::NoHistory { path: path.clone() })
    }
    /// Each capability of an enabled built-in plugin as `<plugin>.<capability>`
    /// and whether its manifest declares `read_only_hint == Some(true)`.
    /// A host with no board of its own, as a test's, lists none.
    fn capabilities(&self) -> Vec<(String, bool)> {
        Vec::new()
    }
    /// Writes `lines`, each one line of `board put --batch`, as that
    /// command does under `BOARD_PLUGIN`: every line checked, the owner's
    /// paths checked as the plugin's, and one commit or nothing.
    fn put(&self, lines: &[Value]) -> Result<PutReport, PutError>;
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
    fn settings(&self) -> &Settings;
    /// The repository path of the board this host acts on, as `board refs /`
    /// gives it, read without a snapshot. A test's host names none.
    fn board_root(&self) -> Option<&Path> {
        None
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

/// `refusal` as the one line a warning prints: its code, what it says and
/// its hint.
pub(crate) fn warning_line(refusal: &Refusal) -> String {
    let hint = refusal.hint.as_deref().unwrap_or("no next step is known");
    format!("{}: {}; {hint}", refusal.code.as_str(), refusal.message)
}

impl Host for Hosted<'_> {
    fn query(&self, sql: &str, limit: Limit) -> Result<QueryReport, QueryError> {
        (self.memo).query(self.board, self.plugins.cache, sql, limit.0)
    }

    fn refs(
        &self,
        paths: &[LogicalPath],
        absent: Absent,
        fields: &[String],
    ) -> Result<Vec<Result<RefsReport, RefsError>>, RefsError> {
        (self.memo).refs(self.board, self.plugins.cache, paths, absent, fields)
    }

    fn get_each(
        &self,
        paths: &[LogicalPath],
    ) -> Result<Vec<Result<GetReport, ReadError>>, ReadError> {
        self.memo.get_each(self.board, paths)
    }

    fn log(&self, path: &LogicalPath) -> Result<LogReport, ReadError> {
        self.board.log(path, At::Head, None)
    }

    fn capabilities(&self) -> Vec<(String, bool)> {
        let mut listed = Vec::new();
        for entry in self.board.plugin_list().plugins {
            if !entry.enabled {
                continue;
            }
            if let PluginState::Installed(manifest) = entry.state {
                for offered in manifest.capabilities {
                    let read_only = offered
                        .annotations
                        .as_ref()
                        .and_then(|hints| hints.read_only_hint)
                        == Some(true);
                    listed.push((format!("{}.{}", entry.name, offered.name), read_only));
                }
            }
        }
        listed
    }

    /// Opens the board again as the plugin, as a put through a mount opens
    /// the mounted board, so every check reads the plugin where it already
    /// does.
    fn put(&self, lines: &[Value]) -> Result<PutReport, PutError> {
        self.memo.forget();
        let (board, text) = self.batch_of(lines)?;
        board.put_batch(&mut text.as_bytes())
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
        let (mut board, text) = self.batch_of(lines)?;
        board.mark_traced(crate::PluginTrailer {
            name: name.clone(),
            blob: *code,
        });
        board.put_batch(&mut text.as_bytes())
    }

    fn check(&self, lines: &[Value]) -> Result<(), PutError> {
        let (board, text) = self.batch_of(lines)?;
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
        (self.memo).forget_running(self.board, run.directory);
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
            (self.memo).forget_running(self.board, run.directory);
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
}

#[cfg(test)]
mod tests;
