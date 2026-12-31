//! `board plugin list`, `find`, `enable` and `findings`, and `copy`, `check`
//! and `run` for a plugin's starlark code.

use std::ffi::OsString;

use board_model::{CapabilityName, Code, Fields, PluginName, Refusal, RefusalCode};
use board_ops::{Board, PluginFindReport, PluginListReport, Plugins};
use board_plugin::MetaFilter;
use clap::Subcommand;
use serde_json::Value;

use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;
use crate::run::{Given, Page, Prefix, plain};

/// The examples of `board plugin --help`.
pub(crate) const HELP: &str = "\
Examples:
  board plugin list
  board plugin find --capability available
  board plugin enable tasks
  board plugin findings
  board plugin copy --name plans
  board plugin check --name count
  board plugin run --name count --capability count";

#[derive(Debug, Subcommand)]
pub(crate) enum PluginCommand {
    /// List the installed plugins, their capabilities and whether this board enables them.
    #[command(after_help = "\
Examples:
  board plugin list
  board plugin list --long
  board plugin list --json")]
    List {
        #[command(flatten)]
        page: Page,
    },
    /// List the installed plugins' capabilities, or those that match every filter.
    #[command(after_help = "\
When more than one capability matches, each line is cut to 80 columns;
--long prints every description whole.

Examples:
  board plugin find
  board plugin find --capability available
  board plugin find --capability available --long
  board plugin find --meta category=tasks --json")]
    Find {
        /// Only capabilities of this name.
        #[arg(long)]
        capability: Option<CapabilityName>,
        /// `<key>=<value>`: the capability's metadata, or else its plugin's, holds this string.
        #[arg(long = "meta")]
        filters: Vec<MetaFilter>,
        #[command(flatten)]
        page: Page,
    },
    /// Enable an installed plugin: write the schemas it ships, then name it in .board/board.json.
    #[command(after_help = "\
Examples:
  board plugin enable tasks
  board plugin enable tasks --json")]
    Enable {
        /// The installed plugin's name, as `board plugin list` shows it.
        name: PluginName,
    },
    /// Run the check of each enabled installed plugin, keep its findings for board check, and exit 1 on a finding.
    #[command(after_help = "\
An installed plugin's check is a program, which board check does not run.
board check shows the findings kept here until HEAD moves, an entry the
check reads changes, or the plugin's folder path or manifest changes. A
change to the plugin's program alone leaves them in place.

Examples:
  board plugin findings
  board plugin findings /tasks --json")]
    Findings {
        /// List only the findings at or beneath this logical path, such as /tasks; a check of one path keeps nothing.
        path: Option<Given>,
        #[command(flatten)]
        page: Page,
    },
    /// Copy a built-in plugin's starlark code into the board to customise it.
    #[command(after_help = "\
Note: a copy may not run programs, so a copy of a plugin whose code runs one,
such as tasks, does not load.

Examples:
  board plugin copy --name plans
  board plugin copy --name plans --json")]
    Copy {
        /// The built-in plugin whose shipped code to copy.
        #[arg(long)]
        name: PluginName,
    },
    /// Check that a plugin's starlark code parses and defines each capability.
    #[command(after_help = "\
Examples:
  board plugin check --name count
  board plugin check --name count --json")]
    Check {
        /// The plugin: the board's copy at `/plugins/<name>/`, else the code Board ships.
        #[arg(long)]
        name: PluginName,
    },
    /// Run a capability of a board's own plugin.
    #[command(after_help = "\
Examples:
  board plugin run --name count --capability count
  board plugin run --name count --capability count --input '{\"n\": 2}' --json")]
    Run {
        /// The board's plugin at `/plugins/<name>/`.
        #[arg(long)]
        name: PluginName,
        /// The capability its record offers.
        #[arg(long)]
        capability: CapabilityName,
        /// The capability's input as a JSON object; `{}` when left out.
        #[arg(long, default_value = "{}")]
        input: String,
    },
}

/// The plugins a plugin's starlark code reaches, with the known boards, as
/// `board call` gives a built-in plugin.
fn with_plugins(
    context: &Context,
    printer: Printer,
    run: impl FnOnce(&Plugins<'_>, Printer) -> Output,
) -> Output {
    let known = match context.known() {
        Ok(known) => known,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    let mut plugins = crate::run::plugins(context);
    plugins.environment.day_start = known.day_start().map(OsString::from);
    plugins.known = Some(&known);
    run(&plugins, printer)
}

/// `board plugin run`: the capability's input read as a JSON object, then
/// the run.
fn run_code(
    board: &Board,
    context: &Context,
    printer: Printer,
    (name, capability, input): (PluginName, CapabilityName, String),
) -> Output {
    let Ok(input @ Value::Object(_)) = board_model::parse_json(input.as_bytes()) else {
        let message = format!("--input {input} is not a JSON object");
        let refusal = Refusal::new(Code::PluginBadInput, message, &Fields::default());
        return render::refused(printer, refusal);
    };
    with_plugins(context, printer, |plugins, printer| {
        match board.plugin_run(plugins, (&name, capability.as_str()), &input) {
            Ok(ran) => render::plugin_run(printer, &ran),
            Err(refusal) => render::refused(printer, *refusal),
        }
    })
}

/// `output` with a `warning:` line on stderr for each of `warnings`, in
/// either format and escaped, as a call's warnings print.
fn warned(mut output: Output, warnings: &[String]) -> Output {
    for line in warnings {
        output
            .stderr
            .extend(format!("{}\n", render::warning_line(line)).into_bytes());
    }
    output
}

/// What `board check` lists beyond the degraded entries and findings.
#[derive(Clone, Copy, Debug, clap::Args)]
pub(crate) struct Shown {
    /// List the healthy entries too, last.
    #[arg(long)]
    pub(crate) healthy: bool,
    /// Name each entry that .board/board.json leaves out.
    #[arg(long)]
    pub(crate) left_out: bool,
}

/// `board check`, or without `shown` `board plugin findings`: the check
/// of the entries and each built-in plugin, or of each enabled installed
/// plugin, at or beneath `path` read from `prefix`, with the known boards.
pub(crate) fn check(
    board: &Board,
    (context, printer): (&Context, Printer),
    (prefix, behind): (Option<&Prefix>, &dyn Fn(Refusal) -> Refusal),
    (path, shown, page): (Option<Given>, Option<Shown>, &Page),
) -> Output {
    let name = if shown.is_some() {
        "check"
    } else {
        "plugin findings"
    };
    let path = path.map(|path| crate::run::read(prefix, &path, name));
    let path = match path.transpose() {
        Ok(path) => path,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    // A known boards file that cannot be read stops no check; the plugins
    // it calls then run without what it names.
    let known = context.known().unwrap_or_default();
    let plugins = crate::stdin::plugin_context(context, &known);
    let checked = match shown {
        Some(_) => board.check_with(path.as_ref(), &plugins),
        None => board.check_installed(path.as_ref(), &plugins),
    };
    match checked {
        Ok(report) => render::check(printer, &report, shown, page),
        Err(error) => render::refused(printer, behind(error.refusal())),
    }
}

/// `board plugin <command>`, with relative paths read from `prefix`.
pub(crate) fn plugin(
    command: PluginCommand,
    board: &Board,
    (context, printer): (&Context, Printer),
    read: (Option<&Prefix>, &dyn Fn(Refusal) -> Refusal),
) -> Output {
    match command {
        PluginCommand::Findings { path, page } => {
            check(board, (context, printer), read, (path, None, &page))
        }
        PluginCommand::Enable { name } => {
            let commands = crate::alias::commands();
            let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
            let (plugins, cache) = (context.plugins.as_deref(), context.cache.as_deref());
            match board.plugin_enable(plugins, cache, &name, &commands) {
                Ok(report) => {
                    let mut warnings = (board.plugin_list(plugins).ok())
                        .map_or_default(|listed| listed.needs_missing(Some(&name)));
                    board.shown_warnings(&mut warnings);
                    warned(render::plugin_enable(printer, &report), &warnings)
                }
                Err(error) => render::refused(printer, plain(error.code(), &error)),
            }
        }
        PluginCommand::List { page } => match board.plugin_list(context.plugins.as_deref()) {
            Ok(mut report) => with_plugins(context, printer, |plugins, printer| {
                match board.starlark_plugins(plugins) {
                    Ok(starlark_plugins) => {
                        report.coded(starlark_plugins);
                        let mut warnings = report.needs_missing(None);
                        board.shown_warnings(&mut warnings);
                        warned(render::plugin_list(printer, &report, &page), &warnings)
                    }
                    Err(refusal) => render::refused(printer, *refusal),
                }
            }),
            Err(error) => render::refused(printer, plain(error.code(), &error)),
        },
        PluginCommand::Copy { name } => with_plugins(context, printer, |plugins, printer| {
            match board.plugin_copy(plugins, &name) {
                Ok(copied) => render::plugin_copy(printer, &copied),
                Err(refusal) => render::refused(printer, *refusal),
            }
        }),
        PluginCommand::Check { name } => with_plugins(context, printer, |plugins, printer| {
            match board.plugin_check(plugins, &name) {
                Ok(checked) => render::plugin_check(printer, &checked),
                Err(refusal) => render::refused(printer, *refusal),
            }
        }),
        PluginCommand::Run {
            name,
            capability,
            input,
        } => run_code(board, context, printer, (name, capability, input)),
        PluginCommand::Find {
            capability,
            filters,
            page,
        } => match board.plugin_find(context.plugins.as_deref(), capability.as_ref(), &filters) {
            Ok(report) => render::plugin_find(printer, &report, &page),
            Err(error) => render::refused(printer, plain(error.code(), &error)),
        },
    }
}

/// The note on stderr of `plugin list` and `plugin find` as text where no
/// board is found.
const UNOPENED: &str = "note: No board opens here, so no plugin is enabled; `board init` in a git repository makes one, and `board --personal plugin list` lists your personal board's plugins.\n";

/// `board plugin list` and `find` where opening the board was `refused`:
/// when no board is found, the plugins Board ships and those in the plugins
/// directory, each disabled. Otherwise, and for `enable`, the refusal.
pub(crate) fn unopened(
    command: &PluginCommand,
    context: &Context,
    printer: Printer,
    refused: Refusal,
) -> Output {
    let unfound = refused.code == RefusalCode::Board(Code::ConfigNotFound);
    let (built_in, plugins) = (context.built_in, context.plugins.as_deref());
    // The printer goes to the render, so whether it prints JSON is read first.
    let json = printer.json();
    let mut output = match command {
        PluginCommand::List { page } if unfound => {
            match PluginListReport::unopened(built_in, plugins) {
                Ok(report) => render::plugin_list(printer, &report, page),
                Err(error) => return render::refused(printer, plain(error.code(), &error)),
            }
        }
        PluginCommand::Find {
            capability,
            filters,
            page,
        } if unfound => {
            match PluginFindReport::unopened(built_in, plugins, capability.as_ref(), filters) {
                Ok(report) => render::plugin_find(printer, &report, page),
                Err(error) => return render::refused(printer, plain(error.code(), &error)),
            }
        }
        // Another refusal, or `enable`, which needs a board.
        _ => return render::refused(printer, refused),
    };
    if !json {
        output.stderr.extend_from_slice(UNOPENED.as_bytes());
    }
    output
}
