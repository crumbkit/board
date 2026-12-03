//! The host a built-in plugin sees during one call, and how it opens its
//! board again as the plugin.

use std::cell::RefCell;
use std::ffi::OsString;
use std::ops::Deref;
use std::path::Path;
use std::rc::Rc;

use board_model::{Code, Fields, LogicalPath, PluginName, Refusal};
use board_plugin::{CallReport, Target};
use serde_json::Value;

use super::Settings;
use crate::effects::Asker;
use crate::known::{self, KnownBoards};
use crate::plugins::Plugins;
use crate::put::{PutError, PutReport};
use crate::{Board, OpenError};

use super::Memo;

/// The capability whose approval puts a plugin's starlark code in the
/// owner tier: `board plugin review`.
pub const PLUGIN_REVIEW: &str = "plugin.review";

/// The name that asks for, and finds, a review of a plugin's starlark code:
/// `plugin`, after the `board plugin` commands that ask.
pub(crate) fn reviewer() -> PluginName {
    "plugin"
        .parse()
        .expect("plugin is a plugin name; a test reviews a plugin's starlark code")
}

/// The host a built-in plugin sees during one call.
pub(crate) struct Hosted<'a> {
    pub(crate) board: HostBoard<'a>,
    pub(crate) settings: Settings,
    /// The plugin a put is checked as, or the `BOARD_PLUGIN` that names
    /// none.
    pub(crate) plugin: Result<PluginName, OsString>,
    /// What the plugin's own `board` reads: the caller's plugins directory,
    /// cache, known boards and signing, and the environment
    /// `Environment::nested` gives it.
    pub(crate) plugins: Plugins<'a>,
    /// Where a process plugin's `board` runs: the called board's root.
    pub(crate) root: &'a Path,
    /// What [`crate::Host::warn`] was told, one line each, without repeats. A host
    /// [`crate::Host::board`] opens adds to the same list.
    pub(crate) warnings: &'a RefCell<Vec<String>>,
    /// The snapshots this call's reads share: with its caller when its capability
    /// is read-only, and with the host that opened it on the same board.
    pub(crate) memo: Rc<Memo>,
}

/// The board a host acts on: the called one, or one it opened.
pub(crate) enum HostBoard<'a> {
    Called(&'a Board),
    Opened(Box<Board>),
}

impl Deref for HostBoard<'_> {
    type Target = Board;

    fn deref(&self) -> &Board {
        match self {
            Self::Called(board) => board,
            Self::Opened(board) => board,
        }
    }
}

impl Hosted<'_> {
    pub(super) fn add_warning(&self, line: String) {
        let mut warnings = self.warnings.borrow_mut();
        if !warnings.contains(&line) {
            warnings.push(line);
        }
    }

    /// The board opened again, with the same built-in plugins and build,
    /// and the same mount read at a checkout, as the plugin's own `board`
    /// opens it. Its timings stay in the board it opens, outside the call's
    /// trace.
    pub(super) fn again(&self) -> Result<Board, OpenError> {
        let mut board = self.board.open_beside(self.board.repository().path())?;
        board.build_in(self.board.built_in.0);
        board.built_by(self.board.build);
        if let Some(checkout) = self.board.repositories().checkout() {
            board.read_checkout(checkout.clone());
        }
        // A call traced for a plugin's starlark code keeps its trailer on
        // every write the called plugin makes through this host.
        board.traced.clone_from(&self.board.traced);
        Ok(board)
    }

    /// Opens the board again as the plugin, as a put through a mount opens
    /// the mounted board, so every check reads the plugin where it already
    /// does, and writes `lines` there, marking the commit with `bulk`.
    pub(super) fn put_marked(
        &self,
        lines: &[Value],
        bulk: Option<&crate::Bulk>,
    ) -> Result<PutReport, PutError> {
        let (board, text) = self.batch_of(lines, bulk)?;
        board.put_batch(&mut text.as_bytes())
    }

    /// The board opened again asking as `plugin`, with the personal board
    /// and signing `board decide` reads.
    pub(super) fn asking_as(&self, plugin: PluginName) -> Result<Board, Box<Refusal>> {
        let default = KnownBoards::default();
        let known = self.plugins.known.unwrap_or(&default);
        let home = self.board.repositories().home().map(Path::to_path_buf);
        let asker = known::asker(
            Some(plugin),
            Some(known),
            home,
            self.plugins.signing.clone(),
        )?;
        let mut board = self.again().map_err(|error| Box::new(opened(&error)))?;
        board.ask_as(asker);
        Ok(board)
    }

    /// The board opened as the plugin, and `lines` as the text of a batch.
    pub(super) fn batch_of(
        &self,
        lines: &[Value],
        bulk: Option<&crate::Bulk>,
    ) -> Result<(Board, String), PutError> {
        let plugin = self.plugin()?;
        let mut board = self
            .again()
            .map_err(|error| PutError::Open(Box::new(error)))?;
        board.ask_as(Asker {
            plugin: Some(plugin),
            ..Asker::default()
        });
        if let Some(bulk) = bulk {
            board.mark_bulk(bulk.clone());
        }
        let text = lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        Ok((board, text))
    }

    /// Calls `target` with `input` on `board`, opened again from this one.
    pub(super) fn call_on(
        &self,
        board: &Board,
        target: &Target,
        input: &Value,
    ) -> Result<CallReport, Box<Refusal>> {
        // As bytes, so the input passes the size limit and parse a process
        // plugin's `board call` reads it through.
        let called = board.call_sharing(
            target,
            input.to_string().as_bytes(),
            &self.plugins,
            &self.memo,
        );
        // The processes it started, and the snapshots it took, count in
        // this call's trace.
        self.board.trace.borrow_mut().fold(board.take_trace());
        let report = called.map_err(|error| Box::new(error.refusal()))?;
        report
            .warnings
            .iter()
            .for_each(|line| self.add_warning(line.clone()));
        Ok(report)
    }

    pub(super) fn plugin(&self) -> Result<PluginName, PutError> {
        (self.plugin.clone()).map_err(|text| PutError::BadPlugin { text })
    }
}

/// The logical path of each of `places`, or the refusal of the first whose
/// path is too long to be one, so a caller never mistakes a dropped place
/// for no place.
pub(super) fn prefixes(places: &[board_tree::Place]) -> Result<Vec<LogicalPath>, Box<Refusal>> {
    (places.iter())
        .map(|place| {
            (place.prefix())
                .map_err(|error| Box::new(Refusal::new(error.code(), &error, &Fields::default())))
        })
        .collect()
}

pub(super) fn opened(error: &OpenError) -> Refusal {
    Refusal::new(error.code(), error, &error.fields())
}

impl Hosted<'_> {
    /// Opens the board again asking as the plugin, with the personal
    /// board and signing `board decide` reads.
    pub(super) fn asking(&self, capability: &str) -> Result<Board, Box<Refusal>> {
        if !matches!(capability.parse(), Ok(Target::Named { .. })) {
            let message = format!(
                "the capability {capability:?} to decide must be `<plugin>.<capability>`, such as review.comment"
            );
            let refusal = Refusal::new(Code::CliUsage, message, &Fields::default());
            return Err(Box::new(refusal.with_hint(
                "name the capability as the plugin's name, a dot and the capability, as `board decide --capability` takes it",
            )));
        }
        let plugin = self.plugin().map_err(|error| Box::new(error.refusal()))?;
        self.asking_as(plugin)
    }
}
