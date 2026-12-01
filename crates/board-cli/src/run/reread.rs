//! What Board does with a command line before it runs it: reading a
//! refused one again, and asking the owner to admit what a command writes.

use std::ffi::OsString;
use std::io::Read;

use board_model::Refusal;
use board_ops::{Board, Bulk};

use super::mount::MountCommand;
use super::putting::{Checking, credentials, mending};
use super::{Command, Putting, run, run_typed};
use crate::config::Context;
use crate::effects;
use crate::render::{self, Printer};
use crate::report::Output;
use crate::timing::Ran;

/// The output of a refused command line that Board reads again: one that
/// gives too many paths, starts with an alias, guesses a word or a flag's
/// spelling, or makes a known mistake.
pub(super) fn reread(
    arguments: &[OsString],
    context: &Context,
    stdin: &mut dyn Read,
    ran: &mut Ran,
    refused: &crumbkit::Refused,
) -> Option<Output> {
    if let Some(output) = render::too_many_paths(refused) {
        return Some(output);
    }
    let Some(resolved) = crate::alias::after(arguments, context, refused) else {
        let plugins = context.plugins.as_deref();
        if let Some(meant) = crate::guessed::meant(arguments, refused, context.built_in, plugins) {
            let output = run(meant.line, context, stdin, ran);
            return Some(match meant.note {
                Some(note) => crate::guessed::noted(output, &note),
                None => output,
            });
        }
        return crate::mistaken::hinted(arguments, refused);
    };
    Some(match resolved {
        Ok(called) => {
            let typed = crate::alias::first_word(arguments)
                .and_then(|(at, _)| arguments.get(at)?.to_str().map(str::to_owned));
            run_typed(called, typed.as_deref(), context, stdin, ran)
        }
        Err(refusal) => {
            let printer = Printer {
                view: refused.run().clone(),
            };
            render::refused(printer, *refusal)
        }
    })
}

/// Lets `board` ask the owner to admit what `command` writes, marks a
/// `put --bulk` as a bulk commit, refusing a reason a trailer cannot hold,
/// and makes a put without `--strict` fill and drop fields.
/// Only a plugin's decide writes in the personal board.
pub(super) fn ask(
    board: &mut Board,
    context: &Context,
    command: &Command,
) -> Result<(), Box<Refusal>> {
    let allowed = match command {
        Command::Put(putting) => putting.allow_credential.as_slice(),
        _ => &[],
    };
    if let Some(credentials) = credentials(context, allowed) {
        board.scan_with(credentials);
    }
    if let Command::Put(Putting {
        bulk: Some(reason), ..
    }) = command
    {
        board.mark_bulk(Bulk::new(reason).map_err(|error| Box::new(error.refusal()))?);
    }
    if let Command::Put(Putting {
        checking: Checking { strict: false },
        ..
    }) = command
    {
        board.mend(mending(context));
    }
    let personal = match command {
        Command::Put(_) => !allowed.is_empty(),
        Command::Rm(_) | Command::Mount(MountCommand::Add { .. }) | Command::Repo(_) => false,
        Command::Decide(_) => context.environment.plugin.is_some(),
        _ => return Ok(()),
    };
    let asker = effects::asker(context, personal)?;
    if let Some(plugin) = asker.plugin.clone().filter(|_| !allowed.is_empty()) {
        let error = board_ops::EffectError::FromPlugin {
            plugin,
            path: None,
            what: "store a credential with --allow-credential".to_owned(),
        };
        return Err(Box::new(error.refusal()));
    }
    board.ask_as(asker);
    Ok(())
}
