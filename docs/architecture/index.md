# The index

This file holds the index detail for docs/architecture.md.

## Where it lives and what it holds

The index is SQLite under `$XDG_CACHE_HOME/board/<root-hash>/` (by default
`~/.cache/board/<root-hash>/`), where `<root-hash>` is the SHA-256 of the board
root's canonical path. Opening it marks `board/` as a cache. The file is `index-<format>.sqlite`, so each format
keeps its own file. A corrupt file, or one whose contents report another
format, is deleted and rebuilt. A build tidies the cache when it creates an
index file, and when it reuses one whose `root` file is more than 24 hours
old, so at most once a day for each board. Tidying records the board root in
`root`. In every board's cache directory, it deletes the files of each older
format when none of them was written in the last 7 days; a build that uses an
older file writes to it whenever its board changes. A build creating an index
file also deletes the files beside it more than one format older, and the
whole cache directory of each other board whose recorded root it can see is
gone; a build that reuses an index never deletes that directory. Apart from
that directory, tidying never deletes a file of the current or a newer format.

| Table | Holds | Keyed by |
| --- | --- | --- |
| `sources` | the root working tree and each mounted commit: its root tree and the repository it was first read from | source: `worktree` or a commit id |
| `trees` | every entry in a tree: name, mode, object, logical segment and path code; a name that is not UTF-8 is a blob of its bytes | tree, name |
| `worktree` | each working-tree entry's logical path, path code, blob and stat (size, times, inode, mode) | path |
| `blobs` | parse result in the role the path gives (`json`, `schema`, `reserved_schema`, `markdown`) and the type, or empty, that its board's `types` give the path (`typed`, [records/typing.md](records/typing.md)): kind, type, code, and the parser's or compiler's reason; a schema's code says whether it compiles | blob, role, typed |
| `bodies`, `bodies_fts` | the canonical form of each record that parses; a Markdown record's is its frontmatter; a record `types` typed is kept without the `$type` they gave it. `bodies_fts` holds each body's trigrams, by `id`, as `texts_fts` holds each text's ([index/texts.md](index/texts.md)) | id; blob |
| `validations` | schema result: code, failing JSON pointer, reason, failure count | record blob, schema blob |
| `refs` | references a valid record makes, ordered: JSON pointer, target path, accepted types, `x-board-local` | record blob, schema blob, ordinal |
| `links` | a Markdown file's links to board paths outside its frontmatter, in order, as written | blob, ordinal |
| `texts`, `texts_fts` | search's text of each Markdown or untyped JSON file ([index/texts.md](index/texts.md)) | id |
| `mounts` | each mount point and the commit it reaches, or its code | source, path |
| `pointers` | a mounted tree's mount pointers | scan key, path |
| `directories` | each directory's stat and items as a walk listed them ([performance/warm/index.md](performance/warm/index.md)) | path |
| `decided` | a source's entries as decided ([performance/warm/decisions.md](performance/warm/decisions.md)) | decision key or slot, path |
| `resolutions` | the references a kept decision's entry makes, in order, and where each resolved | decision key or slot, path |
| `probes` | what opening a mounted repository found ([performance/warm/index.md](performance/warm/index.md)) | stamp |
| `slots`, `inputs` | the working tree's kept decision, and what each entry read | slot; slot, path |
| `state` | index format, and when the last refresh that hashed or recorded a file began | key |
| `plugin_findings` | the findings a plugin's check last returned, under its version, its code, the commit `HEAD` names, and a digest of the path and blob of each entry of the types it reads (docs/plugins.md, Checks); only `board check` reads it, and `board query` is refused it | plugin |

The `entries` view joins these across the root and its mounts, one row per
entry: `source`, `path`, `logical` (the display path), `blob`, `size`, `kind`,
`type`, `status`, `code`, `change`, `role`, `schema` (the schema blob a
record was checked against) and `id`. A pointer's `type` is `board/mount/v1` or
`board/repo/v1`. The `records` view is its rows of kind `record`,
with `source`, `path`, `logical`, `blob`, `type`, `status`, `code`, `body` and `id`;
`body` is NULL when the record does not parse, and holds the `$type` its board's
`types` gave it, after its other fields. A `code` of `board::ref::dangling`,
`board::ref::unreadable`, `board::ref::wrong_type` or `board::ref::through_mount` marks a broken reference
([records/references.md](records/references.md)) in a record its schema admits; only the first two mark other Markdown. Tables, views and columns are an
interface for agents' SQL; changing one changes the index format. A
commit mounted in several places appears once, with `logical` through the
shortest display path, then the first lexically.

`decided` has indexes on `logical` and on `blob` and `role`, and `blobs` on
`type` and on `id`. Each view checks its rows against the kept and the fresh entries
separately, so a query that filters on a logical path, a blob or a record
type reads those rows through an index and never every entry.

Each connection maps up to 8 GiB of the index file into memory and keeps a
64 MiB page cache. SQLite maps only what the file holds, so a warm read costs
no system call per page, and processes share the mapped pages through the
file cache. The bundled SQLite's own map limit is 2 GiB, so
`.cargo/config.toml` raises it to 8 GiB through `LIBSQLITE3_FLAGS`, which only
a build run from the repository root reads; the map test fails in a build
without it. Pages read through the map skip the page cache, so the cache
fills only when the map falls short, for example when `mmap` fails and SQLite
reads every page with `pread`, or when a process writes.

## Refresh

Each command refreshes the index first, doing work in proportion to what
changed: it hashes only working-tree files whose stat changed, as git does,
parses each JSON or Markdown file on its hashing thread, and stores and
validates only blobs it has not seen. A file it could not read is
tried again by every refresh, since it may become readable while its stat
stays the same. A file is hashed again if its mtime falls in or after the
second in which the last refresh that hashed or recorded a file began. A
refresh that finds nothing changed, including a file it still cannot read,
writes nothing, so it neither waits for nor blocks another process. If another
process holds the lock or wrote first, the refresh runs again, waiting up to 5
seconds for the lock. If the wait runs out, it runs in an index in memory, so
the index lock never refuses a `query` or a `call`. A
file of up to 16 MiB is parsed from the bytes hashed, so a cold refresh
opens each file once. The walk reads each entry's stat on up to four
threads, never listing an ignored directory, then hashes the files whose
stat changed on as many threads; the thread count changes no result.
A cold refresh compiles each schema once: the compilation that judges the
schema also validates the records of its type.
A file read again that changed after hashing
is `board::repo::unreadable` until the next run, and so are the records of a
schema that changed. `check`, `refs`, `query` and `ls` use the index; `get`
resolves directly.

Once the index has doubled in pages since its last prune or first refresh, a
refresh that writes also prunes: it deletes the fact rows that neither the
working tree, `HEAD`'s tree nor a mounted commit reaches, and gives the freed
pages back. A query another process prunes under runs again, at most
three times. A plugin call takes at most one snapshot of each kind
(performance/budgets.md).

## Commands that read it

`board query '<sql>'` runs one read-only statement against the index
([index/query.md](index/query.md)).

`board refs <path>` reports each reference the entry makes, resolved now with
its status, and each entry whose references reach its identity, whatever path
they name.
With `--missing`, a path that names nothing reports its deepest resolving
ancestor and, under `missing`, the physical path a file there would have, by
put's resolution; put may still refuse it, for instance through a mount, and
names a new record's file with `.json`. Beneath a non-JSON file, or naming an
existing entry by its `.json` file, the path stays `path::not_found`.
All paths resolve in one snapshot, and the board is checked once, only
when a path resolves.
[index/refs.md](index/refs.md) says what a run of several paths prints.

`--field <pointer>`, repeated, reads each target's values
([index/fields.md](index/fields.md)).
