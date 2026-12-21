//! The command line and what each command does with it.

use std::ffi::OsString;
use std::io::Read;

use board_model::{
    BINARY_NAME, CapabilityName, Code, DISPLAY_NAME, Fields, LogicalPath, Malformation, Next,
    PathError, Refusal,
};
pub(crate) use board_ops::entered;
use board_ops::{Board, DEFAULT_LIMIT, MAX_LIMIT, Plugins, PutError};
use board_plugin::{Limits, Target};

mod checkout;
mod foreign;
mod history;
mod lookup;
mod mount;
mod putting;
mod remove;
mod repo;
mod reread;
mod search;
mod syncing;
mod traced;
mod uri;

/// What a plugin run gets from this command line's context.
pub(crate) fn plugins(context: &Context) -> Plugins<'_> {
    Plugins {
        directory: context.plugins.as_deref(),
        environment: board_plugin::Environment {
            check: context.environment.inherited_check(),
            ..context.environment.clone()
        },
        limits: Limits::default(),
        cache: context.cache.as_deref(),
        known: None,
        leads: false,
    }
}
use clap::{CommandFactory, Parser, Subcommand};
use crumbkit::{Printed, Sink, Unparsed};

use crate::config::Context;
use crate::graft;
use crate::render::{self, Printer};
use crate::report::Output;
use crate::stdin::{Input, call, put};
use foreign::ForeignCommand;
use mount::MountCommand;
use repo::RepoCommand;
use reread::{ask, reread};
pub(crate) use traced::Traced;

const ROOT_EXAMPLES: &str = "\
Start here:
  board init                        make this git repository a board
  board check                       list degraded entries; exit 1 if any
  board ls /                        list the board's root
  board get /projects/p             print the record in projects/p.json
  board put /tasks/a < task.json    write the record and commit it
  board query 'SELECT logical, status FROM entries LIMIT 5'

A path is logical and omits .json; without a leading / it is relative to
the current directory.
A record is a JSON object whose `$type`, such as runs/suite/v1, names its
schema at .board/types/runs/suite/v1.schema.json.";

#[derive(Debug, Parser)]
#[command(
    name = BINARY_NAME,
    version = crate::version::BUILD,
    about = format!("{DISPLAY_NAME}: a fast, validated view of a git tree."),
    after_help = ROOT_EXAMPLES,
)]
pub(crate) struct Cli {
    /// Run as if Board started in this directory, as `git -C` does.
    #[arg(short = 'C', value_name = "DIR", value_hint = clap::ValueHint::DirPath, value_parser = clap::builder::OsStringValueParser::new())]
    directories: Vec<OsString>,
    /// Run as the personal board, from any directory.
    ///
    /// `personal` in `$XDG_CONFIG_HOME/board/config.json` names the personal board's directory. The run starts at its root, and any -C is taken from there.
    #[arg(long)]
    personal: bool,
    /// Read the mount holding this directory at its checkout's HEAD commit, not the commit it pins.
    ///
    /// Board then reads, for this run, the branch committed in the checkout of a repository a known board mounts, a linked worktree included, while the pointer keeps its pin. Uncommitted edits are not read. A board's own tree is read through the known board that mounts it. Refused from a board's own tree no known board mounts, from another clone, for any write, which compares against the pin, and for init and process plugins. Off by default.
    #[arg(long, conflicts_with = "personal", hide_short_help = true)]
    checkout: bool,
    /// Read through the board whose root is this directory, when more than one known board mounts the repository.
    ///
    /// Board then reads only that board's mounts and repo records, so two known boards that mount one clone are no longer ambiguous, while the run keeps the directory it started in. The directory must be a board's root, the one that holds .board/board.json; a relative one is read from the directory Board started in. Works with and without --checkout; refused for init.
    #[arg(long = "board", value_name = "DIR", conflicts_with = "personal", hide_short_help = true, value_hint = clap::ValueHint::DirPath, value_parser = clap::builder::OsStringValueParser::new())]
    through: Option<OsString>,
    #[command(flatten)]
    view: crumbkit::ViewFlags,
    /// Fail instead of asking. No command asks yet.
    #[command(flatten)]
    no_input: crumbkit::NoInput,
    #[command(subcommand)]
    command: Command,
}

impl Cli {
    /// Whether `-C`, `--personal` or `--board` chose a board, which `skills` refuses.
    fn chooses_board(&self) -> bool {
        self.personal || self.through.is_some() || !self.directories.is_empty()
    }

    /// `start` when no flag chose the board, so that a call refused as not
    /// enabled there may name the other known boards that could run it.
    fn unchosen<'a>(&self, start: &'a std::path::Path) -> Option<&'a std::path::Path> {
        (!self.chooses_board()).then_some(start)
    }
}

/// How many entries a listing shows (STANDARDS.md 23).
pub(crate) type Page = crumbkit::Page<DEFAULT_LIMIT, MAX_LIMIT>;

pub(crate) use board_ops::Prefix;
pub(crate) use putting::{Putting, credentials};
pub(crate) use search::SEARCH;
#[cfg(test)]
pub(crate) use search::{TIMEOUT_HINT, unanswered};

/// A path argument as typed: absolute, or relative to the run's prefix.
#[derive(Clone, Debug)]
pub(crate) struct Given(pub(crate) String);

impl From<String> for Given {
    fn from(text: String) -> Self {
        Self(text)
    }
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Make this git repository a board.
    #[command(after_help = "\
It writes a minimal .board/board.json, or leaves an existing one as it is,
and commits nothing. --personal also enables seven plugins, one commit
each: tasks, runs, evals, rules, plans and workflow. It names the
board in the known boards file.

Examples:
  board init
  board init --json
  board init --personal
  board init --personal --json")]
    Init(crate::init::Initing),
    /// Check every entry, or the entries under a path, and exit 1 on a degraded entry or a plugin finding.
    #[command(after_help = "\
By default it lists the degraded entries, then each enabled plugin's
findings as `finding <CODE> <PATH> <SAYS>`; the summary counts the
entries checked. --healthy adds the healthy entries last. --limit and
--all page the rows.

Examples:
  board check
  board check /projects --healthy --all
  board check --json")]
    Check {
        /// Check only the entries at or beneath this logical path, such as /projects, or . for the current directory.
        path: Option<Given>,
        /// List the healthy entries too, after the degraded entries and findings.
        #[arg(long)]
        healthy: bool,
        #[command(flatten)]
        page: Page,
    },
    /// Print the file at each path, following pointers.
    #[command(after_help = render::GET_HELP)]
    Get {
        /// Each file's logical path, such as /projects/p, or p from /projects; a JSON file's leaves out .json.
        #[arg(required = true, value_name = "PATH", num_args = 1..=MAX_LIMIT)]
        paths: Vec<Given>,
        /// Fetch an attachment's bytes from the store and print them if their digest matches.
        #[arg(long)]
        fetch: bool,
        /// Read each path in this commit (HEAD or a full id), each mount at its pin
        #[arg(long, value_name = "COMMIT", value_parser = crate::values::commit)]
        at: Option<board_ops::At>,
    },
    /// List the directory at each path.
    #[command(after_help = "\
Several paths are listed in turn, each under its own heading, and --json
prints one board/ls-report/v2 document per line. --limit applies to each
path. A path that cannot be listed is refused after the listings before it.

Examples:
  board ls
  board ls /projects --limit 20
  board ls /projects /tasks")]
    Ls {
        /// Each directory's logical path, such as /projects, or . for the current directory; the board's root when left out.
        #[arg(value_name = "PATH", num_args = 0..=MAX_LIMIT)]
        paths: Vec<Given>,
        #[command(flatten)]
        page: Page,
    },
    /// List the commits that changed what a path names.
    #[command(after_help = render::LOG_HELP)]
    Log(history::Logging),
    /// List each entry's references and what reaches it.
    #[command(after_help = render::REFS_HELP)]
    Refs(lookup::Refs),
    /// Write the record on stdin, or a file, at a path.
    #[command(after_help = "\
The record must satisfy .board/types/<namespace>/<kind>/v<n>.schema.json, the
schema its `$type` names. Each put is committed unless .board/board.json sets
`commit_on_put` to false.

Examples:
  board put /tasks/a < task.json
  board put /tasks/a --expect none < task.json
  board put --new /tasks/ < task.json
  board put --new --var suite=lint < run.json
  board get /tasks/a | board put /tasks/b
  board put /notes/plan.md < plan.md
  board put --batch < writes.jsonl")]
    Put(Putting),
    /// Remove the file at a path.
    #[command(after_help = "\
A link or mount record at the path is removed itself; a path through a
link removes the file it leads to. -r refuses a symlink. rm refuses a
record a typed reference names. Each removal is one commit unless
`commit_on_put` is false.

Examples:
  board rm /tasks/a
  board rm /tasks/a --expect 2bb218481e3ef5fe92e9fd97979a4578cab9af2c
  board rm /tasks/b -m 'Done in #12'
  board rm -r /tasks
  board rm /tasks/zz --ignore-unmatch")]
    Rm(remove::Removal),
    /// Merge the remote branch and push.
    #[command(after_help = "\
Board fetches the remote branch HEAD's branch follows, merges it into HEAD,
pushes the result, and moves git's index and working tree to it. A file
both sides changed is merged line by line where it is text. Where the two
changes cannot both stand, the remote's content is kept (a local edit of a
deleted file wins) and a board/conflict/v1 record under /conflicts/ names
both. A file edited during the sync keeps its edit and is listed as kept. A fetch runs the `git`
executable, so git's remotes, credentials and SSH config apply.

Examples:
  board sync
  board sync --no-push")]
    Sync(syncing::Syncing),
    /// Work with mounts.
    #[command(subcommand, after_help = mount::HELP)]
    Mount(MountCommand),
    /// Work with repository records.
    #[command(subcommand, after_help = repo::HELP)]
    Repo(RepoCommand),
    /// Work with foreign refs to targets outside a mount.
    #[command(subcommand, after_help = foreign::HELP)]
    Foreign(ForeignCommand),
    /// Work with plugins.
    #[command(
        subcommand,
        after_help = "\
Examples:
  board plugin list
  board plugin find --capability available
  board plugin enable tasks
  board plugin copy --name plans
  board plugin check --name count
  board plugin run --name count --capability count"
    )]
    Plugin(crate::plugin::PluginCommand),
    /// Call a plugin's capability.
    #[command(
        group = clap::ArgGroup::new("callee").required(true).args(["target", "capability"]),
        after_help = "\
With no flag, Board reads the input as JSON on stdin when the capability
admits an input property that is not a flag; `-h` on the capability says
which. With flags, Board reads stdin only when --stdin or - is given, and
sets the flags over the JSON object there. With --capability, the input
goes on stdin. An enabled plugin's name, or its alias, runs a capability
too: `board tasks available` is `board call tasks.available`.

Examples:
  board call tasks.available
  board call tasks.add < input.json
  board call --capability available < input.json
  board call tasks.available -h")]
    Call {
        /// `<plugin>.<capability>`, such as tasks.available.
        target: Option<Target>,
        /// The capability of the one enabled plugin that offers it.
        #[arg(long)]
        capability: Option<CapabilityName>,
    },
    /// Run one read-only SQL statement over the index.
    #[command(after_help = render::QUERY_EXAMPLES)]
    Query {
        /// One read-only SQL statement, quoted as one argument.
        sql: String,
        #[command(flatten)]
        page: Page,
    },
    /// Find the records a query matches.
    #[command(after_help = search::SEARCH_HELP)]
    Search(search::Searching),
    /// Install or list the skills Board ships.
    #[command(subcommand, after_help = crate::skills::HELP)]
    Skills(crate::skills::SkillsCommand),
    /// Describe Board's commands.
    #[command(subcommand, after_help = crate::describe::COMMANDS_HELP)]
    Commands(crate::describe::CommandsCommand),
    /// Describe the JSON documents that Board prints.
    #[command(subcommand, after_help = crate::describe::SCHEMAS_HELP)]
    Schemas(crate::describe::SchemasCommand),
}

impl Command {
    /// The command, when it writes where the put check does not reach, so
    /// only a person runs it.
    fn owner_only(&self) -> Option<&'static str> {
        match self {
            Command::Init(_) => Some("init"),
            Command::Plugin(crate::plugin::PluginCommand::Enable { .. }) => Some("plugin enable"),
            Command::Skills(crate::skills::SkillsCommand::Install { .. }) => Some("skills install"),
            _ => None,
        }
    }
}

/// Runs one command line against the board found from `context`, reading a
/// record from `stdin` when the command takes one.
pub(crate) fn run(
    arguments: impl IntoIterator<Item = OsString>,
    context: &Context,
    stdin: &mut dyn Read,
) -> Output {
    run_traced(arguments, context, stdin, &mut Traced::default())
}

/// Runs one command line as [`run`] does, and records in `traced` what the
/// run did.
pub(crate) fn run_traced(
    arguments: impl IntoIterator<Item = OsString>,
    context: &Context,
    stdin: &mut dyn Read,
    traced: &mut Traced,
) -> Output {
    shown(
        context,
        run_command(arguments, context, stdin, traced).warned(),
    )
}

/// `output`, when the run failed, with each span gitleaks finds a
/// credential in shown as `*`, whichever command refused, so no refusal
/// prints one, such as a value clap quotes from `--expect`
/// (docs/architecture/writes/credentials/scan.md). When gitleaks cannot
/// finish that scan, as in a run with no cache directory, nothing proves
/// what the output holds: a run refused as unscanned is refused so again
/// with this scan's reason, and any other prints the unshown refusal in
/// place of its output. The run keeps its exit code.
fn shown(context: &Context, mut output: Output) -> Output {
    if output.code == 0 {
        return output;
    }
    let Some(credentials) = credentials(context) else {
        return output;
    };
    let outputs = &mut [&mut output.stdout, &mut output.stderr];
    let Err(why) = board_ops::try_shown_output(&credentials.gitleaks, outputs) else {
        return output;
    };
    if output.error.as_deref() == Some(Code::PutUnscanned.as_str())
        && let Some(again) = unscanned_again(&output, &why)
    {
        return again;
    }
    unshown(&output, &why)
}

/// The unscanned refusal `output` printed, printed again in the same form
/// with `why` as its reason, which names no input.
fn unscanned_again(output: &Output, why: &board_ops::gitleaks::Unscanned) -> Option<Output> {
    let json = output.stdout.trim_ascii_start().starts_with(b"{");
    let error = PutError::Unscanned {
        why: why.describe(),
    };
    let refusal = Refusal::new(Code::PutUnscanned, &error, &Fields::default());
    let again = render::refused(Printer::bare(json)?, refusal);
    Some(Output {
        code: output.code,
        ..again
    })
}

/// Why a failed run prints none of its output: the scan of it could not
/// finish, for the reason it holds, which names no input.
struct Unshown(String);

impl std::fmt::Display for Unshown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the command failed, and the credential scan of what it printed could not finish, so Board prints none of it: {}",
            self.0
        )
    }
}

/// The unshown refusal, with `why` as its reason, in place of all that
/// `output` printed, as JSON when `output` printed JSON, with its exit
/// code. When no printer can be made, it prints nothing.
fn unshown(output: &Output, why: &board_ops::gitleaks::Unscanned) -> Output {
    let json = output.stdout.trim_ascii_start().starts_with(b"{");
    let error = Unshown(why.describe());
    let refusal = Refusal::new(Code::RunUnshown, &error, &Fields::default());
    let printed = Printer::bare(json).map(|printer| render::refused(printer, refusal));
    Output {
        code: output.code,
        error: Some(Code::RunUnshown.as_str().to_owned()),
        ..printed.unwrap_or_default()
    }
}

/// The parse of `arguments`, with `found` grafted below `call` in Board's
/// command tree `root`, printing what it prints, such as help, to `stdout`
/// and `stderr`.
fn parse(
    stdout: &mut Vec<u8>,
    stderr: &mut Vec<u8>,
    found: Option<&graft::Grafted>,
    root: clap::Command,
    arguments: &mut Vec<OsString>,
) -> Parse {
    let command = graft::joined(found, root, arguments);
    crumbkit::try_parse_to::<graft::Parsed>(
        &mut Sink::new(stdout, stderr),
        command,
        &graft::tool(found.map_or(&[], std::slice::from_ref)),
        arguments.clone(),
    )
}

/// What [`parse`] gives for `arguments` and `found`, with what it printed
/// to stdout and stderr. When clap printed help for `-h` of a plugin's
/// command, Board finds that command again with its short help and parses
/// once more, so a call that runs never builds the short help.
fn parsed(
    context: &Context,
    mut found: Option<graft::Grafted>,
    root: clap::Command,
    arguments: &mut Vec<OsString>,
) -> (Option<graft::Grafted>, Vec<u8>, Vec<u8>, Parse) {
    let again = (graft::short_only(arguments)
        && found.as_ref().is_some_and(graft::Grafted::is_offered))
    .then(|| (arguments.clone(), root.clone()));
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut parsed = parse(&mut stdout, &mut stderr, found.as_ref(), root, arguments);
    if let Some((typed, root)) = again
        && matches!(&parsed, Err(Unparsed::Stopped(stop)) if stop.printed() == Printed::Help)
    {
        found = graft::find_short(&typed, context.built_in, context.plugins.as_deref());
        (stdout, stderr, *arguments) = (Vec::new(), Vec::new(), typed);
        parsed = parse(&mut stdout, &mut stderr, found.as_ref(), root, arguments);
    }
    (found, stdout, stderr, parsed)
}

/// What the parse of a command line gives: the command and how it prints,
/// or what ended the run before it.
type Parse = Result<(graft::Parsed, crumbkit::Run), Unparsed>;

fn run_command(
    arguments: impl IntoIterator<Item = OsString>,
    context: &Context,
    stdin: &mut dyn Read,
    traced: &mut Traced,
) -> Output {
    // The one place the binary names its build: every board opened after
    // this, by whatever code, gates its writes as it.
    board_ops::declare_build(crate::version::BUILD);
    let mut arguments: Vec<OsString> = arguments.into_iter().collect();
    let root = crate::alias::before(&mut arguments, context, Cli::command());
    let found = graft::find(&arguments, context.built_in, context.plugins.as_deref());
    let (found, mut stdout, mut stderr, parsed) = parsed(context, found, root, &mut arguments);
    if found.as_ref().is_some_and(graft::Grafted::built_short) {
        traced.trace.count("short.built", 1);
    }
    let sink = &mut Sink::new(&mut stdout, &mut stderr);
    let (graft::Parsed { mut cli, grafted }, view) = match parsed {
        Ok(parsed) => parsed,
        Err(unparsed) => {
            if let Unparsed::Refused(refused) = &unparsed
                && let Some(output) = reread(&arguments, context, stdin, refused, traced)
            {
                return output;
            }
            let code = unparsed.print_to(sink).exit();
            graft::one_example(found.as_ref(), &mut stdout);
            let error = (code == 2).then(|| Code::CliUsage.as_str().to_owned());
            return Output {
                stdout,
                stderr,
                code,
                error,
            };
        }
    };
    if let Command::Commands(_) | Command::Schemas(_) = cli.command {
        return describe(&arguments, context, &cli, view, traced);
    }
    let printer = Printer { view };
    if let Some(command) = cli.command.owner_only()
        && let Some(refusal) = crate::asker::from_plugin(context, command)
    {
        return render::refused(printer, *refusal);
    }
    if let Command::Skills(_) = cli.command {
        return unopened(&cli, context, printer, None);
    }
    let base = cli.personal.then(|| context.personal());
    let base = base.unwrap_or_else(|| Ok(context.start.clone()));
    let start = base.and_then(|base| entered(&base, &cli.directories));
    let chosen = uri::chosen(&mut cli, context);
    let started = start.and_then(|start| Ok((start, cli.mounts_at()?, chosen?)));
    let (start, at, clone) = match started {
        Ok(started) => started,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    let start = clone.clone().unwrap_or(start);
    if let Command::Init(initing) = &cli.command {
        return crate::init::init(printer, context, &start, initing);
    }
    let through = (cli.through.as_ref()).map(|root| context.start.join(root));
    let opened = context.open_through(&start, at, through.as_deref());
    let (mut board, prefix) = match opened {
        Ok(opened) => opened,
        Err(refusal) => return unopened(&cli, context, printer, Some(*refusal)),
    };
    board.build_in(context.built_in.0);
    if let Err(refusal) = ask(&mut board, context, &cli.command) {
        return render::refused(printer, *refusal);
    }
    traced.prefix = prefix.as_ref().map(|prefix| match prefix {
        Ok(path) => path.to_string(),
        Err(PathError::Malformed { path, .. }) => path.clone(),
    });
    let prefix = prefix.as_ref();
    let from = (clone.as_deref(), cli.unchosen(&start));
    let output = match grafted {
        Some((target, mut flags, read)) => {
            graft::resolve(found.as_ref(), &mut flags, prefix);
            let input = graft::input(found.as_ref(), &flags, read, stdin);
            let calling = (&target, from.1);
            call(&board, context, printer, calling, Some(flags), input)
        }
        None => command(cli.command, &board, context, printer, prefix, from, stdin),
    };
    traced.trace.extend(board.take_trace());
    output
}

/// Runs skills, which opens no board first, and
/// `plugin list`, `find` and `search` once opening the board was `refused`,
/// which any other command prints.
fn unopened(cli: &Cli, context: &Context, printer: Printer, refused: Option<Refusal>) -> Output {
    match (&cli.command, refused) {
        (Command::Skills(command), _) => {
            crate::skills::skills(command, context, printer, cli.chooses_board())
        }
        (Command::Plugin(command), Some(refused)) => {
            crate::plugin::unopened(command, context, printer, refused)
        }
        (Command::Search(asked), Some(refused)) => {
            search::unopened(asked, context, printer, refused)
        }
        (_, Some(refused)) => render::refused(printer, refused),
        (_, None) => unreachable!("only skills runs without a board"),
    }
}

/// `board commands` and `board schemas`, which in a board also describe
/// the capabilities of the plugins it enables.
fn describe(
    arguments: &[OsString],
    context: &Context,
    cli: &Cli,
    view: crumbkit::Run,
    traced: &mut Traced,
) -> Output {
    let base = cli.personal.then(|| context.personal());
    let base = base.unwrap_or_else(|| Ok(context.start.clone()));
    let start = base.and_then(|base| entered(&base, &cli.directories));
    let (tool, notes, view) = crate::describe::grafted(arguments, context, start, view, traced);
    let printer = Printer { view };
    match &cli.command {
        Command::Commands(command) => crate::describe::commands(printer, &tool, command, notes),
        Command::Schemas(command) => {
            crate::describe::schemas(printer, &tool, command, notes, context.built_in)
        }
        _ => unreachable!("run passes only commands and schemas"),
    }
}

/// Runs `command` against `board`, reading each path it is given from
/// `prefix`, or refuses a path that does not read as a logical path there.
/// `from` is the clone the run's `board://` URIs chose, if any, and the
/// directory the run started in when no flag chose the board.
fn command(
    command: Command,
    board: &Board,
    context: &Context,
    printer: Printer,
    prefix: Option<&Prefix>,
    from: (Option<&std::path::Path>, Option<&std::path::Path>),
    stdin: &mut dyn Read,
) -> Output {
    let (clone, unchosen) = from;
    let behind = |refusal| uri::behind(refusal, clone);
    let cache = context.cache.as_deref();
    let at = |given: &[Given], name| -> Result<Vec<_>, _> {
        given.iter().map(|path| read(prefix, path, name)).collect()
    };
    // A path that does not read is refused before anything else prints.
    macro_rules! or_refuse {
        ($read:expr) => {
            match $read {
                Ok(read) => read,
                Err(refusal) => return render::refused(printer, *refusal),
            }
        };
    }
    match command {
        // `run` takes these before this match: init and skills open no board.
        Command::Init(_) | Command::Commands(_) | Command::Schemas(_) | Command::Skills(_) => {
            unreachable!()
        }
        Command::Check {
            path,
            healthy,
            page,
        } => {
            let path = or_refuse!(path.map(|path| read(prefix, &path, "check")).transpose());
            // A known boards file that cannot be read stops no check; the
            // plugins it calls then run without what it names.
            let known = context.known().unwrap_or_default();
            match board.check_with(
                path.as_ref(),
                &crate::stdin::plugin_context(context, &known),
            ) {
                Ok(report) => render::check(printer, &report, healthy, &page),
                Err(error) => render::refused(printer, behind(error.refusal())),
            }
        }
        Command::Get {
            paths,
            fetch,
            at: commit,
        } => {
            let paths = or_refuse!(at(&paths, "get"));
            lookup::get(board, printer, cache, (&paths, commit), fetch, &behind)
        }
        Command::Log(asked) => history::log(board, printer, prefix, &asked, &behind),
        Command::Put(putting) => put(board, printer, prefix, putting, stdin),
        Command::Rm(asked) => remove::remove(board, printer, (prefix, cache), asked),
        Command::Sync(asked) => syncing::run(board, printer, &asked),
        Command::Mount(asked) => mount::run(board, printer, &context.start, asked),
        Command::Repo(asked) => repo::run(board, printer, &context.start, asked),
        Command::Foreign(asked) => foreign::run(board, printer, context, prefix, asked),
        Command::Refs(asked) => {
            let paths = or_refuse!(at(&asked.paths, "refs"));
            lookup::refs(printer, board, context, &asked, &paths, &behind)
        }
        Command::Query { sql, page } => {
            let budget = Some(render::rows_budget(printer.view.budget()));
            let limit = page.limit().unwrap_or(usize::MAX);
            match board.query(&sql, limit, budget, cache) {
                Ok(report) => render::query(printer, &report),
                Err(error) => render::refused(printer, error.refusal()),
            }
        }
        Command::Search(asked) => search::search(board, context, printer, &asked),
        Command::Plugin(command) => crate::plugin::plugin(command, board, context, printer),
        Command::Call { target, capability } => {
            let target = match (target, capability) {
                (Some(target), _) => target,
                (None, Some(capability)) => Target::Capability(capability),
                (None, None) => unreachable!("clap requires a target or a capability"),
            };
            let calling = (&target, unchosen);
            call(board, context, printer, calling, None, Input::Stdin(stdin))
        }
        Command::Ls { paths, page } => {
            let mut paths = or_refuse!(at(&paths, "ls"));
            if paths.is_empty() {
                paths.push(LogicalPath::root());
            }
            lookup::ls(board, &printer, cache, &paths, &page, &behind)
        }
    }
}

/// `given` read from `prefix`, which a relative path needs to be a logical
/// path, or a refusal naming `given` as typed. A refused `..` that stays at
/// or below `/` hints the absolute path it meant.
pub(crate) fn read(
    prefix: Option<&Prefix>,
    given: &Given,
    name: &str,
) -> Result<LogicalPath, Box<Refusal>> {
    let text = given.0.as_str();
    let from = match prefix {
        Some(prefix) if !text.starts_with('/') => prefix.clone(),
        _ => Ok(LogicalPath::root()),
    };
    let from = from.map_err(|error| Box::new(plain(error.code(), &error)))?;
    from.join(text)
        .map_err(|PathError::Malformed { reason, .. }| {
            let dots = reason == Malformation::DotSegment;
            let unsupported = dots.then_some(", which Board does not support");
            let unsupported = unsupported.unwrap_or_default();
            let message =
                format!("path {text:?}, read from {from}, is refused: {reason}{unsupported}");
            let meant = dots.then(|| climbed(&from, text)).flatten();
            let step = meant.map_or_else(
                || Next::Help(name.split(' ').map(str::to_owned).collect()),
                |meant| Next::Hint(format!("use {meant} for {text}")),
            );
            Box::new(plain(Code::CliUsage, &message).with_steps(vec![step]))
        })
}

/// The folder `--new` names, read from `prefix` without its trailing `/`,
/// or a refusal when it has none or two.
pub(crate) fn read_folder(
    prefix: Option<&Prefix>,
    given: &Given,
) -> Result<LogicalPath, Box<Refusal>> {
    let folder = read(prefix, given, "put")?;
    if given.0.ends_with('/') {
        Ok(folder)
    } else {
        Err(Box::new(PutError::NotAFolder { folder }.refusal()))
    }
}

/// `text` read from `from` with each `.` and `..` resolved, for a hint only,
/// or `None` when it climbs above `/` or is malformed for another reason.
fn climbed(from: &LogicalPath, text: &str) -> Option<LogicalPath> {
    let mut segments: Vec<&str> = from.segments().collect();
    for segment in text.split('/') {
        match segment {
            "" | "." => {}
            ".." => drop(segments.pop()?),
            segment => segments.push(segment),
        }
    }
    format!("/{}", segments.join("/")).parse().ok()
}

/// A refusal with the hint for its code.
pub(crate) fn plain(code: Code, message: &dyn std::fmt::Display) -> Refusal {
    Refusal::new(code, message, &Fields::default())
}

/// The file `given` names for `name`, put or rm, read from `prefix`, or a
/// refusal when it ends in `/`, which names a folder. `rm -r` removes a
/// folder, so with `recursive` a trailing `/` is read as any path's is.
pub(crate) fn file_path(
    prefix: Option<&Prefix>,
    given: &Given,
    name: &str,
    recursive: bool,
) -> Result<LogicalPath, Box<Refusal>> {
    let Some(folder) = given.0.strip_suffix('/').filter(|_| !recursive) else {
        return read(prefix, given, name);
    };
    let message = format!("{name}'s path {} ends in /, which names a folder", given.0);
    let named = if name == "rm" { folder } else { &given.0 };
    let refusal = plain(Code::CliUsage, &message);
    let refusal = match (name, board_model::command::word(named)) {
        ("rm", Some(_)) => refusal.with_steps(vec![
            Next::Hint("leave out the slash to remove a file".to_owned()),
            Next::Run(vec!["rm".to_owned(), "-r".to_owned(), folder.to_owned()]),
        ]),
        ("rm", None) => refusal.with_hint(
            "leave out the slash to remove a file, or run board rm with -r and the folder to remove it",
        ),
        (_, Some(given)) => refusal.with_hint(format!(
            "use `--new {given}` to add a record in it, or leave out the slash to write a file"
        )),
        (_, None) => refusal.with_hint(
            "give the folder to --new to add a record in it, or leave out the slash to write a file",
        ),
    };
    Err(Box::new(refusal))
}
