//! `board upgrade check` and `board upgrade apply`
//! (docs/architecture/released/upgrading.md).

use std::fmt::Write as _;
use std::time::{Duration, SystemTime};

use board_ops::{
    Applied, Applying, Board, MachineState, RELEASES_URL, Settings, Step, UpgradeCheck, Variables,
    machine_in, newest_release,
};
use clap::Subcommand;
use serde_json::{Value, json};

use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;

/// `board upgrade --help` after its options.
pub(super) const HELP: &str = "\
check says what this machine and this board need after a Board release.
apply takes the board-side steps and leaves this machine's note in /notes/.
Board never installs itself: run the install step check prints.

Examples:
  board upgrade check
  board upgrade apply";

/// How long `git ls-remote` may take to list Board's releases.
const ASK: Duration = Duration::from_secs(20);

#[derive(Debug, Subcommand)]
pub(crate) enum UpgradeCommand {
    /// Print what this machine's Board and this board's plugin schemas need.
    #[command(after_help = "\
Prints the running Board, the newest release, the board's min_board, each
enabled plugin whose stored schemas differ, the steps this session may
take, notices for the person, and the notes in /notes/ from the last 14
days. The newest release comes from `git ls-remote` on crumbkit/board,
cached for 24 hours in $XDG_CACHE_HOME/board/release.json; offline, a cache
under 7 days answers, else board::upgrade::release_unreachable. Check names
apply while min_board is below a release build's version, and
`board skills install` while a Board skill in ~/.claude/skills differs,
unless a folder that is not Board's blocks it, which a notice names. Below
min_board 0.1.10, a recent note naming a newer release makes the schemas it
planned to enable newer. Check writes nothing.

--json prints board/upgrade-check-report/v1.

Examples:
  board upgrade check
  board upgrade check --json")]
    Check,
    /// Take the board-side steps of a release and leave this machine's note.
    #[command(after_help = "\
Refuses before any write when this Board is below min_board. Otherwise it
enables each plugin whose schemas the board holds older, runs the release's
migrations, and raises min_board to this release unless one refused. It
writes /notes/<date>-board-<version>-on-<machine>.md unless this machine
has one for this release; below min_board 0.1.10 it writes it before the
first enable. A machine with no note for this release installs it before it
writes again. Apply stamps schemas only at min_board 0.1.10 or above. While
a note naming a newer release guards the board, apply leaves the plugins
it planned to enable, runs no migration and leaves min_board. It never
lowers min_board. A source build writes only its note.

--json prints board/upgrade-apply-report/v1.

Examples:
  board upgrade apply
  board upgrade apply --json")]
    Apply,
}

/// The variables a machine label is read from, and the one that finds
/// `scutil` and `hostname`.
const MACHINE_SOURCES: [&str; 3] = [board_ops::MACHINE_VARIABLE, "HOME", "PATH"];

/// What a machine label is read from: the run's variables, and the
/// programs it runs with them.
fn settings(context: &Context) -> Settings {
    let environment = &context.environment;
    Settings {
        now: SystemTime::now(),
        day_start: None,
        utc_offset: environment.utc_offset,
        caller: None,
        environment: Variables(
            (MACHINE_SOURCES.iter())
                .filter_map(|name| {
                    Some(((*name).to_owned(), environment.inherited.get(name)?.clone()))
                })
                .collect(),
        ),
        cache_home: context.cache.clone(),
    }
}

/// Today as a UTC day, whatever the machine's time zone, so a note's date
/// and the day of the newest-release check, which is also a UTC day,
/// compare the same on every machine.
fn today() -> jiff::civil::Date {
    jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::UTC)
        .date()
}

/// Runs `command` against `board`.
pub(super) fn run(
    board: &Board,
    context: &Context,
    printer: Printer,
    command: &UpgradeCommand,
) -> Output {
    let machine = machine_in(&settings(context));
    match command {
        UpgradeCommand::Check => {
            let ask = || board_tree::remote_tags(RELEASES_URL, ASK);
            let newest = newest_release(context.cache.as_deref(), jiff::Timestamp::now(), &ask);
            let plugins = context.plugins.as_deref();
            match board.upgrade_check(plugins, newest, machine, today()) {
                Ok(mut checked) => {
                    skills_step(context, &mut checked);
                    check(printer, &checked)
                }
                Err(error) => render::refused(printer, error.refusal()),
            }
        }
        UpgradeCommand::Apply => {
            let commands = crate::alias::commands();
            let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
            let plugins = super::plugins(context);
            // Apply reads the newest release from the cache that check keeps,
            // and asks no network.
            let cache_only = || Err::<Vec<String>, String>("apply reads only the cache".to_owned());
            let newest = newest_release(
                context.cache.as_deref(),
                jiff::Timestamp::now(),
                &cache_only,
            );
            let applying = Applying {
                plugins: &plugins,
                cache: context.cache.as_deref(),
                commands: &commands,
                machine,
                today: today(),
                rows: board_ops::RELEASE_ROWS,
                newest: newest.ok(),
            };
            match board.upgrade_apply(&applying) {
                Ok(applied) => apply(printer, &applied),
                Err(error) => render::refused(printer, error.refusal()),
            }
        }
    }
}

/// Names `board skills install` first among `checked`'s steps when the
/// machine runs the newest release and a Board skill in the default skills
/// directory differs from this binary's, as it does when an install step
/// stopped after the new binary was in place and before the skills were
/// written. A machine that is behind or too old already has the install
/// step, which ends with `board skills install`. When a folder that is not
/// Board's sits at a shipped skill's name, install refuses, and only the
/// person may move that folder, so check names no step and adds a notice
/// that says so in words.
fn skills_step(context: &Context, checked: &mut UpgradeCheck) {
    if checked.state != MachineState::Current {
        return;
    }
    let Some(home) = context.home.as_deref() else {
        return;
    };
    let dir = crate::skills::default_dir(home);
    let outdated = crate::skills::outdated(&dir);
    if outdated.board.is_empty() {
        return;
    }
    let differ = format!(
        "{} in {} differ from this Board's skills",
        outdated.board.join(", "),
        dir.display()
    );
    if outdated.not_board.is_empty() {
        let step = Step {
            command: "board skills install".to_owned(),
            why: format!("{differ}; install replaces them"),
        };
        checked.steps.insert(0, step);
        return;
    }
    checked.notices.push(format!(
        "{differ}, but the folders {} there are not Board's, so Board cannot install its skills. Only the person may move or rename those folders; once they are gone, the next check names the install step",
        outdated.not_board.join(", "),
    ));
}

/// `upgrade check`: the machine's and the board's state, each step, and
/// each recent note.
pub(crate) fn check(printer: Printer, checked: &UpgradeCheck) -> Output {
    let mut text = format!(
        "Board {} runs on {}",
        checked.running,
        checked.machine.as_deref().unwrap_or("an unnamed machine")
    );
    if checked.source {
        text.push_str(", a source build");
    }
    match &checked.newest {
        Ok(release) => {
            let _ = write!(
                text,
                "; the newest release is {} (checked {})",
                release.version, release.checked
            );
        }
        Err(refusal) => {
            let _ = write!(text, "; {}: {}", refusal.code.as_str(), refusal.message);
        }
    }
    let _ = writeln!(
        text,
        "\nmin_board: {}",
        checked.min_board.as_deref().unwrap_or("none")
    );
    let _ = writeln!(
        text,
        "machine: {}\nschemas: {}",
        checked.state.as_str(),
        checked.schemas.as_str()
    );
    if !checked.waiting.is_empty() {
        let _ = writeln!(
            text,
            "no note for Board {} from: {}",
            checked.running,
            checked.waiting.join(", ")
        );
    }
    for behind in &checked.plugins {
        for problem in &behind.schemas {
            let _ = writeln!(
                text,
                "plugin {}: {} {}",
                behind.plugin,
                problem.path,
                problem.code.as_str()
            );
        }
    }
    steps_text(&mut text, checked);
    let newest = checked.newest.as_ref().ok().map(|release| {
        json!({"version": release.version, "checked": release.checked, "cached": release.cached})
    });
    let unreachable = (checked.newest.as_ref().err())
        .map(|refusal| json!({"code": refusal.code.as_str(), "message": refusal.message}));
    let plugins: Vec<Value> = (checked.plugins.iter())
        .map(|behind| {
            let schemas: Vec<Value> = (behind.schemas.iter())
                .map(|problem| {
                    json!({"type": problem.record_type, "path": problem.path, "code": problem.code.as_str()})
                })
                .collect();
            json!({"plugin": behind.plugin, "schemas": schemas})
        })
        .collect();
    let steps: Vec<Value> = (checked.steps.iter())
        .map(|step| json!({"command": step.command, "why": step.why}))
        .collect();
    let notes: Vec<Value> = (checked.notes.iter())
        .map(|note| {
            json!({"path": note.path, "blob": note.blob.to_string(), "date": note.date, "text": note.text})
        })
        .collect();
    let value = json!({
        "running": checked.running,
        "source": checked.source,
        "newest": newest,
        "unreachable": unreachable,
        "min_board": checked.min_board,
        "machine": checked.machine,
        "state": checked.state.as_str(),
        "schemas": checked.schemas.as_str(),
        "waiting": checked.waiting,
        "plugins": plugins,
        "steps": steps,
        "notices": checked.notices,
        "notes": notes,
    });
    printer.print(render::UPGRADE_CHECK, Ok(render::said(value, text)))
}

/// Each step, each notice for the person and each note of `checked`, as
/// `upgrade check` prints them.
fn steps_text(text: &mut String, checked: &UpgradeCheck) {
    for step in &checked.steps {
        let _ = writeln!(text, "step: {}\n  {}", step.command, step.why);
    }
    for notice in &checked.notices {
        let _ = writeln!(text, "for the person: {notice}");
    }
    for note in &checked.notes {
        let _ = writeln!(text, "note {}:", note.path);
        for line in note.text.lines() {
            let _ = writeln!(text, "  {line}");
        }
    }
}

/// `upgrade apply`: what it raised, enabled, ran and wrote, with a warning
/// naming each machine it waits for.
pub(crate) fn apply(printer: Printer, applied: &Applied) -> Output {
    let mut text = String::new();
    if let Some(raised) = &applied.raised {
        let _ = writeln!(text, "raised min_board to {raised}");
    }
    for name in &applied.enabled {
        let _ = writeln!(text, "enabled {name}");
    }
    for target in &applied.migrated {
        let _ = writeln!(text, "ran {target}");
    }
    for refused in &applied.refused {
        let _ = writeln!(text, "refused {refused}");
    }
    match &applied.note {
        Some(note) => {
            let _ = writeln!(text, "wrote {note}");
        }
        None if text.is_empty() => text.push_str("nothing to apply\n"),
        None => {}
    }
    let value = json!({
        "machine": applied.machine,
        "raised": applied.raised,
        "enabled": applied.enabled,
        "migrated": applied.migrated,
        "refused": applied.refused,
        "note": applied.note,
        "waiting": applied.waiting,
    });
    let raised = applied.raised.as_deref();
    let waiting = (raised.filter(|_| !applied.waiting.is_empty())).map(|raised| {
        render::Note::Always(format!(
            "note: {} left no note for Board {raised}, so each installs it before it writes this board again; `board upgrade check` there prints the step",
            applied.waiting.join(", ")
        ))
    });
    let no_id = applied
        .no_board_id
        .then(|| render::Note::Always(NO_BOARD_ID.to_owned()));
    printer.noted(
        render::UPGRADE_APPLY,
        render::said(value, text),
        waiting.into_iter().chain(no_id).collect(),
    )
}

/// The note after a write that left a board with no id.
pub(crate) const NO_BOARD_ID: &str = "note: the system's random source could not be read, so this board holds no board id yet; run `board id show --apply` once it can be read";
