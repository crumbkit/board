# Foreign references

This file holds detail for docs/plugins/built-in.md. The `foreign` plugin
writes `foreign/ref/v1` records at `/foreign/<slug>`, each a local record
that stands for something outside the board. plugins/foreign/README.md
lists its fields, capabilities and codes.

## Why a local record

A record never holds a path into another board, so every typed reference
stays in its own board. A foreign reference is the local anchor that
local records name instead: a priorities entry's `covers` may name one,
and a task will be able to stand for one. The reference names a record in
another board by two things that survive a rename or a move there: the
`board/repo/v2` record of that board's repository, in this board's own
tree, and the far record's stable id (docs/architecture/records/ids.md).

## Read live, stored never

The reference stores no copy of the far record's title or status.
`foreign.resolve` reads them on each call through a mount of the far
board's repository, found by the `origin` the index's `probes` table
stores for each mounted repository, or read from the clone when a Board
that keeps no decisions left no probe, and `Host::locate` finds the id in
that mount. Nothing a resolve reads is written, so a far title never
enters this board's history.

## The creator's words pass the boundary

A foreign reference stores the creator's title, slug, description and
url, and the far board's remote, which names the repository record that
the same batch may write. `foreign.add` runs `boundary.check` in the
personal board on all five, as action `foreign.add` to `board:<remote>`,
before its one batch write, so a boundary can keep names out of a board
whose remote others read.

## Limits

- A foreign reference and the records that name it live in a board's own
  tree. A task in a mounted notes repository cannot name one.
- `foreign.resolve` takes at most 200 paths per call.
- Resolving takes the first mount by path when several mount one
  repository.
