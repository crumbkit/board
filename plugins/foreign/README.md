# foreign

A Board plugin that writes foreign references: local records that stand
for something outside the board, so local records such as a priorities
entry can name it with a typed reference. A foreign reference stands for
one of three things:

- a record in another board, named by that board's repository and the
  record's stable id;
- a page, named by its URL;
- a thing that is only named, such as a meeting no board records.

A record never holds a path into another board, and a foreign reference
holds none either. It also stores no copy of the far record's title or
status. A reader resolves it live through a mount of the far board.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable foreign

This writes the schema it ships to `.board/types/foreign/`. `foreign.add`
calls `boundary.check` in the personal board, so the personal board must
be named in `$XDG_CONFIG_HOME/board/config.json` and enable `rules` and
`boundary`.

## Records

`foreign/ref/v1` sits at `/foreign/<slug>`:

```json
{
  "$type": "foreign/ref/v1",
  "title": "Ana's release task",
  "board": "/repositories/octo/notes",
  "id": "01h8xgjwbwbkphmq0aqfj1kzy6"
}
```

- `title` is the creator's words for the far thing, one line of at most
  25 words. It is required.
- `description` is optional prose.
- `board` names the `board/repo/v2` record of the far board's repository,
  in this board's own tree. It carries `x-board-local`, so a path reached
  through a mount makes `board check` mark the record
  `board::ref::through_mount`.
- `id` is the far record's stable `$id`. `board` and `id` come together.
- `url` is a page about it.

A record with neither `board` nor `url` stands for a thing that is only
named. The id holds no words of the far record, so sharing a foreign
reference copies the repository record it names and never the far title.

## Capabilities

- `add --title <t> [--target <path>] [--url <u>] [--name <slug>]
  [--description <d>]` writes `/foreign/<slug>`. The slug is `--name`, or
  the title's ASCII letters and digits in lower case joined by `-`. With
  `--target`, a record in a mounted board such as
  `/repos/notes/tasks/release.md`, it reads the record's id and the
  `origin` of the clone that holds it, and stores the repository record's
  path and the id. The target must hold an `$id`, and records get ids
  only from the record-ids backfill, which a later Board release brings,
  so until then `--target` is refused with `foreign::add::no_id`. The same
  batch writes `/repositories/<remote>` when this board lacks it. Before it writes, it runs `boundary.check` in the
  personal board with action `foreign.add`, destination `board:<remote>`
  of this board's clone (or `board:<directory>` when the clone has no
  origin), and as parts every word it writes: `foreign.title`,
  `foreign.slug`, and when given `foreign.description`, `foreign.url` and
  `foreign.remote`, the far board's remote that names the repository
  record. It gives `path`, `unchanged` and `written`, the
  paths it wrote. A reference that already stands for the same target,
  the same board and id or the same page, is returned with `unchanged:
  true`, and so is the same named thing at the same slug.
- `resolve --paths <path>...` takes at most 200 foreign references and
  gives one row each, in order: `path`, `state`, `read` (the board path it
  read, or null), and the far record's `title` and `status` fields when
  they are strings, or null.
- `list` gives each foreign reference in the board's own tree, by path,
  with `title`, `board`, `id` and `url` as stored, its `resolved` row, and
  `referenced_by`, how many records in the board's own tree name it.

## Resolving a reference

1. It reads the `remote` of the `board` record.
2. It finds the mounts whose repository's `origin`, as the index's
   `probes` table stores it or else as the mounted clone gives it, names
   that remote, and takes the first by
   mount path. With none, the state is `unmounted`.
3. It looks up `id` in that mount with `Host::locate`. No path gives
   `missing`, which covers a deleted record. Two paths give `ambiguous`,
   which happens after a copy made outside Board, until one copy is
   removed; `board check` in that board reports it as
   `board::id::duplicate`. A record that is degraded, or a repository record
   that does not read, gives `unreadable`.
4. Otherwise the state is `resolved`, with the record's current path,
   title and status. A rename or a move of the far record keeps it
   `resolved`.

A reference with no `board` is `url_only` when it has a `url`, and
`no_target` otherwise. A resolve writes nothing.

## Codes

- `foreign::add::own_board`: the target is in this board's own tree. Name
  it with a typed reference instead.
- `foreign::add::not_found`: nothing is at the target.
- `foreign::add::no_id`: the target holds no `$id`. Records get ids only
  from the record-ids backfill, which a later Board release brings.
- `foreign::add::no_remote`: the target's clone has no `origin` that names
  a repository.
- `foreign::add::taken`: something else is at `/foreign/<slug>`.
- `foreign::add::unnamed`: the title holds no ASCII letter or digit, so
  give `--name`.
- `foreign::boundary::refused`: the boundary refused the title, slug,
  description, url or remote; `fields.code` holds the boundary's code, such as
  `boundary::check::failed`.
- `foreign::repo::occupied`: a file at the repository record's path is
  not that record.
- `foreign::resolve::too_many`: more than 200 paths.
- `foreign::ref::not_found` and `foreign::ref::wrong_type`: a path given to
  `resolve` names nothing, or holds no whole `foreign/ref/v1`.
- `foreign::board::refused`: Board refused a read or the write; the
  message names Board's code.

Every refusal of `add` comes before its one batch write, so a refused call
writes nothing.
