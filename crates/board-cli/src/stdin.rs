//! The commands that read stdin: `put`, `call` and `type add`.

use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use board_model::{Code, LogicalPath, MAX_RECORD_BYTES, PluginName, RecordType, Refusal, Role};
use board_ops::agent::AGENT_VARIABLE;
use board_ops::{Board, CallFailed, Expect, KnownBoards, quoted};
use board_plugin::{CallError, Target};
use clap::Subcommand;
use serde_json::{Map, Value};

use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;
use crate::run::{Prefix, Putting, plain, plugins, read_folder};

#[derive(Debug, Subcommand)]
pub(crate) enum TypeCommand {
    /// Add a type: compile the JSON Schema on stdin and write it to .board/types/.
    #[command(after_help = "\
An equal schema already there is left as it is. One that differs only in
its top-level `x-board-folder` replaces it. Any other difference is refused,
because a changed type is a new version. The write is committed unless
.board/board.json sets `commit_on_put` to false.

Examples:
  board type add notes/note/v1 < note.schema.json
  board type add notes/note/v2 --json < note.schema.json")]
    Add {
        /// The type, `<namespace>/<kind>/v<n>`, such as notes/note/v1; never in the `board` namespace.
        #[arg(value_name = "TYPE")]
        record_type: RecordType,
    },
}

/// Where a put writes: each line of a batch, a new name in a folder or in
/// the folder the record's type declares, or a path.
enum At {
    Batch,
    New(LogicalPath),
    Declared,
    Path(LogicalPath),
}

/// `put`: a batch on stdin, or the record on stdin at a path or a new name
/// in a folder, or with `file`, stdin as a file, read whole, since a file
/// past the record bound may go to the store. At a Markdown path, stdin is
/// a record when it is a JSON object, such as a mount pointer `get` printed,
/// and a file otherwise.
pub(crate) fn put(
    board: &Board,
    printer: Printer,
    prefix: Option<&Prefix>,
    putting: Putting,
    stdin: &mut dyn Read,
) -> Output {
    let Putting {
        path,
        new,
        var,
        expect,
        batch,
        file,
        wait,
        ..
    } = putting;
    let at = match (path, new) {
        _ if batch => Ok(At::Batch),
        (Some(folder), true) => read_folder(prefix, &folder).map(At::New),
        (Some(path), false) => {
            crate::mistaken::file_path(prefix, &path, "put", false).map(At::Path)
        }
        (None, true) => Ok(At::Declared),
        (None, false) => unreachable!("clap requires a path, --new or --batch"),
    };
    let at = match at {
        Ok(at) => at,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    let markdown =
        !file && matches!(&at, At::Path(path) if Role::of(path.as_str()) == Some(Role::Markdown));
    let read = match at {
        At::Batch => Ok(Vec::new()),
        At::Path(_) if file || markdown => {
            let mut bytes = Vec::new();
            stdin.read_to_end(&mut bytes).map(|_| bytes)
        }
        At::Path(_) | At::New(_) | At::Declared => bounded(stdin),
    };
    let bytes = match read.map_err(|error| unreadable(Code::RepoUnreadable, &error)) {
        Ok(bytes) => bytes,
        Err(refusal) => return render::refused(printer, refusal),
    };
    let file = file || markdown && !json_object(&bytes);
    let expect = expect.unwrap_or(Expect::Any);
    let written = match &at {
        At::Batch => board.put_batch_waiting(&mut std::io::BufReader::new(stdin), wait),
        At::New(folder) => board.put_new_waiting(folder, &bytes, wait),
        At::Declared => board.put_declared_waiting(&var.into_iter().collect(), &bytes, wait),
        At::Path(path) if file => board.put_file_waiting(path, expect, &bytes, wait),
        At::Path(path) => board.put_waiting(path, expect, &bytes, wait),
    };
    match written {
        Ok(report) => render::put(printer, &report, None),
        Err(error) => render::refused(printer, error.refusal()),
    }
}

/// Standard input as `board` reads it.
pub(crate) trait Stdin: Read {
    /// Whether a read returns within `wait`, because the input holds data
    /// or has ended.
    fn ready(&self, wait: Duration) -> bool;
}

/// Bytes in memory, which a read always returns at once.
impl Stdin for &[u8] {
    fn ready(&self, _: Duration) -> bool {
        true
    }
}

/// The process's stdin, asked with a poll that waits at most `wait`.
impl Stdin for std::io::StdinLock<'_> {
    fn ready(&self, wait: Duration) -> bool {
        use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
        use std::os::fd::AsFd as _;
        let timeout = u16::try_from(wait.as_millis()).map_or(PollTimeout::MAX, PollTimeout::from);
        let mut polled = [PollFd::new(self.as_fd(), PollFlags::POLLIN)];
        poll(&mut polled, timeout).is_ok_and(|ready| ready > 0)
    }
}

/// How long a call given flags waits for data on stdin before it runs on
/// its flags alone.
pub(crate) const BESIDE_WAIT: Duration = Duration::from_millis(100);

/// Where a call's input comes from.
pub(crate) enum Input<'a> {
    /// JSON on stdin, which is the whole input.
    Stdin(&'a mut dyn Stdin),
    /// The flags, over a JSON object on stdin when a poll of up to
    /// [`BESIDE_WAIT`] finds one, with why Board left stdin unread when it
    /// held something else.
    Beside(&'a mut dyn Stdin, String),
    /// The flags alone, for a target nobody offers, and stdin unread.
    Ignored,
}

/// What stdin held beside a call's flags.
enum Beside {
    /// A JSON object, which the flags go over.
    Object(Map<String, Value>),
    /// Data that is not a JSON object, which Board left aside.
    Other,
    /// Whitespace, an end or a terminal.
    Empty,
    /// No data within [`BESIDE_WAIT`], so Board did not read it.
    Unready,
}

/// What `stdin` holds beside a call's flags: read only when it is no
/// terminal and a poll of up to [`BESIDE_WAIT`] finds data, and kept only
/// when it is a JSON object. Data that starts as an object and does not
/// parse is refused, since the caller meant it as the input.
fn beside(context: &Context, stdin: &mut dyn Stdin) -> Result<Beside, Refusal> {
    if context.terminal {
        return Ok(Beside::Empty);
    }
    if !stdin.ready(BESIDE_WAIT) {
        return Ok(Beside::Unready);
    }
    let bytes = bounded(stdin).map_err(|error| unreadable(Code::PluginBadInput, &error))?;
    let trimmed = bytes.trim_ascii();
    if trimmed.is_empty() {
        return Ok(Beside::Empty);
    }
    if trimmed.first() != Some(&b'{') {
        return Ok(Beside::Other);
    }
    match board_model::parse_json(trimmed) {
        Ok(Value::Object(object)) => Ok(Beside::Object(object)),
        Ok(_) => Ok(Beside::Other),
        Err(error) => Err(plain(
            Code::PluginBadInput,
            &format!(
                "the JSON object on stdin beside the flags is not one strict JSON document: {error}"
            ),
        )),
    }
}

/// `items` as a list in a sentence: `a`, `a and b`, or `a, b and c`.
fn listed(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The note that says which of `stdin`'s fields Board merged with `flags`,
/// and which of them a flag replaced, or `None` when either is empty.
fn merged(stdin: &Map<String, Value>, flags: &Map<String, Value>) -> Option<String> {
    if stdin.is_empty() || flags.is_empty() {
        return None;
    }
    let fields: Vec<String> = stdin.keys().cloned().collect();
    let given: Vec<String> = flags.keys().map(|name| format!("--{name}")).collect();
    let noun = |items: &[String], one: &str, many: &str| {
        if items.len() == 1 { one } else { many }.to_owned()
    };
    let replaced: Vec<String> = (flags.keys())
        .filter(|name| stdin.contains_key(*name))
        .map(|name| format!("--{name} replaced stdin's {name}"))
        .collect();
    let replaced = if replaced.is_empty() {
        String::new()
    } else {
        format!("; {}", replaced.join(", "))
    };
    Some(format!(
        "note: Board merged stdin's {} {} with the {} {}{replaced}\n",
        noun(&fields, "field", "fields"),
        listed(&fields),
        noun(&given, "flag", "flags"),
        listed(&given),
    ))
}

/// `call`: the target, or the capability alone, with the input from
/// `stdin` when no flag is given, or from the flags over a JSON object on
/// stdin when they are, with a note on stderr naming the fields merged. A
/// terminal on stdin, or nothing read from it, is no input. A `bad_input`
/// refusal of a call that left stdin holding data says why in its help.
/// `unchosen` is the directory the run started in when no `-C`,
/// `--personal` or `--board` chose the board; a `not_enabled` refusal there
/// names in its hint the known boards that could run the call
/// ([`elsewhere`]).
pub(crate) fn call(
    board: &Board,
    context: &Context,
    printer: Printer,
    calling: (&Target, Option<&Path>),
    flags: Option<Map<String, Value>>,
    mut stdin: Input<'_>,
) -> Output {
    let (target, unchosen) = calling;
    let flags = flags.unwrap_or_default();
    let mut note = None;
    let (read, aside) = match &mut stdin {
        Input::Stdin(stdin) if flags.is_empty() && !context.terminal => {
            (bounded(&mut **stdin), None)
        }
        Input::Beside(stdin, _) => match beside(context, &mut **stdin) {
            Ok(Beside::Object(mut object)) => {
                note = merged(&object, &flags);
                object.extend(flags);
                (Ok(Value::Object(object).to_string().into_bytes()), None)
            }
            Ok(aside) => (Ok(flagged(flags)), Some(aside)),
            Err(refusal) => return render::refused(printer, refusal),
        },
        Input::Stdin(_) | Input::Ignored => (Ok(flagged(flags)), None),
    };
    let input = match read.map_err(|error| unreadable(Code::PluginBadInput, &error)) {
        Ok(input) if input.trim_ascii().is_empty() => b"{}".to_vec(),
        Ok(input) => input,
        Err(refusal) => return render::refused(printer, refusal),
    };
    // What a plugin word's flags, and the stdin they merged, gave.
    let given = matches!(stdin, Input::Beside(..) | Input::Ignored)
        .then(|| String::from_utf8_lossy(&input).into_owned())
        .filter(|given| given != "{}");
    let known = match context.known() {
        Ok(known) => known,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    let mut plugins = plugins(context);
    plugins.environment.day_start = known.day_start().map(OsString::from);
    if let Some(agent) = known.agent() {
        let argv = Value::from(agent.to_vec()).to_string();
        (plugins.environment.inherited).or_insert(AGENT_VARIABLE, OsString::from(argv));
    }
    plugins.known = Some(&known);
    let output = match board.call(target, &input, &plugins) {
        Ok(report) => render::call(printer, &report),
        Err(error) => {
            let mut refusal = error.refusal();
            let bad = refusal.code.as_str().ends_with("::bad_input");
            let why = match (&mut stdin, aside) {
                _ if !bad => None,
                (Input::Beside(_, why), Some(Beside::Other)) => Some(why.clone()),
                (Input::Beside(stdin, _), Some(Beside::Unready)) => held(context, &mut **stdin)
                    .then(|| {
                        format!(
                            "Board ignored stdin because nothing arrived on it within {} ms of \
                             the call; pipe the input before the call, or give no flag",
                            BESIDE_WAIT.as_millis()
                        )
                    }),
                _ => None,
            };
            if let Some(why) = why {
                refusal.hint = Some(match refusal.hint.filter(|hint| !hint.is_empty()) {
                    Some(hint) => format!("{why}; {hint}"),
                    None => why,
                });
            }
            if let (Some(start), Some(plugin)) = (unchosen, not_enabled(&error))
                && let Some(hint) = elsewhere(
                    board,
                    context,
                    &known,
                    start,
                    (target, plugin),
                    given.as_deref(),
                )
            {
                refusal.hint = Some(hint);
            }
            render::refused(printer, refusal)
        }
    };
    match note {
        Some(note) => crate::guessed::noted(output, &note),
        None => output,
    }
}

/// `flags` as the JSON input they give, or nothing when there are none.
fn flagged(flags: Map<String, Value>) -> Vec<u8> {
    if flags.is_empty() {
        Vec::new()
    } else {
        Value::Object(flags).to_string().into_bytes()
    }
}

/// The plugin `error` refuses as not enabled, if it does.
fn not_enabled(error: &CallFailed) -> Option<&PluginName> {
    match error {
        CallFailed::Call {
            source: CallError::NotEnabled { plugin },
        } => Some(plugin),
        _ => None,
    }
}

/// The hint for a call of `target` refused because the board whose own
/// tree holds `start` does not enable `plugin`, naming each other known
/// board that mounts the repository holding `start` and enables it, or
/// `None` when the opened board's own tree does not hold `start` or no
/// such board is known. `given` is the input a plugin word's flags gave,
/// which `board call` reads as JSON on stdin.
fn elsewhere(
    board: &Board,
    context: &Context,
    known: &KnownBoards,
    start: &Path,
    (target, plugin): (&Target, &PluginName),
    given: Option<&str>,
) -> Option<String> {
    let opened = board.repository().path();
    if board_tree::discover(start).as_deref() != Some(opened) {
        return None;
    }
    let capability = match target {
        Target::Named { capability, .. } | Target::Capability(capability) => capability,
    };
    let (home, cache) = (context.home.as_deref(), context.cache.as_deref());
    let roots = board_ops::enabling(known, opened, start, plugin, home, cache);
    let named: Vec<String> = (roots.iter())
        .map(|root| quoted(&root.display().to_string()))
        .collect();
    let commands: Vec<String> = (named.iter())
        .map(|root| format!("`board --board {root} call {plugin}.{capability}`"))
        .collect();
    let (boards, run) = match named.as_slice() {
        [] => return None,
        [one] => (format!("the known board {one}"), commands.join("")),
        _ => (
            format!("the known boards {}", named.join(", ")),
            commands.join(" or "),
        ),
    };
    let input = given.map_or_else(
        || "the same input".to_owned(),
        |json| format!("`{json}` as JSON on stdin"),
    );
    Some(format!(
        "the board at {}, whose own tree holds this directory, does not enable {plugin}, but {boards} mount{s} this repository and enable{s} it; run {run} with {input}",
        quoted(&opened.display().to_string()),
        s = if roots.len() == 1 { "s" } else { "" },
    ))
}

/// `type add`: the schema on stdin, with a note when the board already
/// held and committed it.
pub(crate) fn type_add(
    command: TypeCommand,
    board: &Board,
    printer: Printer,
    stdin: &mut dyn Read,
) -> Output {
    let TypeCommand::Add { record_type } = command;
    let bytes = match bounded(stdin) {
        Ok(bytes) => bytes,
        Err(error) => return render::refused(printer, unreadable(Code::RepoUnreadable, &error)),
    };
    match board.type_add(&record_type, &bytes) {
        Ok(report) => {
            let held = report.writes.is_empty() && report.commit.is_none();
            let note = format!(
                "note: the board already holds this schema for {record_type}, so nothing is written"
            );
            render::put(printer, &report, held.then_some(note))
        }
        Err(error) => render::refused(printer, error.refusal()),
    }
}

/// stdin, read one byte past the record bound so a parse sees input that is
/// too large.
fn bounded(stdin: &mut dyn Read) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stdin
        .take(MAX_RECORD_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Whether `bytes` are a JSON object, whose first byte past whitespace is
/// `{`.
fn json_object(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().first() == Some(&b'{')
        && serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_ok()
}

/// Whether `stdin`, which a call left unread, holds more than whitespace.
/// Board reads it once, and only when the read returns at once, so a pipe
/// nobody closes does not hold up the refusal.
fn held(context: &Context, stdin: &mut dyn Stdin) -> bool {
    let mut start = [0; 512];
    !context.terminal
        && stdin.ready(Duration::ZERO)
        && stdin
            .read(&mut start)
            .is_ok_and(|read| !start[..read].trim_ascii().is_empty())
}

/// The refusal, with `code`, of stdin that cannot be read.
fn unreadable(code: Code, error: &std::io::Error) -> Refusal {
    plain(code, &format!("stdin cannot be read: {error}"))
}
