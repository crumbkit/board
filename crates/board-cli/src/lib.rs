//! The `board` library: parses arguments, reads configuration once and
//! prints one report (docs/architecture.md, Commands). Every operation is in
//! `board-ops`.

// `crates/board-cli/src/config.rs` is in `.github/owner-paths` and names
// `board_plugins::BUILT_IN`; keep that extern-prelude name pointing at
// `board_ops` so `board-plugins` stays dissolved without editing `config.rs`.
extern crate board_ops as board_plugins;

mod alias;
mod asker;
mod config;
#[doc(hidden)]
pub mod describe;
#[doc(hidden)]
pub mod graft;
mod init;
mod plugin;
#[doc(hidden)]
pub mod render;
#[doc(hidden)]
pub mod report;
#[doc(hidden)]
pub mod run;
#[doc(hidden)]
pub mod skills;
mod stdin;
mod values;
#[doc(hidden)]
pub mod version;

use std::ffi::OsString;
use std::fmt;
use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

#[doc(hidden)]
pub use report::{Output, grouped};
#[doc(hidden)]
pub use run::Traced;
#[doc(hidden)]
pub use skills::SKILLS;

/// Runs the `board` binary against the process's arguments, environment and
/// standard input.
pub fn main() -> ExitCode {
    // The guard writes the run's line, if `ended` has not, when main returns
    // (docs/architecture/usage-log.md).
    let _log = board_plugin::start_usage_log();
    board_ops::on_building(report::building);
    let context = config::Context::read();
    let output = run::run(std::env::args_os(), &context, &mut std::io::stdin().lock());
    report::emit(&output);
    // Board never calls crumbkit's `finish`, so it gives the usage log the
    // exit code and stdout's size itself.
    crumbkit::events::ended(output.code, report::stdout_bytes(&output))
}

/// Environment and paths for an in-process test run of `board`.
#[doc(hidden)]
#[derive(Debug)]
pub struct RunContext {
    pub start: PathBuf,
    pub home: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub plugins: Option<PathBuf>,
    pub boards: Option<PathBuf>,
    pub environment: board_plugin::Environment,
    pub terminal: bool,
    pub shows_person: bool,
    pub built_in: board_ops::BuiltIn,
}

/// Runs `arguments` in-process against `context` and `stdin`, recording what
/// the run opened in `traced`.
#[doc(hidden)]
pub fn run_traced(
    arguments: impl IntoIterator<Item = OsString>,
    context: &RunContext,
    stdin: &mut dyn Read,
    traced: &mut Traced,
) -> Output {
    let inner = config::Context {
        start: context.start.clone(),
        home: context.home.clone(),
        cache: context.cache.clone(),
        plugins: context.plugins.clone(),
        boards: context.boards.clone(),
        environment: context.environment.clone(),
        terminal: context.terminal,
        shows_person: context.shows_person,
        built_in: context.built_in,
    };
    run::run_traced(arguments, &inner, stdin, traced)
}

impl render::Printer {
    /// A printer for `words`, the command line after `board`, that prints
    /// JSON when `json` is set.
    ///
    /// # Panics
    ///
    /// Panics if crumbkit refuses the fixed flags.
    #[doc(hidden)]
    pub fn of(json: bool, words: &[&str]) -> Self {
        use clap::CommandFactory as _;
        let args = std::iter::once("board").chain(words.iter().copied());
        let view = crumbkit::Run::new_to(
            &mut crumbkit::Sink::new(std::io::sink(), std::io::sink()),
            crumbkit::ViewFlags::new().json(json),
            crumbkit::DryRun::default(),
            run::Cli::command(),
            &render::TOOL,
            args,
        )
        .expect("crumbkit refuses only --full without --json or --fields with --long or --full, and these flags set neither");
        Self { view }
    }
}

impl fmt::Debug for render::Printer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Printer(..)")
    }
}

impl fmt::Debug for skills::Skill {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Skill").field(&self.name).finish()
    }
}

impl fmt::Debug for graft::Grafted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Grafted(..)")
    }
}

impl fmt::Debug for graft::Parsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Parsed").field(&self.grafted).finish()
    }
}
