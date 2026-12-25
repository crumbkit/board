//! The `board` binary: it parses arguments, reads configuration once and
//! prints one report (docs/architecture.md, Commands). Every operation is in
//! `board-ops`.

mod alias;
mod asker;
mod config;
mod describe;
mod graft;
mod init;
mod plugin;
mod render;
mod report;
mod run;
mod self_commands;
mod skills;
mod stdin;
mod values;
mod version;

#[cfg(test)]
mod tests;

use std::process::ExitCode;

/// A snapshot allocates and frees a value for each row of the working tree,
/// about 50,000 a run, and mimalloc does that faster than the system
/// allocator.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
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
