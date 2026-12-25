//! The commands that read stdin: `put` and `call`.

use std::borrow::Cow;
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;

use board_model::command::word;
use board_model::{Code, LogicalPath, MAX_RECORD_BYTES, Next, PluginName, Refusal, Role};
use board_ops::agent::AGENT_VARIABLE;
use board_ops::{Board, CallFailed, Expect, KnownBoards};
use board_plugin::{CallError, Target};
use serde_json::{Map, Value};

use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;
use crate::run::{Prefix, Putting, plain, plugins, read_folder};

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
/// past the record bound may go to the store, or with `as_is`, stdin's
/// bytes unchecked at the record's file, read whole so a put over the size
/// limit names its size. At a Markdown path, stdin is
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
        checking,
        ..
    } = putting;
    let as_is = checking.as_is;
    let at = match (path, new) {
        _ if batch => Ok(At::Batch),
        (Some(folder), true) => read_folder(prefix, &folder).map(At::New),
        (Some(path), false) => crate::run::file_path(prefix, &path, "put", false).map(At::Path),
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
        At::Path(_) if file || markdown || as_is => {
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
        At::Path(path) if as_is => board.put_as_is_waiting(path, expect, &bytes, wait),
        At::Path(path) if file => board.put_file_waiting(path, expect, &bytes, wait),
        At::Path(path) => board.put_waiting(path, expect, &bytes, wait),
    };
    match written {
        Ok(report) => render::put(printer, &report, None),
        Err(error) => render::refused(printer, error.listed_refusal()),
    }
}

/// Where a call's input comes from.
pub(crate) enum Input<'a> {
    /// JSON on stdin, which is the whole input.
    Stdin(&'a mut dyn Read),
    /// The flags, over the JSON object on stdin, read to its end, which
    /// `--stdin` or `-` asked for.
    Beside(&'a mut dyn Read),
    /// The flags alone, and stdin unread, with why when the capability
    /// takes flags, which a `bad_input` refusal adds to its help when stdin
    /// is no terminal.
    Flags(Option<String>),
}

/// The JSON object on `stdin` that `--stdin` or `-` asked for, read to its
/// end, or `None` when stdin is a terminal or holds only whitespace. JSON
/// that does not parse, or that is not an object, is refused, since the
/// caller meant it as the input.
fn beside(
    context: &Context,
    stdin: &mut dyn Read,
) -> Result<Option<Map<String, Value>>, Box<Refusal>> {
    if context.terminal {
        return Ok(None);
    }
    let bytes =
        bounded(stdin).map_err(|error| Box::new(unreadable(Code::PluginBadInput, &error)))?;
    let trimmed = bytes.trim_ascii();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let refused = |why: String| {
        Box::new(plain(
            Code::PluginBadInput,
            &format!("the stdin that --stdin asked Board to read {why}"),
        ))
    };
    match board_model::parse_json(trimmed) {
        Ok(Value::Object(object)) => Ok(Some(object)),
        Ok(_) => Err(refused(
            "is JSON but not an object; give one JSON object, which the flags go over".to_owned(),
        )),
        Err(error) => Err(refused(format!("is not one strict JSON document: {error}"))),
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
/// `stdin` when no flag is given, from the flags over the JSON object on
/// stdin when `--stdin` or `-` asks for it, with a note on stderr naming
/// the fields merged, or else from the flags alone. A terminal on stdin, or
/// nothing read from it, is no input. A `bad_input` refusal of a call that
/// left stdin unread, when stdin is no terminal, says why in its help.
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
    let (read, unread) = match &mut stdin {
        Input::Stdin(stdin) if flags.is_empty() && !context.terminal => {
            (bounded(&mut **stdin), None)
        }
        Input::Beside(stdin) => match beside(context, &mut **stdin) {
            Ok(Some(mut object)) => {
                note = merged(&object, &flags);
                object.extend(flags);
                (Ok(Value::Object(object).to_string().into_bytes()), None)
            }
            Ok(None) => (Ok(flagged(flags)), None),
            Err(refusal) => return render::refused(printer, *refusal),
        },
        Input::Flags(why) => (Ok(flagged(flags)), why.take()),
        Input::Stdin(_) => (Ok(flagged(flags)), None),
    };
    let input = match read.map_err(|error| unreadable(Code::PluginBadInput, &error)) {
        Ok(input) if input.trim_ascii().is_empty() => b"{}".to_vec(),
        Ok(input) => input,
        Err(refusal) => return render::refused(printer, refusal),
    };
    // What a plugin word's flags, and the stdin they merged, gave.
    let given = matches!(stdin, Input::Beside(..) | Input::Flags(..))
        .then(|| String::from_utf8_lossy(&input).into_owned())
        .filter(|given| given != "{}");
    let known = match context.known() {
        Ok(known) => known,
        Err(refusal) => return render::refused(printer, *refusal),
    };
    let plugins = plugin_context(context, &known);
    let output = match board.call(target, &input, &plugins) {
        Ok(report) => render::call(printer, &report, context.shows_person),
        Err(error) => {
            let mut refusal = error.refusal();
            let bad = refusal.code.as_str().ends_with("::bad_input");
            if let Some(why) = unread.filter(|_| bad && !context.terminal) {
                refusal.hint = Some(match refusal.hint.filter(|hint| !hint.is_empty()) {
                    Some(hint) => format!("{why}; {hint}"),
                    None => why,
                });
            }
            if let (Some(start), Some(plugin)) = (unchosen, not_enabled(&error))
                && let Some(steps) = elsewhere(
                    board,
                    context,
                    &known,
                    start,
                    (target, plugin),
                    given.as_deref(),
                )
            {
                refusal = refusal.with_steps(steps);
            }
            render::refused(printer, refusal)
        }
    };
    match note {
        Some(note) => output.noted(&note),
        None => output,
    }
}

/// What a plugin a command calls gets from `context` and the `known`
/// boards: the day's start, the agent's command line and the known boards.
pub(crate) fn plugin_context<'a>(
    context: &'a Context,
    known: &'a KnownBoards,
) -> board_ops::Plugins<'a> {
    let mut plugins = plugins(context);
    plugins.environment.day_start = known.day_start().map(OsString::from);
    if let Some(agent) = known.agent() {
        let argv = Value::from(agent.to_vec()).to_string();
        (plugins.environment.inherited).or_insert(AGENT_VARIABLE, OsString::from(argv));
    }
    plugins.known = Some(known);
    plugins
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

/// The steps for a call of `target` refused because the board whose own
/// tree holds `start` does not enable `plugin`: why, and then the call
/// through each other known board that mounts the repository holding
/// `start` and enables it. Or
/// `None` when the opened board's own tree does not hold `start` or no
/// such board is known. `given` is the input a plugin word's flags gave,
/// which `board call` reads as JSON on stdin; with it, the steps are one
/// hint that names each call beside that input.
fn elsewhere(
    board: &Board,
    context: &Context,
    known: &KnownBoards,
    start: &Path,
    (target, plugin): (&Target, &PluginName),
    given: Option<&str>,
) -> Option<Vec<Next>> {
    let opened = board.repository().path();
    if board_tree::discover(start).as_deref() != Some(opened) {
        return None;
    }
    let capability = match target {
        Target::Named { capability, .. } | Target::Capability(capability) => capability,
    };
    let (home, cache) = (context.home.as_deref(), context.cache.as_deref());
    let roots = board_ops::enabling(known, opened, start, plugin, home, cache, context.built_in);
    // A directory that cannot print as one word leaves out the hint.
    let named: Vec<String> = (roots.iter())
        .map(|root| word(&root.display().to_string()).map(Cow::into_owned))
        .collect::<Option<_>>()?;
    let opened_word = word(&opened.display().to_string())?.into_owned();
    let boards = match named.as_slice() {
        [] => return None,
        [one] => format!("the known board {one}"),
        _ => format!("the known boards {}", named.join(", ")),
    };
    let s = if roots.len() == 1 { "s" } else { "" };
    let why = format!(
        "the board at {opened_word}, whose own tree holds this directory, does not enable {plugin}, but {boards} mount{s} this repository and enable{s} it"
    );
    let target = format!("{plugin}.{capability}");
    // A typed call carries no input, so input a plugin word's flags gave
    // keeps each call inside the hint beside that input.
    if let Some(json) = given {
        let run = (named.iter())
            .map(|root| format!("`board --board {root} call {target}`"))
            .collect::<Vec<_>>()
            .join(" or ");
        return Some(vec![Next::Hint(format!(
            "{why}; run {run} with `{json}` as JSON on stdin"
        ))]);
    }
    let calls = roots.iter().map(|root| {
        let root = root.display().to_string();
        Next::Run(vec![
            "--board".to_owned(),
            root,
            "call".to_owned(),
            target.clone(),
        ])
    });
    let why = format!("{why}; run the call there with the same input");
    Some(std::iter::once(Next::Hint(why)).chain(calls).collect())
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

/// The refusal, with `code`, of stdin that cannot be read.
fn unreadable(code: Code, error: &std::io::Error) -> Refusal {
    plain(code, &format!("stdin cannot be read: {error}"))
}
