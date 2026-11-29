//! `board about`: what is open on one subject (docs/commands/about.md).

use std::fmt::Write as _;

use board_ops::{ABOUT_ROWS, AboutReport, Board, Resolved, Section, SectionRows};
use crumbkit::Document;
use serde_json::{Value, json};

use crate::config::Context;
use crate::render::{self, Answer, Printer};
use crate::report::Output;

/// How many rows each section of `about` prints.
pub(crate) type AboutPage = crumbkit::Page<ABOUT_ROWS, 1000>;

/// The most characters of a title a line of text shows.
const TITLE_CHARS: usize = 120;

/// `about`'s arguments.
#[derive(Debug, clap::Args)]
pub(crate) struct Abouting {
    /// The subject: a path such as /projects/board, a mount name such as board, a pull request as owner/repo#12, a topic's title or alias, or words.
    #[arg(required = true, value_name = "SUBJECT", num_args = 1..)]
    pub(crate) subject: Vec<String>,
    #[command(flatten)]
    pub(crate) page: AboutPage,
}

/// `board about -h`'s notes and examples.
pub(crate) const ABOUT_HELP: &str = "\
It prints six sections: the open changes with the command for each one's
next step, the questions that wait for an answer, the newest decisions, the
open tasks, and the handoff and research files. Each section prints five rows
unless --limit or --all says otherwise, then how many more there are and the
command that prints them. A mount name is read as the mount, even when it is
also a word. A path or pull request the board does not hold prints the
nearest paths it does.

Examples:
  board about board
  board about /projects/board
  board about crumbkit/board#12
  board about friction --all";

/// `about`'s document.
pub(crate) const ABOUT: Document<Answer> = Document::new(
    "board",
    "about-report",
    1,
    "What a subject resolved to, and its open changes, waiting questions, newest decisions, open tasks, handoffs and research.",
);

/// `about` as `asked` on `board`, through the index kept under the
/// context's cache.
pub(crate) fn about(
    board: &Board,
    context: &Context,
    printer: Printer,
    asked: &Abouting,
) -> Output {
    let subject = asked.subject.join(" ");
    let limit = asked.page.limit();
    match board.about(&subject, limit, context.cache.as_deref()) {
        Ok(report) => printed(printer, &subject, &report),
        Err(error) => render::refused(printer, unanswered(error.refusal())),
    }
}

/// What to try when one of `about`'s own statements runs past the index's
/// limit. `about` takes no filters and the agent wrote no SQL, so there is
/// nothing to narrow.
pub(crate) const ABOUT_TIMEOUT_HINT: &str = "Board ran this query for `about` itself, so there is \
    no filter or SQL to change; run the command again, and if the same section fails again, \
    report the command and this message to Board's developers";

/// `refusal` with `about`'s hint in place of `board query`'s when a
/// statement ran longer than the index allows.
pub(crate) fn unanswered(refusal: board_model::Refusal) -> board_model::Refusal {
    if refusal.code == board_model::RefusalCode::Board(board_model::Code::QueryTimeout) {
        refusal.with_hint(ABOUT_TIMEOUT_HINT)
    } else {
        refusal
    }
}

/// `text` quoted for a shell when it holds anything but plain characters.
fn quoted(text: &str) -> String {
    let plain = (text.chars())
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.' | '#'));
    if plain && !text.is_empty() {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// `paths` joined as `a, b and c`.
fn listed(paths: &[String]) -> String {
    match paths {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The first line: what the subject resolved to.
fn heading(subject: &str, report: &AboutReport) -> String {
    let said = match &report.resolved {
        Resolved::Path(path) => format!("the path {path}"),
        Resolved::Mount {
            mount,
            project,
            topics,
        } => {
            let mut said = format!("the mount {mount} and the project {project}");
            if !topics.is_empty() {
                let _ = write!(said, ", with the topics {}", listed(topics));
            }
            if report.also_words {
                let _ = write!(said, "; {subject} is also a word, read here as the mount");
            }
            said
        }
        Resolved::Pull { pull, changes } => {
            format!("the pull request {pull}, which {} names", listed(changes))
        }
        Resolved::Topic { path, title, .. } => format!("the topic {path}, {title}"),
        Resolved::Words(words) => format!("the words {}", listed(words)),
        Resolved::Nothing { tried, .. } if tried.is_empty() => "nothing".to_owned(),
        Resolved::Nothing { tried, .. } => format!("nothing; the board holds no {tried}"),
    };
    format!("{subject}: {said}")
}

/// The JSON of what the subject resolved to.
fn resolved(report: &AboutReport) -> Value {
    match &report.resolved {
        Resolved::Path(path) => json!({"kind": "path", "path": path}),
        Resolved::Mount {
            mount,
            project,
            topics,
        } => json!({"kind": "mount", "mount": mount, "project": project, "topics": topics}),
        Resolved::Pull { pull, changes } => {
            json!({"kind": "pull", "pull": pull, "changes": changes})
        }
        Resolved::Topic {
            path,
            title,
            aliases,
        } => json!({"kind": "topic", "path": path, "title": title, "aliases": aliases}),
        Resolved::Words(words) => json!({"kind": "words", "words": words}),
        Resolved::Nothing { tried, nearest } => {
            json!({"kind": "nothing", "tried": tried, "nearest": nearest})
        }
    }
}

/// A section's heading as text.
const fn title(section: Section) -> &'static str {
    match section {
        Section::Changes => "Open changes",
        Section::Questions => "Waiting questions",
        Section::Decisions => "Newest decisions",
        Section::Tasks => "Open tasks",
        Section::Handoffs => "Handoffs",
        Section::Research => "Research",
    }
}

/// `text` on one line, cut to [`TITLE_CHARS`] characters.
fn one_line(text: &str) -> String {
    let line: String = (text.chars())
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if line.chars().count() > TITLE_CHARS {
        let cut: String = line.chars().take(TITLE_CHARS - 1).collect();
        format!("{cut}…")
    } else {
        line
    }
}

/// The report as JSON and as text: the heading, then each section with its
/// rows, how many more there are and the command that prints them.
fn printed(printer: Printer, subject: &str, report: &AboutReport) -> Output {
    let mut text = heading(subject, report);
    text.push('\n');
    if let Resolved::Nothing { nearest, .. } = &report.resolved
        && !nearest.is_empty()
    {
        let _ = writeln!(text, "nearest: {}", listed(nearest));
    }
    let more = format!("board about {} --all", quoted(subject));
    let mut sections = Vec::new();
    let mut failed = Vec::new();
    for (section, found) in &report.sections {
        let name = section.name();
        match found {
            Ok(SectionRows { rows, total }) => {
                let _ = writeln!(text, "{}: {total}", title(*section));
                let mut listed = Vec::new();
                for row in rows {
                    let mut line = format!("  {}", row.path);
                    if let Some(detail) = &row.detail {
                        let _ = write!(line, "  {}", one_line(detail));
                    }
                    if let Some(title) = &row.title {
                        let _ = write!(line, "  {}", one_line(title));
                    }
                    let _ = writeln!(text, "{line}");
                    let mut value =
                        json!({"path": row.path, "title": row.title, "detail": row.detail});
                    if *section == Section::Changes {
                        let next = format!("board changes next --path {}", row.path);
                        let _ = writeln!(text, "    next: {next}");
                        value["next"] = json!(next);
                    }
                    listed.push(value);
                }
                let left = total.saturating_sub(rows.len());
                if left > 0 {
                    let _ = writeln!(text, "  {left} more: {more}");
                }
                sections.push(json!({
                    "name": name,
                    "total": total,
                    "rows": listed,
                    "more": (left > 0).then_some(&more),
                }));
            }
            Err(error) => {
                let refusal = unanswered(error.refusal());
                let code = refusal.code.as_str().to_owned();
                let _ = writeln!(
                    text,
                    "{}: failed: {} ({code})",
                    title(*section),
                    refusal.message
                );
                failed.push(name);
                sections.push(json!({
                    "name": name,
                    "error": {"code": code, "message": refusal.message, "hint": refusal.hint},
                }));
            }
        }
    }
    let value = json!({
        "subject": subject,
        "resolved": resolved(report),
        "also_words": report.also_words,
        "sections": sections,
    });
    let mut output = printer.print(ABOUT, Ok(render::said(value, text)));
    for name in failed {
        let line = format!("warning: the {name} section failed, and the others printed\n");
        output.stderr.extend(line.into_bytes());
    }
    if let Some(memory) = report.memory {
        let note = render::memory_note(memory);
        output.stderr.extend(format!("{note}\n").into_bytes());
    }
    output
}
