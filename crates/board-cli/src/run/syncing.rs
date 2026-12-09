//! `board sync`: its arguments and the sync they ask for
//! (docs/architecture/writes.md, Sync).

use board_ops::{BeforePush, Board, Guard};

use crate::render::{self, Printer};
use crate::report::Output;

/// `sync`'s arguments.
#[derive(Debug, clap::Args)]
pub(crate) struct Syncing {
    /// Fetch and merge, and leave the push for later.
    #[arg(long)]
    no_push: bool,
    /// Merge a remote branch that was rewritten since the last fetch.
    ///
    /// Without it, a rewrite stops the sync. With it, the clone's commits, including any the rewrite removed, are pushed again, so a deliberate rewrite such as removing a secret needs a fresh clone instead.
    #[arg(long, conflicts_with = "guarded")]
    accept_rewrite: bool,
    /// Refuse what an unattended sync must not guess.
    ///
    /// It refuses HEAD on another branch than --branch, a staged change or a git operation in progress before the fetch, and a merge with a conflict, a failing record or a rewritten remote before HEAD moves.
    #[arg(long, requires = "branch")]
    guarded: bool,
    /// The branch HEAD must be on, with --guarded.
    #[arg(long, requires = "guarded", value_name = "name")]
    branch: Option<String>,
}

/// Syncs the board as `asked`.
pub(super) fn run(board: &Board, printer: Printer, asked: &Syncing) -> Output {
    let deadline = board_tree::GIT_DEADLINE;
    let push = !asked.no_push;
    let synced = match &asked.branch {
        Some(branch) if asked.guarded => {
            // The guard's checks are the refusals; its push runs as a plain
            // sync's does.
            let mut push_each = |_: &board_ops::Pushing| BeforePush::Push;
            let mut guard = Guard {
                branch: branch.clone(),
                before_push: &mut push_each,
            };
            board.sync_guarded(push, &mut guard, deadline)
        }
        _ => board.sync_accepting_rewrite(push, asked.accept_rewrite, deadline),
    };
    match synced {
        Ok(report) => render::sync(printer, &report),
        Err(error) => render::refused(printer, error.refusal()),
    }
}
