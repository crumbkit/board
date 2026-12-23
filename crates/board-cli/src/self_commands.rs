//! `board self usage`, `board self figures list`, `board self runs list`
//! and `board self runs export`, which read Board's usage log back
//! (docs/architecture/usage-log.md). They run in any directory and open no
//! board.

use clap::Subcommand;
use crumbkit::help::{Effects, Leaf};
use crumbkit_usage::{
    SELF_FIGURES_LIST, SELF_RUNS_EXPORT, SELF_RUNS_LIST, SELF_USAGE, SelfFigures, SelfRuns,
    SelfRunsExport, SelfUsage,
};

use crate::render::{Printer, TOOL};
use crate::report::Output;

/// The examples of `board self`.
pub(crate) const HELP: &str = "\
Each run of board appends one line to its usage log, and these commands
read it. BOARD_USAGE_LOG=off turns the log off.

Examples:
  board self usage
  board self figures list
  board self runs list
  board self runs export --json";

/// The commands that review Board itself, from its usage log.
#[derive(Debug, Subcommand)]
pub(crate) enum SelfCommand {
    /// Report the patterns in Board's usage log where callers waste effort.
    #[command(after_help = "\
Examples:
  board self usage
  board self usage --since 1d")]
    Usage(SelfUsage),
    /// Work with the figures of each command in Board's usage log.
    #[command(
        subcommand,
        after_help = "\
Examples:
  board self figures list"
    )]
    Figures(FiguresCommand),
    /// Work with each run in Board's usage log.
    #[command(
        subcommand,
        after_help = "\
Examples:
  board self runs list
  board self runs export --json"
    )]
    Runs(RunsCommand),
}

/// The commands for the figures in Board's usage log.
#[derive(Debug, Subcommand)]
pub(crate) enum FiguresCommand {
    /// List the figures of each command in Board's usage log.
    #[command(after_help = "\
Examples:
  board self figures list
  board self figures list --json")]
    List(SelfFigures),
}

/// The commands for the runs in Board's usage log.
#[derive(Debug, Subcommand)]
pub(crate) enum RunsCommand {
    /// List each run in Board's usage log, grouped by session.
    #[command(after_help = "\
Examples:
  board self runs list
  board self runs list --json")]
    List(SelfRuns),
    /// Print the records of Board's usage log after a run, oldest first.
    #[command(after_help = "\
Examples:
  board self runs export --json")]
    Export(SelfRunsExport),
}

/// The leaf of `self usage`, whose notes name the log's file and
/// `BOARD_USAGE_LOG`. Each leaf's examples are in its `after_help`, as every
/// other command's are.
pub(crate) const USAGE: Leaf =
    crumbkit_usage::self_usage_leaf!(&["self", "usage"], "board", "BOARD_USAGE_LOG");

/// The leaf of `self figures list`.
pub(crate) const FIGURES: Leaf = Leaf::new(&["self", "figures", "list"])
    .effects(Effects::read_only())
    .document(SELF_FIGURES_LIST);

/// The leaf of `self runs list`.
pub(crate) const RUNS: Leaf = Leaf::new(&["self", "runs", "list"])
    .effects(Effects::read_only())
    .document(SELF_RUNS_LIST);

/// The leaf of `self runs export`.
pub(crate) const EXPORT: Leaf = Leaf::new(&["self", "runs", "export"])
    .effects(Effects::read_only())
    .stream(SELF_RUNS_EXPORT);

/// Runs `command`, printing through `printer`.
pub(crate) fn run(command: &SelfCommand, printer: Printer) -> Output {
    let mut view = printer.view;
    match command {
        SelfCommand::Usage(args) => {
            let found = crumbkit_usage::findings(&mut view, &TOOL, args);
            Printer { view }.kit(SELF_USAGE, Ok(found))
        }
        SelfCommand::Figures(FiguresCommand::List(args)) => {
            let figures = crumbkit_usage::figures(&mut view, &TOOL, args);
            Printer { view }.kit(SELF_FIGURES_LIST, Ok(figures))
        }
        SelfCommand::Runs(RunsCommand::List(args)) => {
            let runs = crumbkit_usage::runs(&mut view, &TOOL, args);
            Printer { view }.kit(SELF_RUNS_LIST, Ok(runs))
        }
        SelfCommand::Runs(RunsCommand::Export(args)) => crate::report::export(view, args),
    }
}
