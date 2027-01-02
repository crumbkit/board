//! What Board does with a command line before it runs it: reading a
//! refused one again, and asking the owner to admit what a command writes.

use std::ffi::OsString;
use std::io::Read;

use board_model::Refusal;
use board_ops::Board;

use super::conflicts::ConflictsCommand;
use super::mount::MountCommand;
use super::putting::{Checking, credentials};
use super::{Command, Putting, Traced, run_traced};
use crate::config::Context;
use crate::render::{self, Printer};
use crate::report::Output;

/// The output of a refused command line that Board reads again: one that
/// gives too many paths, starts with an alias or starts with a guess at a
/// built-in command.
pub(super) fn reread(
    arguments: &[OsString],
    context: &Context,
    stdin: &mut dyn Read,
    refused: &crumbkit::Refused,
    traced: &mut Traced,
) -> Option<Output> {
    if let Some(output) = render::too_many_paths(refused) {
        return Some(output);
    }
    let Some(resolved) = crate::alias::after(arguments, context, refused) else {
        return render::guessed(refused);
    };
    Some(match resolved {
        Ok(called) => {
            // The usage log records the command `called` runs, marked as
            // reached through the short form.
            crumbkit::events::aliased();
            run_traced(called, context, stdin, traced)
        }
        Err(refusal) => {
            let printer = Printer {
                view: refused.run().clone(),
            };
            render::refused(printer, *refusal)
        }
    })
}

/// Tells `board` who writes what `command` writes, makes a put without
/// `--strict` drop the fields its schema does not name, and one with it
/// refuse what Board would write with a warning, and marks a `put --bulk`
/// as a bulk commit, warning of a reason a trailer cannot hold.
pub(super) fn ask(
    board: &mut Board,
    context: &Context,
    command: &Command,
) -> Result<(), Box<Refusal>> {
    if matches!(command, Command::Sync(_) | Command::Put(_))
        && let Some(credentials) = credentials(context)
    {
        board.scan_with(credentials);
    }
    if let Command::Put(Putting {
        checking: Checking { strict, .. },
        ..
    }) = command
    {
        if *strict {
            board.put_strictly();
        } else {
            board.drop_unnamed_fields();
        }
    }
    if let Command::Put(Putting {
        bulk: Some(reason), ..
    }) = command
    {
        (board.mark_bulk_reason(reason)).map_err(|error| Box::new(error.refusal()))?;
    }
    if let Command::Put(_)
    | Command::Rm(_)
    | Command::Conflicts(ConflictsCommand::Clear { .. })
    | Command::Mount(MountCommand::Add { .. })
    | Command::Repo(_) = command
    {
        board.ask_as(crate::asker::asker(context)?);
    }
    Ok(())
}
