//! `board get`, `board ls` and `board refs`: the reads that answer each path
//! they are given.

use std::path::Path;

use board_model::command::word;
use board_model::{Code, LogicalPath, Refusal};
use board_ops::{Absent, At, Board, GetReport, MAX_LIMIT, ReadError};

use super::{Given, Page};
use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;
use crate::values::pointer;

/// `refs`'s arguments.
#[derive(Debug, clap::Args)]
pub(super) struct Refs {
    /// Each entry's logical path, such as /projects/p, or p from /projects; several share one check of the board.
    #[arg(required = true, value_name = "PATH", num_args = 1..=MAX_LIMIT)]
    pub(super) paths: Vec<Given>,
    /// When nothing is at a path yet, report where a file there would be instead of refusing.
    #[arg(long)]
    missing: bool,
    /// A JSON pointer, such as /status, whose value in each reference's target to show; can be repeated.
    #[arg(long = "field", value_name = "POINTER", value_parser = pointer)]
    fields: Vec<String>,
    #[command(flatten)]
    page: Page,
}

/// `get` of `paths`, in the working tree or in the commit `at` names, with
/// each attachment's bytes when `fetch` is set, passing each refusal
/// through `behind`.
///
/// `get` of one path in the working tree that is a folder prints the
/// folder's `ls` listing, read through the index kept under `cache`, with a
/// note saying so.
pub(super) fn get(
    board: &Board,
    printer: Printer,
    cache: Option<&Path>,
    (paths, at): (&[LogicalPath], Option<At>),
    fetch: bool,
    behind: &dyn Fn(Refusal) -> Refusal,
) -> Output {
    let fetched = |answer: Result<GetReport, ReadError>| match answer {
        Ok(report) if fetch => board.fetched(report),
        answer => answer,
    };
    match at {
        None if paths.len() == 1 => {
            let answers: Result<Vec<_>, _> =
                (board.get_each(paths)).map(Iterator::collect::<Vec<_>>);
            if let (Ok([Err(ReadError::NotARecord { path })]), [asked]) =
                (answers.as_deref(), paths)
                && path == asked
            {
                return folder(board, printer, cache, asked, behind);
            }
            let answers = answers.map(|each| each.into_iter().map(fetched));
            render::get(printer, paths, answers, behind)
        }
        None => {
            let answers = (board.get_each(paths)).map(|each| each.map(fetched));
            render::get(printer, paths, answers, behind)
        }
        Some(at) => {
            let answers = (board.get_each_at(at, paths)).map(|each| each.map(fetched));
            render::get(printer, paths, answers, behind)
        }
    }
}

/// `get` of `path`, a folder: its `ls` listing, with a note before it on
/// stderr that says get listed it. When the folder holds more entries than
/// ls's first page, the note says how many it shows and that `board ls
/// <folder> --all` lists every one, because get takes no `--all`.
fn folder(
    board: &Board,
    printer: Printer,
    cache: Option<&Path>,
    path: &LogicalPath,
    behind: &dyn Fn(Refusal) -> Refusal,
) -> Output {
    let page = match <Paged as clap::Parser>::try_parse_from(["get"]) {
        Ok(paged) => paged.page,
        Err(error) => return render::refused(printer, super::plain(Code::CliUsage, &error)),
    };
    let report = match board.ls(path, cache) {
        Ok(report) => report,
        Err(error) => return render::refused(printer, behind(error.refusal("ls"))),
    };
    let total = report.listed.len();
    let cut = (page.limit().filter(|&shown| shown < total)).map_or_default(|shown| {
        let all = word(path.as_str()).map_or_else(
            || "`board ls --all` of the folder".to_owned(),
            |path| format!("`board ls {path} --all`"),
        );
        format!("; it shows {shown} of its {total} entries, and {all} lists every one")
    });
    let note = format!("note: {path} is a folder, so get lists it as ls does{cut}\n");
    let mut output = render::ls(printer, &report, &page);
    output.stderr.splice(0..0, note.into_bytes());
    output
}

/// The page `ls` prints when no flag sets one, for `get` of a folder.
#[derive(clap::Parser)]
struct Paged {
    #[command(flatten)]
    page: Page,
}

/// `ls` of each of `paths` in turn, through the index kept under `cache`:
/// in text, each listing under its own heading, and with `--json`, one
/// `board/ls-report/v2` document per line. `page` applies to each path. The
/// first path that cannot be listed is refused after the listings before
/// it, and its refusal's code is the run's.
pub(super) fn ls(
    board: &Board,
    printer: &Printer,
    cache: Option<&Path>,
    paths: &[LogicalPath],
    page: &Page,
    behind: &dyn Fn(Refusal) -> Refusal,
) -> Output {
    let mut whole = Output::default();
    for path in paths {
        let each = Printer {
            view: printer.view.clone(),
        };
        let output = match board.ls(path, cache) {
            Ok(report) => render::ls(each, &report, page),
            Err(error) => render::refused(each, behind(error.refusal("ls"))),
        };
        whole.stdout.extend(output.stdout);
        whole.stderr.extend(output.stderr);
        (whole.code, whole.error) = (output.code, output.error);
        if whole.code != 0 {
            break;
        }
    }
    whole
}

/// `refs` of `paths`, read from the paths asked, with `--missing` or without,
/// giving each reference that reaches a foreign ref its target's state.
pub(super) fn refs(
    printer: Printer,
    board: &Board,
    context: &Context,
    asked: &Refs,
    paths: &[LogicalPath],
    behind: &dyn Fn(Refusal) -> Refusal,
) -> Output {
    let absent = if asked.missing {
        Absent::Locate
    } else {
        Absent::Refuse
    };
    let limit = asked.page.limit();
    let cache = context.cache.as_deref();
    // A known boards file that does not read leaves refs to the boards
    // this board reaches; only a foreign ref's state depends on it.
    let known = context.known().unwrap_or_default();
    let mut foreign = board.foreign(Some(&known), cache);
    match board.refs(paths, absent, &asked.fields, limit, cache) {
        Err(error) => render::refused(printer, error.refusal()),
        Ok(answers) => {
            let marked = answers.map(|answer| {
                answer.map(|mut report| {
                    foreign.mark(&mut report.from);
                    report
                })
            });
            render::refs(printer, paths, marked, limit, behind)
        }
    }
}
