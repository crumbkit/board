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
mod skills;
mod stdin;
mod values;
mod version;

#[cfg(test)]
mod tests;

use std::process::ExitCode;

fn main() -> ExitCode {
    let context = config::Context::read();
    let output = run::run(std::env::args_os(), &context, &mut std::io::stdin().lock());
    report::emit(&output);
    ExitCode::from(output.code)
}
