# A sync that skips a fresh fetch

`Board::sync_unless_fetched` is the sync a plugin runs when reading a
clone a moment old is good enough, given a window in which a fetch counts as
fresh. `board sync --unless-fetched-within <seconds>` runs it, and
`tasks.sync` passes 30 seconds.

It runs no fetch when all of these hold:

- `FETCH_HEAD` in the clone's git directory was written less than the
  window ago, by this machine's clock. A time in the future does not count.
- `FETCH_HEAD` names the remote-tracking commit for the upstream branch.
  git rewrites it only after a fetch has reached the remote, so a fetch
  that cannot reach the remote leaves the previous fetch's file and date.
  One that fails after that leaves it empty, or naming a commit the
  tracking ref does not, and neither counts.
- Without `push`, the remote-tracking commit is HEAD or an ancestor of
  HEAD, so the last fetch brought nothing left to integrate. With `push`,
  it is HEAD, so a clone with a commit to push always syncs.
- No git operation (a merge, rebase, cherry-pick or revert) is in
  progress, and the clone is neither shallow nor partial. A plain sync
  refuses those as [merging and shallow](refusals.md), so the skip leaves
  them to it.

It then takes no lock, runs no git process and changes nothing. The report
has HEAD as `old` and `new`, the remote-tracking commit as `fetched`, and
`attempts` 0. Otherwise it is a plain sync.

A commit pushed elsewhere inside the window is read by the first call after
the window. A sync refused as [rewound](refusals.md) leaves `FETCH_HEAD`
naming the rewritten commit and puts the tracking ref back, so the two
differ and the next call syncs in full and is refused again.
