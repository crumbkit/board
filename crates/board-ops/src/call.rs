//! `call` (docs/plugins.md, Calling a capability).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use board_plugin::{CallError, CallReport, Chosen, PluginFailure, Target};
use serde_json::Value;

use crate::Board;
use crate::host::{HostBoard, Hosted, Memo, PluginError, Settings, Variables};
use crate::plugins::{Plugins, refresh_hint};
use crate::refresh::Refreshed;

pub use failed::CallFailed;

impl Board {
    /// Runs the capability `target` names with `input`, in a plugin built
    /// into Board that this board enables and whose shipped schemas it holds.
    pub fn call(
        &self,
        target: &Target,
        input: &[u8],
        plugins: &Plugins<'_>,
    ) -> Result<CallReport, CallFailed> {
        self.call_sharing(target, input, plugins, &Rc::default())
    }

    /// [`Board::call`] from a built-in plugin's call, whose snapshots are
    /// `memo`. A capability whose `readOnlyHint` is true reads through them;
    /// before any other runs they are dropped.
    pub(crate) fn call_sharing(
        &self,
        target: &Target,
        input: &[u8],
        plugins: &Plugins<'_>,
        memo: &Rc<Memo>,
    ) -> Result<CallReport, CallFailed> {
        plugins.environment.depth()?;
        let offered = self.offered();
        let chosen = board_plugin::choose(offered, &self.config().plugins, target)?;
        let read_only = (chosen.capability().annotations.as_ref())
            .and_then(|annotations| annotations.read_only_hint)
            == Some(true);
        // Every write a built-in plugin's host offers (put, sync, mount
        // update, decide, a nested call that may write, a process in the
        // board's tree) drops the memo it shares, so a wrong hint cannot
        // leave a stale read through the host.
        let memo = if read_only {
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
        // A built-in plugin's stale schemas are replaced before the board's
        // copies are checked; a commit moves HEAD past the snapshots. A call
        // made during a check, which must not commit, refuses one instead.
        if plugins.environment.check.is_some() {
            let reader = &mut self.repository().reader();
            if let Some(problem) = (self.stale_problems(reader, &chosen.schemas).into_iter()).next()
            {
                return Err(CallFailed::Schema {
                    hint: Some(refresh_hint(&chosen.manifest)),
                    plugin: chosen.manifest.name.clone(),
                    problem: Box::new(problem),
                });
            }
        } else {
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
        })?;
        self.trace.borrow_mut().started(Vec::new());
        let mut report = self.hosted(&chosen, chosen.index, input, plugins, memo)?;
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
                problem: Box::new(problem),
                hint: None,
            });
        }
        Ok((newer.iter())
            .map(|problem| problem.warning(&chosen.manifest.name))
            .collect())
    }

    /// Runs the chosen capability of the built-in plugin at `index` in this
    /// process, and checks what it returns against its output schema.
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
            // As `board call` sets `BOARD_PLUGIN`: the plugin already named,
            // else this one. A put refuses a name that does not parse.
            plugin: match &environment.plugin {
                Some(text) => {
                    (text.to_str().and_then(|name| name.parse().ok())).ok_or_else(|| text.clone())
                }
                None => Ok(chosen.manifest.name.clone()),
            },
            // What the plugin's own `board` reads.
            plugins: Plugins {
                environment: environment.nested(chosen, root)?,
                known: plugins.known,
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
