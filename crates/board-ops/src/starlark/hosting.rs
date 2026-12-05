//! The host a plugin's starlark code sees when a `board plugin` command
//! runs it, as a built-in plugin's call sees one.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use board_model::{PluginName, Refusal};
use board_plugin::{CallError, Environment, VariableName};

use crate::host::{HostBoard, Hosted, Settings, Variables};
use crate::plugins::{CallFailed, Plugins};
use crate::{Board, Host};

/// The variables a plugin's starlark code may read through
/// `board.context()`: the session's and the machine's.
const PASSED: [&str; 3] = [
    "BOARD_SESSION",
    "CLAUDE_CODE_HOST_SESSION_ID",
    crate::MACHINE_VARIABLE,
];

/// What a hosted run returned and the warnings it gave, one line each.
#[derive(Debug)]
pub struct Hosting<R> {
    pub returned: R,
    pub warnings: Vec<String>,
}

impl Board {
    /// Runs `run` with the host the plugin `name` sees, as a built-in
    /// plugin's call does: its puts are checked as the plugin's, its calls
    /// are one call deeper, and it reads the session's and the machine's variables.
    pub fn hosting<R>(
        &self,
        plugins: &Plugins<'_>,
        name: &PluginName,
        run: impl FnOnce(&dyn Host) -> R,
    ) -> Result<Hosting<R>, Box<Refusal>> {
        let environment: &Environment = &plugins.environment;
        let root = self.repository().path();
        let pass: Vec<VariableName> = (PASSED.iter())
            .filter_map(|variable| variable.parse().ok())
            .collect();
        let refused = |error: CallError| Box::new(CallFailed::from(error).refusal());
        let warnings = RefCell::default();
        let host = Hosted {
            board: HostBoard::Called(self),
            settings: Settings {
                now: SystemTime::now(),
                day_start: (environment.day_start.as_ref())
                    .map(|text| text.to_string_lossy().into_owned()),
                utc_offset: environment.utc_offset,
                caller: environment.caller.as_ref().map(PathBuf::from),
                environment: Variables(
                    board_plugin::passed_as(&pass, name, environment).map_err(refused)?,
                ),
                cache_home: plugins.cache.map(Path::to_path_buf),
            },
            plugin: Ok(name.clone()),
            running: name.clone(),
            plugins: Plugins {
                environment: environment.nested_as(&pass, name, root).map_err(refused)?,
                known: plugins.known,
                signing: plugins.signing.clone(),
                signed_rounds: plugins.signed_rounds.clone(),
                leads: plugins.leads || environment.depth().map_err(refused)? == 0,
                ..*plugins
            },
            root,
            warnings: &warnings,
            memo: Rc::default(),
        };
        let returned = run(&host);
        Ok(Hosting {
            returned,
            warnings: warnings.into_inner(),
        })
    }
}
