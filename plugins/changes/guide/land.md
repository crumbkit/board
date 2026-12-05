# Landing and ending a change

## Advancing and merging

Run `board -C <board> changes advance --path /changes/<name>` when every
check passes. Once `next` returns `stop` with `reached` true, `advance`
refuses. A change that records a pull request moves into `done` only once
GitHub reports it merged, so land it with `board github merge --change
/changes/<name>`. While the owner's signed-rounds file lists any board, the
merge also needs the `signed-approval` check: the owner's signed approval of
the current plan, through a round or `changes approve`, whatever the flow
declares. When the file lists some other board but not the change's board,
a round asks nothing for the change's records, so only `changes approve`
with the owner's Touch ID clears `owner-approval` and `signed-approval`;
the remedy then names only that. To send a change back to build for a fix round, such as
after a review asks for fixes, run `changes reopen` with the reason and
your name. To end a change, run `changes drop` with the reason.

## Syncing

`advance` first runs `changes sync` when the last sync was before today,
and lists what it ended in `synced`. When `open` or `next` reports
`sync.stale`, run `changes sync` (`--dry_run true` previews it). Sync ends
each change whose pull request closed, `done` when merged and `dropped`
otherwise. Close the task of each change it ends, except a task the plan
lists under "Closes at merge", which the merge closes.

When a sync or an advance reports that gh could not read a pull request,
such as `changes::sync::gh_failed` or `pull_not_found`, run `gh auth status`
before you retry, since GitHub answers 404 for a repository gh's account
cannot see. Run each other sync entry's `command`. An entry with no
`command`, such as `changes::sync::unread`, says in its `detail` what to
repair, such as the mount; repair it, then sync again.

## The work-in-progress limit

At most five active changes per repository are in `build`, and apart from
them five active prototypes, unless the board's `/settings/changes` sets
another `wip_limit`. A change is active when it was touched on one of the
last three days; the README says what counts. Before you take the refusal's
`override`, deal with each change in `idle`: override only when the work
must start now, and say why in `--over_limit`.
