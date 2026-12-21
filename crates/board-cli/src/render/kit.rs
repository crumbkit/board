//! Printing a result through crumbkit, in crumbkit's own formats.

use std::fmt;
use std::fmt::Write as _;

use board_model::{Next, Refusal, RefusalCode, Then};
use crumbkit::help::Help;
use crumbkit::tool::{Failures, Output as Printing, RefusalContext};
use crumbkit::{
    Batch, Call, Code, Document, Failure, Field, FieldValue, Line, Lines, Listing, Problem,
    Program, Prose, Recovery, Row, Rows, Sink, Spelling, Tool, codes,
};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::report::Output;

/// How Board prints: its budget, and the same text on a terminal as in a
/// pipe.
pub(crate) const TOOL: Tool = tool(super::BUDGET);

const fn tool(budget: usize) -> Tool {
    Tool::new()
        .output(
            Printing::new()
                .budget(
                    budget,
                    "a reader asks again for the paths and rows a run leaves out",
                )
                .without_terminal_detection("Board's tests read its text from a pipe"),
        )
        .failures(Failures::new().refusal_alternatives(path_fixed))
        .help(Help::new().leaves(super::LEAVES).groups(&[super::GOALS]))
}

/// For a path refused only for its form, the refused line with the path
/// given its leading `/` and without `.json`. crumbkit offers it when that
/// line parses.
fn path_fixed(context: &RefusalContext<'_>) -> Vec<Call> {
    let (Some("path" | "paths"), Some(value)) = (context.argument(), context.value()) else {
        return Vec::new();
    };
    let stem = value.strip_suffix(".json").unwrap_or(value);
    let mut words: Vec<String> = (context.words().iter())
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let Some(at) = words.iter().position(|word| word == value) else {
        return Vec::new();
    };
    words[at] = format!("/{}", stem.trim_start_matches('/'));
    vec![Call::typed(words)]
}

/// A Board refusal, as crumbkit prints a failure.
#[derive(Debug)]
pub(crate) struct Refused(pub(crate) Refusal);

impl Refused {
    pub(crate) const fn new(refusal: Refusal) -> Self {
        Self(refusal)
    }
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.message)
    }
}

impl std::error::Error for Refused {}

/// The code of a refusal whose code is not three valid segments.
const UNHELD: Code<'static> = Code::from_spelling(board_model::Code::OutputUnheld.as_str());

impl Failure for Refused {
    fn code(&self) -> Code<'_> {
        let code = self.0.code.as_str();
        // crumbkit exits 2 only for its own usage code.
        if code == board_model::Code::CliUsage.as_str() {
            return codes::CLI_USAGE;
        }
        Code::runtime(code).unwrap_or(UNHELD)
    }

    /// A refusal's first step, or its hint as text when it has no steps.
    fn recovery(&self) -> Recovery {
        if let Some(step) = self.0.steps.first() {
            return recovery(step);
        }
        self.0.hint.clone().map_or_else(
            || Recovery::None {
                reason: "the plugin gave no hint".to_owned(),
            },
            Recovery::Hint,
        )
    }

    /// Each step of a refusal after its first.
    fn alternatives(&self) -> Vec<Recovery> {
        self.0.steps.iter().skip(1).map(recovery).collect()
    }

    fn fields(&self) -> Vec<Field<'_>> {
        (self.0.fields.iter())
            .filter_map(|(name, value)| Some(Field::new(name, FieldValue::from_json(value)?)))
            .collect()
    }
}

/// A refusal's `step` as crumbkit's recovery.
fn recovery(step: &Next) -> Recovery {
    match step {
        Next::Run(words) => Recovery::Run(Call::typed(words.clone())),
        Next::Help(path) => Recovery::Run(Call::help(path.clone())),
        Next::Program { program, args } => Recovery::program(Program::new(program), args.clone()),
        Next::After { repair, then } => Recovery::after(
            repair.clone(),
            match then {
                Then::Run(words) => crumbkit::Then::Run(Call::typed(words.clone())),
                Then::Retry => crumbkit::Then::Retry,
            },
        ),
        Next::Retry => Recovery::Retry,
        Next::Hint(advice) => Recovery::Hint(advice.clone()),
    }
}

/// A value Board builds as JSON, which prints as `text`: a command's
/// answer as prose, or a listing's summary.
#[derive(Serialize, JsonSchema)]
#[serde(transparent)]
pub(crate) struct Said {
    value: Value,
    #[serde(skip)]
    text: String,
}

impl Said {
    pub(crate) const fn new(value: Value, text: String) -> Self {
        Self { value, text }
    }
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// A row Board builds as JSON, printed whole. As text it prints its own
/// line, or its JSON on one line when it has none.
#[derive(Serialize, JsonSchema)]
#[serde(transparent)]
pub(crate) struct Whole {
    value: Value,
    #[serde(skip)]
    line: Option<String>,
}

impl Whole {
    pub(crate) const fn new(value: Value) -> Self {
        Self { value, line: None }
    }

    pub(crate) const fn lined(value: Value, line: String) -> Self {
        Self {
            value,
            line: Some(line),
        }
    }
}

impl Row for Whole {
    const COLUMNS: &'static [&'static str] = &[];
    const WHOLE: bool = true;
    const LINE: Option<Line<Self>> = Some(Line::new("<ENTRY>", |row: &Self| row.line.clone()));
}

/// A [`Whole`] row whose `code`, when it has one, reports a problem, so a
/// listing of them exits 1. It is `check`'s row, and its columns say
/// where an entry is, what it is, and why and how to fix it.
#[derive(Serialize, JsonSchema)]
#[serde(transparent)]
pub(crate) struct Flagged(pub(crate) Whole);

impl Row for Flagged {
    const COLUMNS: &'static [&'static str] = &["logical", "kind", "code", "hint"];
    const WHOLE: bool = true;
    const LINE: Option<Line<Self>> = Some(Line::new("<ENTRY>", |row: &Self| row.0.line.clone()));
    const PROBLEM: Option<Problem<Self>> = Some(Problem::field("code"));
}

/// One line of a note on stderr beside a result.
pub(crate) enum Note {
    /// Says only what the JSON document holds, so it prints only as text.
    Text(String),
    /// Says what the document does not hold, such as that the index was in
    /// memory, so it prints in either format.
    Always(String),
}

impl Note {
    /// A [`Note::Always`] that reads `warning: ` and `text`, escaped by
    /// [`warning_line`].
    pub(crate) fn warning(text: &str) -> Self {
        Self::Always(warning_line(text))
    }
}

/// `warning: ` and `text` as one line, with each character that could
/// break the line, move the cursor or hide what it says written as its
/// escape, such as `\n` for a line feed, as a refusal prints them. A
/// warning's text can quote a key from a record someone else wrote, so
/// it cannot add lines that read as Board's own `help:` or `code:` lines,
/// or clear the warning off a terminal.
pub(crate) fn warning_line(text: &str) -> String {
    format!("warning: {}", board_model::escaped(text))
}

/// A result that carries crumbkit's note.
pub(crate) trait Noted: Rows {
    fn noted(self, lines: Lines) -> Self;
}

impl<R: Row> Noted for Listing<R, Said> {
    fn noted(self, lines: Lines) -> Self {
        self.note(lines)
    }
}

impl Noted for Prose<Said, Refused> {
    fn noted(self, lines: Lines) -> Self {
        self.note(lines)
    }
}

impl<R: Row> Noted for Batch<R, Refused> {
    fn noted(self, lines: Lines) -> Self {
        self.note(lines)
    }
}

/// One run's printer: crumbkit's view of the command line it parsed. It
/// prints one result, so printing takes it by value.
pub(crate) struct Printer {
    pub(crate) view: crumbkit::Run,
}

impl Printer {
    /// A printer for `words`, the command line after `board`, that prints
    /// JSON when `json` is set and has `budget` bytes.
    #[cfg(test)]
    pub(crate) fn of(json: bool, budget: usize, words: &[&str]) -> Self {
        use clap::CommandFactory as _;
        let args = std::iter::once("board").chain(words.iter().copied());
        let view = crumbkit::Run::new_to(
            &mut Sink::new(std::io::sink(), std::io::sink()),
            crumbkit::ViewFlags::new().json(json),
            crumbkit::DryRun::default(),
            crate::run::Cli::command(),
            &tool(budget),
            args,
        )
        .expect("crumbkit refuses only --full without --json or --fields with --long or --full, and these flags set neither");
        Self { view }
    }

    /// A printer for a refusal Board prints in place of a run's own output,
    /// as JSON when `json` is set.
    pub(crate) fn bare(json: bool) -> Option<Self> {
        use clap::CommandFactory as _;
        let view = crumbkit::Run::new_to(
            &mut Sink::new(std::io::sink(), std::io::sink()),
            crumbkit::ViewFlags::new().json(json),
            crumbkit::DryRun::default(),
            crate::run::Cli::command(),
            &TOOL,
            [board_model::BINARY_NAME],
        );
        Some(Self { view: view.ok()? })
    }

    pub(crate) const fn json(&self) -> bool {
        self.view.is_json()
    }

    /// `result` printed as `document`. A refusal's lines of a batch and a
    /// plugin's stderr, which crumbkit's text does not print, follow it.
    pub(crate) fn print<T: Rows>(
        self,
        document: Document<T>,
        result: Result<T, Refusal>,
    ) -> Output {
        self.finish(document, result.map_err(Refused::new))
    }

    /// `value` printed as `document`, with `notes`, in order, as crumbkit's
    /// note on stderr in text.
    ///
    /// Glue: crumbkit's JSON document has no place for a note, so with
    /// `--json` Board prints each [`Note::Always`] on stderr itself.
    pub(crate) fn noted<T: Noted>(
        self,
        document: Document<T>,
        value: T,
        notes: Vec<Note>,
    ) -> Output {
        if self.json() {
            let mut output = self.print(document, Ok(value));
            for note in notes {
                if let Note::Always(line) = note {
                    output.stderr.extend(format!("{line}\n").into_bytes());
                }
            }
            return output;
        }
        let lines: Vec<String> = (notes.into_iter())
            .map(|(Note::Text(line) | Note::Always(line))| line)
            .collect();
        let value = if lines.is_empty() {
            value
        } else {
            value.noted(Lines::new(lines))
        };
        self.print(document, Ok(value))
    }

    fn finish<T: Rows>(self, document: Document<T>, mut result: Result<T, Refused>) -> Output {
        let error = match &result {
            Ok(value) => first_code(value),
            Err(refused) => Some(refused.0.code.as_str().to_owned()),
        };
        let mut lines = Vec::new();
        let after = match &mut result {
            Err(refused) if !self.json() => {
                // Text prints a refusal of several lines as its first line,
                // which crumbkit escapes as it escapes any message, then
                // each line after it before the help.
                if let Some(text) = refused.0.lines.take() {
                    refused.0.message = text.first;
                    lines = text.rest;
                }
                text_only(&refused.0)
            }
            _ => Vec::new(),
        };
        let mut output = self.emit(document, result, error, after);
        if !lines.is_empty() {
            output.stderr = with_lines(&output.stderr, &lines);
        }
        output
    }

    /// `result` of one of crumbkit's own commands, such as `commands list`,
    /// printed as `document`.
    pub(crate) fn kit<T: Rows>(
        self,
        document: Document<T>,
        result: Result<T, crumbkit::Error>,
    ) -> Output {
        let error = match &result {
            Ok(value) => first_code(value),
            Err(error) => Some(Spelling::COLONS.spell(error.failure().code())),
        };
        self.emit(document, result, error, Vec::new())
    }

    /// `result` printed as `document` with `after` on stderr, and `error`
    /// as the code the run failed with.
    fn emit<T: Rows, E: crumbkit::AsFailure>(
        self,
        document: Document<T>,
        result: Result<T, E>,
        error: Option<String>,
        after: Vec<u8>,
    ) -> Output {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = crumbkit::finish_to(
            &mut Sink::new(&mut stdout, &mut stderr),
            self.view,
            document,
            result,
        );
        stderr.extend(after);
        Output {
            stdout,
            stderr,
            code,
            error,
        }
    }
}

/// `stderr`, crumbkit's text of a refusal, with each of `lines` on a line
/// of its own after its `error:` line, two spaces in, each escaped as
/// [`board_model::escaped`] escapes a path, so no line holds a line break,
/// a terminal control sequence or a format character.
fn with_lines(stderr: &[u8], lines: &[String]) -> Vec<u8> {
    let text = String::from_utf8_lossy(stderr);
    // The `error:` line starts the text or follows a line break; a warning
    // before it is one line.
    let start = if text.starts_with("error:") {
        Some(0)
    } else {
        text.find("\nerror:").map(|at| at + 1)
    };
    let end = start
        .and_then(|at| text[at..].find('\n').map(|end| at + end + 1))
        .unwrap_or(text.len());
    let mut out = text[..end].to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    for line in lines {
        let _ = writeln!(out, "  {}", board_model::escaped(line));
    }
    out.push_str(&text[end..]);
    out.into_bytes()
}

/// What a refusal's text adds after crumbkit's: each refused line of a
/// batch, then the end of a plugin's stderr.
fn text_only(refusal: &Refusal) -> Vec<u8> {
    let mut text = String::new();
    // Board's own batch refusals list lines, and so does a plugin's
    // `<plugin>::board::refused`, which copies Board's fields and names
    // Board's code in `code`. Any other plugin's `refusals` field is its own.
    let board_wrapped = |code: &board_model::PluginCode| {
        code.as_str().ends_with("::board::refused")
            && (refusal.fields.get("code").and_then(Value::as_str))
                .and_then(board_model::Code::parse)
                .is_some()
    };
    let lines = match (&refusal.code, refusal.fields.get("refusals")) {
        (RefusalCode::Board(_), Some(Value::Array(lines))) => lines.as_slice(),
        (RefusalCode::Plugin(code), Some(Value::Array(lines))) if board_wrapped(code) => {
            lines.as_slice()
        }
        _ => &[],
    };
    for line in lines {
        let _ = writeln!(
            text,
            "  line {}: {}: {}",
            line["line"],
            line["code"].as_str().unwrap_or_default(),
            line["message"].as_str().unwrap_or_default(),
        );
    }
    let mut bytes = text.into_bytes();
    if let Some(stderr) = refusal
        .stderr
        .as_deref()
        .filter(|stderr| !stderr.is_empty())
    {
        bytes.extend_from_slice(stderr);
        if !stderr.ends_with(b"\n") {
            bytes.push(b'\n');
        }
    }
    bytes
}

/// The code of the first failure `value` holds.
fn first_code<T: Rows>(value: &T) -> Option<String> {
    let failures = value.failures()?;
    let first = failures.first()?;
    Some(Spelling::COLONS.spell(first.code()))
}

#[cfg(test)]
mod tests;
