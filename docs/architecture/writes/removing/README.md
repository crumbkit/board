# Removing: referrers and batches

This file holds detail for [../removing.md](../removing.md).

## Referrers

`board rm` looks for the records that would still name what it removes, so
a removal does not leave references dangling without saying so.

- Before it takes the lock, it finds the records that name each path it
  will remove, as `board refs` lists them in `to`: typed references and
  Markdown links, matched by the target's identity, so a reference through
  a link or a mount counts. A referrer that the same removal also removes
  does not count, and neither does a record's reference to itself. The
  search holds no lock, so a slow one does not hold other writers, and a
  referrer written between the search and the lock is not seen; `check`
  then reports its reference as `board::ref::dangling`.
- When a typed reference field, one whose schema gives it
  `format: board-ref`, still names a path it removes, rm refuses with
  `board::rm::referenced` and removes nothing. The message names each such
  path with up to 20 of its referrers, each with its JSON pointer, and how
  many there are; `fields.path` is the first such path. The hint gives
  `board refs <path>` to list them all. To remove anyway, put each referrer
  without the reference or with a new target and run rm again, or pass
  `--leave-dangling`.
- A change's `surfaced` list (a `/surfaced/<n>` pointer in a
  `changes/change/v1` or `v2`) and a Markdown link do not refuse. When only
  these name a removed path, rm removes it, exits 0 and prints one
  `warning: board::rm::referenced_softly: <path> is listed by <referrer> at
  <pointer or link>` line per referrer on stderr, up to 20, then one that
  counts the rest. The report lists every one in `warnings`.
- `--leave-dangling` skips the search and removes what rm would remove;
  `check` then reports each reference as `board::ref::dangling`.
- When the index cannot be read or the snapshot fails, rm refuses with
  that error's code and removes nothing.
- Only `board rm` searches. A removal line of `put --batch` and a plugin's
  removal through its host do not, and neither looks in a board that mounts
  this one.
- A reference through a link reaches the record the link leads to, so an
  rm of the link record itself does not count it.

### Report

`warnings` in `board/put-report/v2` lists each referrer rm warned of, with
its `code` (`board::rm::referenced_softly`), the removed `path`, the
`referrer`, and the JSON pointers or link destinations `at` it.

### Codes

`board::rm::referenced` is classed harmful: the removal would leave a typed
reference naming nothing, so rm removes nothing. `board::rm::referenced_softly`
is classed warns: rm removes the record and exits 0.

## In a batch

- A `put --batch` line `{"path": ..., "expect": ..., "remove": true}`
  removes its file, checked as `rm` checks it, without the referrer search.
  `"ignore_unmatch": true`
  makes a missing path absent, as `--ignore-unmatch` does.
- A line that removes and also holds `record` or `text` is
  `board::put::invalid`. So is `ignore_unmatch` on a line that does not
  remove. So is a removal of a file another line writes.
- A removal line through a mount is refused. A batch through a mount holds
  no removal.
- Writes and removals share one commit. Its message counts each kind, such
  as `board put --batch (1 records, 1 removals)`.
