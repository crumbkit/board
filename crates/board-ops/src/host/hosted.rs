//! The host a built-in plugin sees during one call, and how it opens its
//! board again as the plugin.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use board_model::{PluginName, Refusal};
use board_plugin::{CallReport, Environment, Target};
use serde_json::Value;

use super::{Memo, Settings, Variables};
use crate::guard::Asker;
use crate::plugins::Plugins;
use crate::put::PutError;
use crate::{Board, OpenError};

/// The host a built-in plugin sees during one call.
pub(crate) struct Hosted<'a> {
    pub(super) board: &'a Board,
    pub(super) settings: Settings,
    /// The plugin a put is checked as, or the `BOARD_PLUGIN` that names
    /// none.
    plugin: Result<PluginName, OsString>,
    /// What the plugin's own `board` reads: the caller's plugins directory,
    /// cache and known boards, and the environment
    /// `Environment::nested` gives it.
    pub(super) plugins: Plugins<'a>,
    /// What [`crate::Host::warn`] was told, one line each, without repeats.
    pub(crate) warnings: RefCell<Vec<String>>,
    /// The lines of `warnings` a put gave, each added without the check for
    /// repeats, so a caller adds each of them again.
    pub(crate) written: RefCell<Vec<String>>,
    /// The snapshots this call's reads share with its caller when its
    /// capability is read-only.
    pub(super) memo: Rc<Memo>,
}

impl<'a> Hosted<'a> {
    /// Builds the host a built-in plugin call or `board plugin` run sees on
    /// `board`, passing `passed` as its environment variables and `nested` as
    /// the environment of its own nested `board` calls.
    pub(crate) fn for_board(
        board: &'a Board,
        plugins: &Plugins<'a>,
        plugin: Result<PluginName, OsString>,
        passed: Vec<(String, OsString)>,
        nested: Environment,
        memo: Rc<Memo>,
    ) -> Self {
        let environment = &plugins.environment;
        Self {
            board,
            settings: Settings {
                now: SystemTime::now(),
                day_start: (environment.day_start.as_ref())
                    .map(|text| text.to_string_lossy().into_owned()),
                utc_offset: environment.utc_offset,
                caller: environment.caller.as_ref().map(PathBuf::from),
                environment: Variables(passed),
            },
            plugin,
            plugins: Plugins {
                environment: nested,
                known: plugins.known,
                ..*plugins
            },
            warnings: RefCell::default(),
            written: RefCell::default(),
            memo,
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

    /// Adds `line`, which a put gave, also when the list holds it already.
    pub(super) fn add_written(&self, line: String) {
        self.written.borrow_mut().push(line.clone());
        self.warnings.borrow_mut().push(line);
    }

    /// The board opened again, with the same built-in plugins and build,
    /// and the same mount read at a checkout, as the plugin's own `board`
    /// opens it. Its timings stay in the board it opens, outside the call's
    /// trace.
    pub(super) fn again(&self) -> Result<Board, OpenError> {
        self.board.reopen_self()
    }

    /// The board opened again as the plugin.
    pub(super) fn as_plugin(&self) -> Result<Board, PutError> {
        let plugin = self.plugin()?;
        let mut board = self
            .again()
            .map_err(|error| PutError::Open(Box::new(error)))?;
        board.ask_as(Asker {
            plugin: Some(plugin),
        });
        Ok(board)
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
        // A line a put of the call gave is added again for each time it was
        // given; any other is added once.
        let mut written = report.written.iter().peekable();
        for line in &report.warnings {
            if written.next_if(|next| *next == line).is_some() {
                self.add_written(line.clone());
            } else {
                self.add_warning(line.clone());
            }
        }
        Ok(report)
    }

    pub(super) fn plugin(&self) -> Result<PluginName, PutError> {
        (self.plugin.clone()).map_err(|text| PutError::BadPlugin { text })
    }
}

pub(super) fn opened(error: &OpenError) -> Refusal {
    Refusal::new(error.code(), error, &error.fields())
}
