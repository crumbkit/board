# Record ids

This file holds detail for docs/architecture.md, Records.

A record's id is its `$id`: 26 lowercase Crockford base32 characters that
spell 128 random bits, so the first character is 0 to 7. It holds no title,
path or time. A JSON record holds it at its top level beside `$type`, and a
Markdown record as the first line of its frontmatter. Every record and
pointer carries one except `.board/board.json`.

`classify` takes `$id` out of the record's value into the record's `id`. A
schema, a fill or drop, a pointer's reading and every plugin see the value
without it, so no schema names `$id`, and a schema with
`additionalProperties: false` admits a record that holds one. An `$id` that
is not a string in that form degrades the record with `board::id::malformed`.

## When a board gives ids

A board's ids are on when its `min_board` names a build date at or after
`IDS_SINCE` in crates/board-ops/src/id.rs. In a board whose ids are off, a
put gives no record an id, and keeps one a record holds already.

## At a put

Each record a put, `put --new`, `put --file` or `put --batch` writes gets:

1. the `$id` it gives, which must be the one its file holds if it holds one,
   or else `board::id::changed`;
2. else the id its file holds;
3. else, in a batch, the id of a record the batch removes whose value, other
   than its id, is the same, which moves the record;
4. else, in an id board, a fresh id from the system's random source.

A given or fresh id that another path holds, and that the put does not
remove, is `board::id::taken`, and so are two lines of one batch that give
one id. A fresh id that another path holds is drawn again up to 3 times, and
then the put is `board::id::exhausted`. Any of these refusals writes
nothing. A put refreshes the index to learn which ids the board holds only
when it writes a given id its file does not hold, or a fresh one. A rename
with `git mv` keeps the id, because the bytes move unchanged. Share copies a
record's bytes, so a copy in another board keeps its id.

## In check and the index

`board check` reports, for a working-tree record that nothing else
degrades, `board::id::missing` when it has no id in an id board, and
`board::id::duplicate` when another path of the board holds its id, which
only a copy made outside Board causes. A mounted board's records are checked
in their own board. `entries.code` holds `board::id::malformed` but not
those two codes, which `check` derives across entries.

The index's `blobs` table holds each record blob's `id`, under the index
`blobs_id`. A lookup of an id probes `blobs_id` for the blob, then
`decided_blob` for the entries in one source that hold it. A built-in
plugin calls `Host::locate`, and `board id find <id>...` prints each id's
paths in the working tree, or `<id> not found`.

`board get --json` prints each record's `id` beside its `record`, which
leaves out `$id`, so a get, an edit and a put keep the id.

## What is not built yet

`board id backfill`, which gives a board's records ids and turns its ids on,
comes next. References, `changes attach`, pull-request matching, question
dedup, share's earlier copy and `board log` still name records by path.
