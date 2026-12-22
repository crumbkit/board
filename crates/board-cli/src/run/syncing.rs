//! `board sync`: its arguments and the sync they ask for
//! (docs/architecture/writes.md, Sync).

use board_ops::{BeforePush, Board, Guard, SyncMode};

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
    /// Skip the fetch when the clone was fetched less than this many seconds ago and nothing is left to do.
    ///
    /// Nothing is left to do when that fetch named the remote-tracking commit and HEAD is it, or without push holds it. The report then has attempts 0.
    ///
    /// `board tasks sync` passes it; `board sync -h` leaves it out.
    #[arg(
        long,
        value_name = "seconds",
        hide_short_help = true,
        conflicts_with_all = ["guarded", "accept_rewrite"]
    )]
    unless_fetched_within: Option<u64>,
}

/// Syncs the board as `asked`.
pub(super) fn run(board: &Board, printer: Printer, asked: &Syncing) -> Output {
    let deadline = board_tree::GIT_DEADLINE;
    let push = !asked.no_push;
    // The guard's checks are the refusals; its push runs as a plain sync's
    // does.
    let mut push_each = |_: &board_ops::Pushing| BeforePush::Push;
    let mut guard;
    let mode = match &asked.branch {
        Some(branch) if asked.guarded => {
            guard = Guard {
                branch: branch.clone(),
                before_push: &mut push_each,
            };
            SyncMode::Guarded(&mut guard)
        }
        _ if asked.accept_rewrite => SyncMode::AcceptRewrite,
        _ => SyncMode::Plain,
    };
    let synced = match asked.unless_fetched_within {
        Some(seconds) => {
            let within = std::time::Duration::from_secs(seconds);
            board.sync_unless_fetched(push, within, deadline, std::time::Duration::ZERO)
        }
        None => board.sync_in(mode, push, deadline),
    };
    match synced {
        Ok(report) => render::sync(printer, &report),
        Err(error) => render::refused(printer, error.refusal()),
    }
}
