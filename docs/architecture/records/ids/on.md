# When a board's ids are on

This file holds detail for docs/architecture/records/ids.md: the key that
turns a board's ids on, and what it and `IDS_SINCE` refuse.

A board's ids are on only while its `min_board` is an object that holds
`"ids": true` (docs/architecture/writes/minimum.md). While they are on, a
put gives each new record an id and `board check` reports a record without
one as `board::id::missing`. A sync gives each conflict record it writes an
id from the same draw, and gives one to an id-less conflict record whose
`kept` it corrects (docs/architecture/writes/merging/conflicts.md). The
clone's own config decides, as for a put: until the clone's `min_board`
holds the key, its syncs write conflict records without ids. A date alone
turns nothing on, even one at or after `IDS_SINCE` in
crates/board-ops/src/id.rs, so a raise of `min_board` for another reason
leaves ids as they were. The backfill turns ids on by writing both keys,
`{"built": "<IDS_SINCE or later>", "ids": true}`.

`IDS_SINCE` is after the build date of every build that cannot read `$id`,
so the date refuses their writes. The date cannot catch two cases: a build
with no date, which a date gate admits with a warning, and a build of an old
branch made after the date. Both predate the `ids` key, read a `min_board`
that holds it as one they cannot read, and refuse every write with
`board::config::min_board_unreadable`, so neither can drop `$id`.

Board reads a pending effect or an answer in the personal board without its
`$id`, so each still reads as its type in an id board. It writes them with
the index kept in the run's cache, as other puts do
(crates/board-ops/src/effects.rs::Asker::personal), so a write refreshes a
warm index rather than building one of the whole board in memory.
