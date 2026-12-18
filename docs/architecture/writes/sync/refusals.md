# Refusals before a sync changes the working tree

Integrate checks these three things, in this order, after the fetch and
before it takes the board lock or writes any working-tree file, index entry
or HEAD. The fetch has already written objects and `FETCH_HEAD` and moved
the remote-tracking ref. Each refusal leaves the working tree, index and
HEAD as they were and puts the remote-tracking ref back to the commit it
held before the fetch, when it held one. The fetched objects stay in the
object store.

| Code | When | Way out |
| --- | --- | --- |
| `board::sync::merging` | git reports a merge, rebase, cherry-pick or revert in progress (the same state a put refuses on; git's state misses a `sequencer/` directory left alone and shows a bisect ahead of a revert) | finish or abort the git operation (`git merge`, `git rebase`, `git cherry-pick` or `git revert`, with `--continue` or `--abort`) |
| `board::sync::shallow` | the clone has a `shallow` file, or git's `extensions.partialclone` or `remote.<name>.promisor` is set | `git fetch --unshallow`, or clone again in full |
| `board::sync::rewound` | the fetched commit does not contain the remote-tracking commit read just before the fetch, as after a force push or a branch reset | inspect the remote, then `board sync --accept-rewrite` only if this clone's commits should be pushed again |

Because the ref goes back, every later run refuses a rewritten remote too
until a person passes `--accept-rewrite`, which skips the rewound check and no
other. A clone with no tracking ref has nothing to compare and is not
refused; a tracking ref that exists but cannot be read is an error. A
previous commit the object store no longer holds counts as rewound. When the
ref cannot be put back (that commit is missing, or the ref changed during the
sync), the refusal text says so, and a plain rerun then compares the remote
with the fetched commit and will not refuse. The previous commit is read
again before each round of a sync, so a round that follows a rejected push
compares with the commit the earlier round fetched.

`--accept-rewrite` merges the rewritten branch with this clone's history,
so the clone's commits, including any the rewrite removed, are pushed again.
A rewrite made on purpose, such as removing a leaked secret, needs a fresh
clone instead, and `--accept-rewrite` must not be used on the old one. Keep
the old clone, and before fetching in it run `git log <remote>/<branch>..HEAD`
there to check that it shows no commit you still need, since the fresh clone
does not hold its unpushed commits. After a fetch the same command also lists
the commits the rewrite dropped.

A tasks writer, such as `tasks.add`, syncs nothing, so no refusal of a sync
stops it. A put refuses during a git operation too, so during `merging` a task
write fails with `tasks::board::refused`, whose `code` field is
`board::put::locked`, and nothing is written. Finish or abort the operation,
then write again. When the sync of a clone is refused, `tasks.sync` goes on to
the next clone and is then refused with `tasks::sync::failed`, which lists the
clone's mount with the code, such as `board::sync::merging`.

A call that only reads, such as `tasks.available`, reads the clone at the
commit the mount pins, whatever state the clone is in.

`board::sync::edited` fires when a path the remote changed holds a person's
edit, in the file on disk or in git's index. The index counts when its entry
there is conflicted or holds a blob that is none of the old one, the new one
or one a recorded checkout wrote, as after `git add` followed by putting the
file back. The sync refuses before it writes, so HEAD, the index and the file
stay as they were. Commit the change, or discard it with
`git restore --staged --worktree -- <file>`, which resets the index and the
file to HEAD, and removes both when HEAD has no file at the path, then sync
again. A change staged at a path the remote did not change never
refuses, and a staged removal is not compared. `tasks.sync` runs this plain
sync, so it refuses at such a path too.

`board::sync::edited` does not fire for a file that a killed sync wrote: the
checkout record lets the next sync tell it from a person's edit
([checkout.md](checkout.md)).

A [guarded sync](guarded.md) refuses more before it fetches and before HEAD
moves, and asks before each push.

## First push

When the fetch fails, Board asks the remote whether it has the branch with
`git ls-remote --exit-code`, run as the fetch is: no prompts, its own process
group, the same deadline. Exit status 2 means the remote has none. Any other
answer keeps the fetch's `board::sync::failed`.

A remote without the branch, which this clone never fetched, gets it from
HEAD: the sync pushes HEAD with the same `git push --atomic`, never forced,
then fetches it, so the report says `pushed` after one attempt. When another
clone creates the branch first, the push is rejected and the next round
merges that clone's first commit from an empty base. Otherwise the sync
refuses with `board::sync::no_branch` and writes nothing:

| When | Way out |
| --- | --- |
| `--no-push` | `board sync` |
| HEAD has no commit | make one, such as with `board plugin enable tasks` |
| this clone has a remote-tracking ref for the branch, so it was deleted on the remote | check the remote; push by hand with `git push <remote> HEAD:<branch>` only if the branch should come back |

The remote branch, as one clone sees it:

| State | Event | Next state |
| --- | --- | --- |
| absent, never fetched | a sync that may push, HEAD has a commit | present at HEAD |
| absent, never fetched | `--no-push`, or HEAD has no commit | unchanged, refused |
| absent, never fetched | another clone pushes first | present; the next round merges it |
| absent, fetched before | any sync | unchanged, refused |
| present | any sync | as above |

Board creates a branch only when the clone has no remote-tracking ref for it,
so it never brings back a deleted branch. A sync killed during the first push
leaves the branch absent or at HEAD, since the push is atomic; the next sync
fetches it or pushes again. One killed after the push leaves the
remote-tracking ref behind until the next fetch.
