# Updating a plugin

This file holds detail for docs/plugins.md, Installing and enabling. It says
how a board takes a built-in plugin's changed schemas, what happens when an
installed plugin stops shipping a type, and how the plugin moves its records
to the types it ships now.

## A built-in plugin's schemas

A new Board release can ship a built-in plugin's schemas changed or added.
Board refreshes the board's copies in `.board/types/` itself:

- on `board call` of the plugin, in the calling board, before it checks the
  copies; and
- on a put of a record whose type the plugin ships, in the board the record
  lands in, including a put through a mount and a plugin's own writes.

The refresh covers every schema the plugin ships whose copy is absent or
differs. A copy stamped by a newer Board is left, and a call still warns
`schema_newer`. A schema the plugin no longer ships is left for
`board plugin enable` to remove.

A record in the board's own tree needs the older copy when the copy admits
it and the shipped schema refuses it, as `board check` judges a record.
That includes a reference the shipped schema adds or narrows, such as an
`x-board-type` that no longer names the type of the record it leads to,
when `board check` would fail it under the shipped schema and not under
the copy. Board finds such records through the index. While one exists,
Board replaces none of the plugin's schemas, so a refresh never makes a
valid record invalid:

- a call refuses `schema_differs` with the first 10 paths in
  `fields.needed_by` and their count in `fields.needed`; edit those records
  until the shipped schema admits them, and the next call refreshes;
- a put goes on against the board's copy.

A put checks a record against the board's copy and drops each field the
copy does not name, so editing through `board put` cannot help when no
value satisfies both schemas, such as a field the shipped schema requires
in an object the copy closes. Then run `board plugin enable <plugin>`
first, which replaces the copies and leaves those records degraded, and
edit them after.

A `board put --batch` that holds a schema line for any type a plugin ships
refreshes none of that plugin's schemas. Its records are checked against
the board's copies and the batch's schema lines.

When the refresh cannot finish, because the index cannot be read or a
schema's path cannot be written here, the call or put that started it is
refused with that error and writes nothing; `board check`, then running
the command again, recovers. A stale copy reached through a symlink is the
exception: Board never writes through a symlink, so every refresh of that
plugin fails again, and every call of the plugin and every put of a type it
ships is refused, as `board plugin enable` is. Replace the symlink with a
regular file holding the copy; the next call or put then refreshes it.

The refresh holds the board's put lock and reads the copies again under it,
so of two calls only one writes. On a call it commits alone as
`Refresh the <plugin> plugin's schemas`, marked `Board-Bulk:`; on a put its
schemas join the put's commit. Each schema it writes is stamped with the
running release in `x-board-release`, so an older Board on another machine
reads `schema_newer` and does not refresh back.

## The update of an installed plugin

- The owner installs the new version in the plugin's directory.
- Calls refuse with `schema_missing` or `schema_differs` until
  `board plugin enable <name>` runs again.
- Enable writes each schema the plugin ships, stamped as a refresh stamps
  it. For each schema in its
  namespace that it no longer ships:
  - with no record of that type in the board's own tree, enable removes it
    and lists it in `removed`;
  - while such a record exists, enable keeps it and lists it in `kept`, with
    its type and the number of records. A record never loses its schema, so
    `put` and `check` still validate it.
- `call` checks only the schemas the plugin ships, so a kept schema never
  refuses a call, and the plugin can run to migrate.
- The plugin's migrate capability, or the owner by hand, moves the records
  to the new types.
- The next enable removes each kept schema that no record uses.

Each step leaves a valid board in its own commit.

## A migrate capability

- It is an ordinary capability, conventionally `migrate`, whose input has
  `apply`, false by default.
- It reads the records of the old types in the board's own tree and builds
  `board put --batch` lines. Each line expects the blob it read, so a file
  changed since the read refuses the batch with `board::put::stale`.
  Without `apply` it writes nothing. With it, one batch writes every line in
  one commit.
- `board call` sets `BOARD_PLUGIN`, so the batch is checked as the plugin's
  own put.
- Board's wire format has no migration concept. What is owed is the plugin's
  own output.
