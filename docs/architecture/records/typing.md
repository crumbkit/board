# Typing files by path

This file holds detail for docs/architecture.md, under Records. It says how
a board's `types` give its Markdown and JSON files a record type by their
path, so a file written for people, such as a decision record or a
workflow, is a record without naming its own `$type`.

## The `types` list

`.board/board.json` may hold `types`, a list of items, each with `paths`, a
list of SQLite GLOBs over physical paths from the board's root, and `type`,
a record type outside the reserved `board` namespace:

```json
{
  "$type": "board/config/v1",
  "types": [
    {"paths": ["docs/adr/*.md"], "type": "lr/adr/v1"},
    {"paths": ["docs/*"], "type": "lr/doc/v1"}
  ]
}
```

The first item with a pattern that matches a path decides its type, so
`docs/adr/1.md` above is an `lr/adr/v1` and `docs/a.md` an `lr/doc/v1`. A
GLOB's `*` matches `/` too, and case counts, as in SQL; board-model's
`glob.rs` matches it in Rust, and board-index's `tests/glob.rs` compares
each answer with SQLite's. An empty pattern, a malformed type, a `board/*` type or an unknown
key is `board::config::invalid`: `put` refuses it before anything is
written, and a board whose file a hand edit left so does not open, with a
message that names the value. `board plugin enable` rewrites the
configuration as JSON and keeps `types`.

A pattern types only `.md` and `.json` files. Any other file, a schema
under `.board/types/` and a file no pattern matches read as they would
without `types`.

## How a typed file reads

A matched Markdown file is a record whose value is its frontmatter, read as
architecture/records/frontmatter.md says whether or not a line claims a
`$type`, or an empty object when it has none. Frontmatter that does not
parse degrades the file with its code, and frontmatter that is not a
mapping is `record::bad_type`. A matched JSON object with no `$type` is a
record whose value is its fields; it may hold comments and trailing commas,
as any untyped JSON may. A matched JSON value that is not an object is
`record::bad_type`.

Board adds `"$type": "<type>"` to the value, so the schema, `get`, the
`records` view and Starlark's `board.records` and `board.get` see it as any
record. A file that names its own `$type` keeps it. The schema is the
type's own, in the board that holds the file; a type with no schema there
is `record::unknown_type` for each file it types, and other files are
unaffected.

A typed file takes no `$id` unless it holds one, so a board whose ids are on
does not degrade it with `id::missing`. A record that names its own type
still needs one there. `put` and a batch's `text` line judge a Markdown
write by its own frontmatter; `check` judges it by `types` afterwards.

## Whose `types` apply

Each board's `types` type its own tree, wherever the board is read. A
mounted board types its files with its own configuration and its own
schemas, at the commit the mount pins, so that commit still decides
everything under it (architecture/paths.md). The root board's `types` do
not reach into its mounts. A mounted configuration that does not read types
nothing, and its own entry is degraded as before.

## The index

The index keys each blob's parse result by blob, role and the type its
board gives the path, the `typed` column of `blobs`, empty when none does.
Its `mapped` column says whether that type gave the record its `$type`,
which is what exempts the record from `id::missing`.
The same bytes at a typed and an untyped path therefore read two ways, and
bytes typed two ways read as each type. A typed record's body is kept
without the `$type` its board gave it, and the `records` view puts it back,
so those bytes keep one body. A change to `.board/board.json` decides the
working tree again in full, because it may type any entry anew; a mounted
commit's decision stays keyed by the commit, which holds its configuration.

## A put that names a typed file

`put`, `board check` and a schema refresh's needs check read the type of a
file a reference names with the `types` of the board that holds it, through
`Board::read_type`. A put whose record names a typed file where its schema
accepts that type is admitted, and one that names a file typed otherwise is
`ref::wrong_type`. The read happens while the put checks its record:

| State | Owner | Entered when | Leaves to |
| --- | --- | --- | --- |
| checked | `Board::check_record` | each reference's target is resolved and its type read with its board's `types` | written, or refused |
| refused | `Board::check_record` | a target's type is not one the reference accepts | done, `ref::wrong_type` |
| written | `Board::write_all` | the put wrote and committed, as before | done |

A kill before `written` leaves the board as it was, because nothing is
written until the check passes. The check reads the target's board
configuration from the tree the put resolved against; a configuration
changed after that read and before the commit is not seen, as for any other
record the put reads but does not write.

## Metadata a file cannot hold

An image, a source file, or a Markdown file whose owner wants no Board
frontmatter in it cannot hold a record's fields. Its metadata goes in an
ordinary record of the plugin's type whose `board-ref` field names the file.
`board refs` on the file, and Starlark's `board.refs`, list each record that
points at it, across mounts, so a plugin finds the metadata by what it
points to.
