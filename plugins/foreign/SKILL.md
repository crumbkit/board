---
name: foreign
description: 'Local records at /foreign/<slug> that stand for a record in another board, a page or a named thing. Use it when local tasks or priorities belong to work outside the board.'
---

# foreign

A record never holds a path into another board. When local work belongs
to something outside the board, such as a task in a team's board, a page,
or a thing that is only named, write a foreign reference for it and name
the reference from local records, such as a priorities entry's `covers`.

## Write one

- A record in a mounted board: `board foreign add --title '<your words>'
  --target /repos/<mount>/<path>`. The reference stores the repository
  record of that board and the record's stable id, never its path or its
  title, so a rename or a move of the far record keeps it found. It needs
  a far record that has an id, and records get ids only from the
  record-ids backfill, which a later Board release brings. Until then,
  write a page or a named thing instead.
- A page: `board foreign add --title '<your words>' --url <url>`.
- A thing that is only named: `board foreign add --title '<your words>'`.

Add `--name <slug>` to choose the path's slug; left out, the title makes
it. The boundary checks the title, slug, description, url and the far
board's remote before anything is written, so write the title in your
own words. A second `add` of the same target
returns the existing reference with `unchanged: true`.

## Read them

- `board foreign resolve --paths /foreign/<slug>` gives each reference's
  `state`, the path it read, and the far record's current `title` and
  `status`, read live.
- `board foreign list` lists every reference with its resolved row and how
  many local records name it.

`state` is `resolved`, `unmounted` (mount the far board with `board mount
add`), `missing` (the far record was deleted), `ambiguous` (two records
hold the id, which `board check` there reports as `board::id::duplicate`;
removing one copy repairs it), `unreadable`, `url_only` or `no_target`.

## Codes

- `foreign::add::own_board`: the target is in this board. Name it with a
  typed reference instead.
- `foreign::add::no_id`: the far record has no id. Records get ids only
  from the record-ids backfill, which a later Board release brings, so
  until then write the reference with `--url` or as a named thing.
- `foreign::add::no_remote`: the far board's clone has no origin. Add one.
- `foreign::add::taken`: the slug is in use. Give another with `--name`.
- `foreign::add::unnamed`: the title makes no slug. Give `--name`.
- `foreign::boundary::refused`: a boundary rule forbids the title, slug,
  description, url or the far board's remote,
  which `fields.code` and the message name. Choose other words.
- `foreign::resolve::too_many`: resolve at most 200 paths per call.
