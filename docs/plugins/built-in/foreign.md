# Foreign references

This file holds detail for docs/plugins/built-in.md. The `foreign` plugin
writes `foreign/ref/v1` records at `/foreign/<slug>`, each a local record
that stands for something outside the board. plugins/foreign/README.md
lists its fields, capabilities, codes and limits, and how a reference
resolves.

## Why a local record

A record never holds a path into another board, so every typed reference
stays in its own board. A foreign reference is the local record that
local records name instead, such as in a priorities entry's `covers`.
It names a far record by two things that survive its rename or move: the
`board/repo/v2` record of that board's repository, in this board's own
tree, and the far record's stable id (docs/architecture/records/ids.md).

## Read live, stored never

The reference stores no copy of the far record's title or status.
`foreign.resolve` reads them on each call through a mount of the far
board's repository and writes nothing, so a far title never enters this
board's history.

## The creator's words pass the boundary

`foreign.add` runs `boundary.check` in the personal board on the title,
slug, description, url and the far board's remote before its one batch
write, so a boundary can keep names out of a board whose remote others
read.
