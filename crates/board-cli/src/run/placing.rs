//! `board where`: the folder a kind of record goes in, and the one command
//! that writes it in this board (docs/commands/where.md).

use std::fmt::Write as _;

use board_ops::{Board, Placed, WhereReport};
use crumbkit::Document;
use serde_json::json;

use crate::config::Context;
use crate::render::{self, Answer, Printer};
use crate::report::Output;

/// `where`'s arguments.
#[derive(Debug, clap::Args)]
pub(crate) struct Placing {
    /// The kind: a short type such as decision, question or task, a type such as plans/decision/v1, or another word such as handoff.
    #[arg(value_name = "KIND")]
    pub(crate) kind: String,
    /// The project that fills {project} in the folder, such as board.
    #[arg(long, value_name = "NAME")]
    pub(crate) project: Option<String>,
}

/// `board where -h`'s notes and examples.
pub(crate) const WHERE_HELP: &str = "\
The folder is the type's x-board-folder. --project fills {project}, or else
the checkout the run started in does when /projects/<its mount's name>
exists; otherwise the folder keeps {project} and the three nearest project
folders print. The command is the enabled plugin capability that declares it
writes the type, or else board put.

Examples:
  board where decision
  board where question --project board
  board where handoff";

/// `where`'s document.
pub(crate) const WHERE: Document<Answer> = Document::new(
    "board",
    "where-report",
    1,
    "The folder a kind of record goes in, and the one command that writes it in this board.",
);

/// `where` as `asked` on `board`.
pub(crate) fn place(board: &Board, context: &Context, printer: Printer, asked: &Placing) -> Output {
    let (plugins, cache) = (context.plugins.as_deref(), context.cache.as_deref());
    match board.place(&asked.kind, asked.project.as_deref(), plugins, cache) {
        Ok(report) => printed(printer, &report),
        Err(error) => render::refused(printer, error.refusal()),
    }
}

/// The report as JSON and as text: the type, its folder and the command.
fn printed(printer: Printer, report: &WhereReport) -> Output {
    let kind = &report.kind;
    let (value, text) = match &report.placed {
        Placed::Untyped {
            prefix,
            folder,
            unfilled,
            projects,
            find,
        } => {
            let said = match prefix {
                Some(prefix) => format!("this board holds no schema for {prefix}"),
                None => format!("Board has no type for {kind}"),
            };
            let mut text = format!("{kind}: {said}\n");
            if let Some(folder) = folder {
                let _ = writeln!(text, "folder: {folder}");
            }
            unfilled_line(&mut text, unfilled, projects);
            let _ = writeln!(text, "find: {find}");
            let value = json!({
                "kind": kind,
                "type": null,
                "prefix": prefix,
                "folder": folder,
                "unfilled": unfilled,
                "projects": projects,
                "find": find,
            });
            (value, text)
        }
        Placed::Typed {
            record_type,
            folder,
            unfilled,
            projects,
            writer,
            command,
        } => {
            let mut text = format!("{kind}: {record_type}\n");
            match folder {
                Some(folder) => {
                    let _ = writeln!(text, "folder: {folder}");
                }
                None => text.push_str("folder: none; the type declares none\n"),
            }
            unfilled_line(&mut text, unfilled, projects);
            let _ = writeln!(text, "write: {command}");
            let writer = writer
                .as_ref()
                .map(|(plugin, capability)| json!({"plugin": plugin, "capability": capability}));
            let value = json!({
                "kind": kind,
                "type": record_type.as_str(),
                "folder": folder,
                "unfilled": unfilled,
                "projects": projects,
                "writer": writer,
                "command": command,
            });
            (value, text)
        }
    };
    printer.print(WHERE, Ok(render::said(value, text)))
}

/// The line under a folder whose `{project}` is unfilled: pass --project,
/// and the nearest projects when there are any.
fn unfilled_line(text: &mut String, unfilled: &[String], projects: &[String]) {
    if !unfilled.iter().any(|name| name == "project") {
        return;
    }
    text.push_str("  pass --project to fill {project}");
    if !projects.is_empty() {
        let _ = write!(text, "; the nearest projects are {}", projects.join(", "));
    }
    text.push('\n');
}
