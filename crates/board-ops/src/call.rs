//! `call` (docs/plugins.md, Calling a capability).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use board_plugin::{
    CallError, CallReport, Chosen, Context, Origin, PluginFailure, Target, shipped_schema_path,
};
use serde_json::Value;

use crate::Board;
use crate::host::{HostBoard, Hosted, Memo, PluginError, Settings, Variables};
use crate::plugins::{Plugins, refresh_hint};
use crate::refresh::Refreshed;

pub use failed::CallFailed;

impl Board {
    /// Runs the capability `target` names with `input`, in a plugin built
    /// into Board or installed, that this board enables and whose shipped
    /// schemas it holds. An installed plugin reads the board through its
    /// own `board query`; a built-in one through its host.
    pub fn call(
        &self,
        target: &Target,
        input: &[u8],
        plugins: &Plugins<'_>,
    ) -> Result<CallReport, CallFailed> {
        self.call_sharing(target, input, plugins, &Rc::default())
    }

    /// [`Board::call`] from a built-in plugin's call, whose snapshots are
    /// `memo`. A built-in capability whose `readOnlyHint` is true reads
    /// through them, and an installed one keeps them when the board commits
    /// on put, until the next read finds HEAD moved; before any other runs
    /// they are dropped.
    pub(crate) fn call_sharing(
        &self,
        target: &Target,
        input: &[u8],
        plugins: &Plugins<'_>,
        memo: &Rc<Memo>,
    ) -> Result<CallReport, CallFailed> {
        plugins.environment.depth()?;
        let offered = self
            .offered(plugins.directory)
            .map_err(|source| CallError::Discovery { source })?;
        let chosen = board_plugin::choose(offered, &self.config().plugins, target)?;
        let read_only = (chosen.capability().annotations.as_ref())
            .and_then(|annotations| annotations.read_only_hint)
            == Some(true);
        // Every write a built-in plugin's host offers (put, sync, mount
        // update, decide, a nested call that may write, a process in the
        // board's tree) drops the memo it shares, so a wrong hint cannot
        // leave a stale read through the host. A process plugin's own
        // `board put` moves HEAD only when the board commits on put, and
        // the caller's next read compares HEAD.
        let built_in = matches!(chosen.origin, Origin::BuiltIn { .. });
        let memo = if read_only && (built_in || self.config().commit_on_put) {
            if !built_in {
                memo.doubt(self);
            }
            Rc::clone(memo)
        } else {
            memo.forget();
            Rc::default()
        };
        self.trace.borrow_mut().capability = Some(format!(
            "{}.{}",
            chosen.manifest.name,
            chosen.capability().name
        ));
        if let Some(directory) = chosen.origin.shadows() {
            return Err(CallError::Duplicate {
                plugin: chosen.manifest.name.clone(),
                directory: directory.to_path_buf(),
            }
            .into());
        }
        // A built-in plugin's stale schemas are replaced before the board's
        // copies are checked; a commit moves HEAD past the snapshots. A call
        // made during a check, which must not commit, refuses one instead.
        if built_in && plugins.environment.check.is_some() {
            let reader = &mut self.repository().reader();
            if let Some(problem) = (self.stale_problems(reader, &chosen.schemas).into_iter()).next()
            {
                return Err(CallFailed::Schema {
                    hint: Some(refresh_hint(&chosen.manifest)),
                    plugin: chosen.manifest.name.clone(),
                    shipped: None,
                    problem: Box::new(problem),
                });
            }
        } else if built_in {
            let refreshed = self.refresh_schemas(&chosen.manifest.name, &chosen.schemas);
            match refreshed.map_err(|failed| CallFailed::Refresh(Box::new(failed)))? {
                Refreshed::Current => {}
                Refreshed::Wrote => memo.forget(),
                Refreshed::Needed(needed) => return Err(CallFailed::Needed(Box::new(needed))),
            }
        }
        let newer = self.schemas_held(&chosen)?;
        let _timed = self.timed("plugin.call");
        // A refused input names the smallest input its schema admits.
        let input = board_plugin::input(&chosen, input).map_err(|error| match error {
            CallError::Input {
                plugin,
                capability,
                source,
            } => CallError::Input {
                plugin,
                capability,
                source: source.with_smallest(&chosen.capability().input),
            },
            error => error,
        });
        let mut report = match &chosen.origin {
            Origin::Directory(_) if self.repositories().checkout().is_some() => {
                return Err(CallFailed::AtCheckout {
                    plugin: chosen.manifest.name.clone(),
                });
            }
            Origin::Directory(directory) => {
                let spawned = RefCell::default();
                let report = input.and_then(|input| {
                    board_plugin::invoke(
                        &chosen,
                        directory,
                        &input,
                        &Context {
                            root: self.repository().path(),
                            environment: &plugins.environment,
                            limits: plugins.limits,
                            spawned: &spawned,
                            leads: plugins.leads,
                        },
                    )
                });
                self.trace.borrow_mut().started(spawned.take());
                report?
            }
            Origin::BuiltIn { index, .. } => {
                self.trace.borrow_mut().started(Vec::new());
                self.hosted(&chosen, *index, input?, plugins, memo)?
            }
        };
        (report.warnings).splice(0..0, (chosen.warnings.into_iter()).chain(newer));
        // A call that runs prints its warnings unmasked by the command line,
        // and a schema warning names the plugin, its type and its path.
        self.shown_call(&mut report);
        Ok(report)
    }

    /// `report`'s warnings, and the copies of those its puts gave, masked
    /// as [`Board::shown_warnings`] masks them, with one scan.
    fn shown_call(&self, report: &mut CallReport) {
        let mut lines = std::mem::take(&mut report.warnings);
        let shown = lines.len();
        lines.append(&mut report.written);
        self.shown_warnings(&mut lines);
        report.written = lines.split_off(shown);
        report.warnings = lines;
    }

    /// The warning for each schema `chosen` ships that the board lacks,
    /// holds otherwise, or holds as a newer Board wrote it, which the call
    /// runs beside. A schema the board cannot read refuses the call, and so
    /// does a code the board's `refuse` list names at the schema's path.
    fn schemas_held(&self, chosen: &Chosen) -> Result<Vec<String>, CallFailed> {
        let reader = &mut self.repository().reader();
        let (newer, problems): (Vec<_>, Vec<_>) = (self.problems(reader, &chosen.schemas))
            .into_iter()
            .partition(|problem| {
                problem.warns() && !self.config().refuses(problem.code, &problem.path)
            });
        if let Some(problem) = problems.into_iter().next() {
            return Err(CallFailed::Schema {
                plugin: chosen.manifest.name.clone(),
                shipped: match &chosen.origin {
                    Origin::Directory(directory) => {
                        Some(directory.join(shipped_schema_path(&problem.record_type)))
                    }
                    Origin::BuiltIn { .. } => None,
                },
                problem: Box::new(problem),
                hint: None,
            });
        }
        Ok((newer.iter())
            .map(|problem| problem.warning(&chosen.manifest.name))
            .collect())
    }

    /// Runs the chosen capability of the built-in plugin at `index` in this
    /// process, and checks what it returns as a process plugin's reply.
    fn hosted(
        &self,
        chosen: &Chosen,
        index: usize,
        input: Value,
        plugins: &Plugins<'_>,
        memo: Rc<Memo>,
    ) -> Result<CallReport, CallError> {
        let environment = &plugins.environment;
        let root = self.repository().path();
        let (warnings, written) = (RefCell::default(), RefCell::default());
        let host = Hosted {
            board: HostBoard::Called(self),
            settings: Settings {
                now: SystemTime::now(),
                day_start: (environment.day_start.as_ref())
                    .map(|text| text.to_string_lossy().into_owned()),
                utc_offset: environment.utc_offset,
                caller: environment.caller.as_ref().map(PathBuf::from),
                environment: Variables(board_plugin::passed(chosen, environment)?),
                cache_home: plugins.cache.map(Path::to_path_buf),
            },
            // As `board call` sets `BOARD_PLUGIN` for a child: the plugin
            // already named, else this one. A put refuses a name that does
            // not parse, as the child's `board put` would.
            plugin: match &environment.plugin {
                Some(text) => {
                    (text.to_str().and_then(|name| name.parse().ok())).ok_or_else(|| text.clone())
                }
                None => Ok(chosen.manifest.name.clone()),
            },
            // What the plugin's own `board` would read.
            plugins: Plugins {
                environment: environment.nested(chosen, root)?,
                known: plugins.known,
                // This Board leads its plugins' groups, and the built-in
                // runs in it, so a process plugin it calls leads its own.
                leads: plugins.leads || environment.depth()? == 0,
                ..*plugins
            },
            root,
            warnings: &warnings,
            written: &written,
            memo,
        };
        let plugin = &chosen.manifest.name;
        let capability = &chosen.capability().name;
        let bad = |reason| CallError::BadOutput {
            plugin: plugin.clone(),
            reason,
            stderr: Vec::new(),
        };
        let output = match self.built_in.0[index].call(&host, capability, input) {
            Ok(output) => board_plugin::output(chosen, output).map_err(bad)?,
            Err(PluginError {
                code,
                message,
                fields,
                hint,
            }) => {
                return Err(CallError::Plugin {
                    plugin: plugin.clone(),
                    failure: Box::new(
                        PluginFailure::parse(plugin, code, message, fields, hint).map_err(bad)?,
                    ),
                    stderr: (warnings.borrow().iter())
                        .flat_map(|line| {
                            format!("warning: {}\n", board_model::escaped(line)).into_bytes()
                        })
                        .collect(),
                });
            }
        };
        Ok(CallReport {
            plugin: plugin.clone(),
            capability: capability.clone(),
            output,
            warnings: warnings.into_inner(),
            written: written.into_inner(),
        })
    }
}

mod failed;
#[cfg(test)]
mod tests;
