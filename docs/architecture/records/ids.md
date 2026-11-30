# Record ids

This file holds detail for docs/architecture.md, Records.

A record's id is its `$id`: 26 lowercase Crockford base32 characters that
spell 128 random bits, so the first character is 0 to 7. A JSON record holds it at its top level beside `$type`, and a
Markdown record quoted, as the first line of its frontmatter. Every record and
pointer carries one except `.board/board.json`, which holds the board's id
([ids/board.md](ids/board.md)).

`classify` takes `$id` out of the record's value into the record's `id`.
Schemas, fills, drops, pointers and plugins see the value without it, so a
schema with `additionalProperties: false` admits a record with `$id`. An `$id` that
is not a string in that form degrades the record with `board::id::malformed`.

## When a board gives ids

A board's ids are on only while its `min_board` holds `"ids": true`; a
date alone turns nothing on. [ids/on.md](ids/on.md) says what the key and
`IDS_SINCE` refuse.

## At a put

Each record any put writes, `put --batch` included, gets:

1. the `$id` it gives, which must be the one its file holds if it holds one,
   or else `board::id::changed`;
2. else the id its file holds;
3. else, in a batch, the id of a record the batch removes whose body, other
   than its id, is the same, which moves the record;
4. else, in an id board, a fresh random id.

A given or fresh id that another path holds, and that the put does not
remove, is `board::id::taken`, and so are two lines of one batch that give
one id. A fresh id that another path holds is drawn again up to 3 times, and
then the put is `board::id::exhausted`. Any of these refusals writes
nothing, as does `board::json::too_large` when the id takes a record past
16 MiB. A put looks up only the ids it writes that its files lack. A rename
with `git mv` keeps the id. Share copies a
record's bytes, so a copy in another board keeps its id.

## In check and the index

`board check` reports, for a working-tree record that nothing else
degrades, `board::id::missing` when it has no id in an id board, and
`board::id::duplicate` when another path of the board holds its id. A mounted board's records are checked
in their own board. `entries.code` holds `board::id::malformed` but not
those two codes, which `check` derives across entries.

The index's `blobs` table holds each record blob's `id`, indexed by
`blobs_id`, and a lookup joins it to `decided_blob`. A built-in
plugin calls `Host::locate`, and `board id find <id>...` prints each id's
paths in the working tree.

`board get --json` prints the `id` beside the `record`.

## What is not built yet

`board id backfill`, which gives records ids and turns ids on, comes next.
References, `changes attach`, pull-request matching, question
dedup, share's earlier copy and `board log` still name records by path.
