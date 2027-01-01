//! The host a plugin's starlark code sees when a `board plugin` command
//! runs it, as a built-in plugin's call sees one.

use std::rc::Rc;

use board_model::{PluginName, Refusal};
use board_plugin::{CallError, VariableName};

use crate::host::Hosted;
use crate::plugins::{CallFailed, Plugins};
use crate::{Board, Host};

/// The variables a plugin's starlark code may read through
/// `board.context()`: the session's and the machine's.
const PASSED: [&str; 4] = [
    "BOARD_SESSION",
    "CLAUDE_CODE_HOST_SESSION_ID",
    super::served::BARE_SESSION_VARIABLE,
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
        let environment = &plugins.environment;
        let root = self.repository().path();
        let pass: Vec<VariableName> = (PASSED.iter())
            .filter_map(|variable| variable.parse().ok())
            .collect();
        let refused = |error: CallError| Box::new(CallFailed::from(error).refusal());
        let host = Hosted::for_board(
            self,
            plugins,
            Ok(name.clone()),
            board_plugin::passed_as(&pass, name, environment).map_err(refused)?,
            environment.nested_as(&pass, name, root).map_err(refused)?,
            Rc::default(),
        );
        let returned = run(&host);
        Ok(Hosting {
            returned,
            warnings: host.warnings.into_inner(),
        })
    }
}
