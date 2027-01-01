//! Hints for `board sync` refusals.

use crate::Code;

/// The generic hint for `board::sync::*` codes.
pub(super) const fn generic(code: Code) -> Option<&'static str> {
    Some(match code {
        Code::SyncNoRemote => {
            "clone the board from its remote, or set the branch's upstream with `git push -u <remote> <branch>`, then sync again"
        }
        Code::SyncFailed => {
            "git's stderr follows this error; `git remote -v` shows the remote. Board lets neither git nor ssh ask for a passphrase, host key or password, so load the key into ssh-agent with `ssh-add`, or run `git fetch` by hand once to answer, then sync again"
        }
        Code::SyncEdited => {
            "the file was edited after its last commit and the remote changed it too; commit the edit with git or discard it with `git restore --staged --worktree -- <file>`, then sync again"
        }
        Code::SyncKept => {
            "the file was edited here during the sync, so it holds that edit without the remote's change. If `git status` shows it modified, `git diff -- <file>` shows the edit against HEAD, undoing the remote's change, so merge that change into it before you commit, or discard the edit with `git checkout -- <file>`. If it shows it untracked, the remote removed it: delete the file, or `git add` it to keep it"
        }
        Code::SyncBusy => {
            "another `board sync` of this clone is running, so this one stopped at once; wait for it and run this again. The lock is released when its sync ends, even one that is killed, so a leftover lock file does not block it"
        }
        Code::SyncGaveUp => {
            "the remote refused every push; `board sync --no-push` brings this board up to date without pushing, and the commits stay for the next sync"
        }
        Code::SyncTimeout => {
            "git did not finish within its deadline, 60 seconds for `board sync`, for example because the remote hangs, so Board stopped it; the commits here stay for the next sync. `git fetch` run by hand shows where the remote stalls"
        }
        Code::SyncRewound => {
            "the remote branch no longer contains the commit this clone fetched last time, so someone rewrote it (a force push, or a branch reset) and merging it could bring back commits the remote dropped. The working tree, index and HEAD are unchanged. Check the remote branch named in the message with `git log <remote>/<branch>`; accepting the rewrite merges the rewritten branch with this clone's history and pushes this clone's commits again, including any the rewrite removed, so a rewrite made on purpose, such as removing a secret, needs a fresh clone instead: clone the board again, and keep the old clone. Before fetching in it, run `git log <remote>/<branch>..HEAD` there and check that it shows no commit you still need; after a fetch the same command also lists the commits the rewrite dropped. When the rewrite is expected and this clone's commits should be pushed again, run `board sync --accept-rewrite` once"
        }
        Code::SyncShallow => {
            "this clone is shallow or partial, so Board cannot find the common history a merge needs. The working tree, index and HEAD are unchanged. Run `git fetch --unshallow` (for a partial clone, after `git fetch` has fetched everything, also run `git config --unset remote.<name>.promisor` and `git config --unset extensions.partialclone`), or clone the board again in full; `--accept-rewrite` does not clear this"
        }
        Code::SyncMerging => {
            "a git merge, rebase, cherry-pick or revert is in progress in this clone, so a sync would move HEAD and the index under it, and a write fails for the same reason: a note write fails with `notes::board::refused` whose code field is this code, and a task write goes on to the put, which refuses, so it fails with `tasks::board::refused` whose code field is `board::put::locked`. The working tree, index and HEAD are unchanged. Finish the operation with `git merge --continue`, `git rebase --continue`, `git cherry-pick --continue` or `git revert --continue`, or stop it with `git merge --abort`, `git rebase --abort`, `git cherry-pick --abort` or `git revert --abort`, then sync or write again; `--accept-rewrite` does not clear this"
        }
        Code::SyncNoBranch => {
            "the remote has no branch for HEAD's branch to follow. The working tree, index, HEAD and remote-tracking ref are unchanged. A sync that may push creates the branch from this clone's first commit, so run `board sync` without `--no-push`. A clone with no commit has nothing to start the branch with: make one first, for example with `board plugin enable tasks`. When the message names a commit this clone fetched, the branch was deleted on the remote, and Board does not create it again: check the remote, and only if the branch should come back, push it by hand with `git push <remote> HEAD:<branch>`"
        }
        Code::SyncOtherBranch => {
            "an unattended sync syncs only the branch its board's record names, and HEAD is on another branch or none. Nothing was fetched and the working tree, index and HEAD are unchanged. Switch back with `git switch <branch>` when the work on this branch is done, and the next run syncs the board"
        }
        Code::SyncStaged => {
            "an unattended sync never commits, stashes or unstages your changes, and the index holds changes HEAD does not. Nothing was fetched and the working tree, index and HEAD are unchanged. Commit the staged files, or unstage them with `git restore --staged <path>`, and the next run syncs the board"
        }
        Code::SyncConflicted => {
            "the merge an unattended sync would make has a conflict, a mount pin neither side's commit descends from, or a record that fails a schema both sides changed, at the paths the message names. Nothing moved, no conflict record was written, and nothing was pushed. Merge by hand: run `board sync`, which keeps the remote's side and records each conflict, then check its records under conflicts/"
        }
        Code::SyncHeld => {
            "the check an unattended sync runs before each push held this push, so HEAD holds the merged commits, unpushed. The reason is the check's own, which its report names; fix what it names, and the next run checks and pushes again"
        }
        Code::SyncCredential => {
            "remove the credential from the outgoing commit history (for example by amending or rewriting the unpushed commits with git), then run `board sync` again; nothing was pushed"
        }
        Code::SyncUnscanned => {
            "when the message says gitleaks is missing, too old or did not run, install gitleaks 8.27.0 or later with Homebrew (`brew install gitleaks`), which puts it where Board looks; when it says Board could not make a scratch folder, make the folder it names writable or set XDG_CACHE_HOME to one that is; when it says gitleaks skipped the input or a file is over the scan limit, check the outgoing commits; when it says gitleaks ran past its deadline, run `board sync` again once the machine is less busy; nothing was pushed"
        }
        _ => return None,
    })
}
