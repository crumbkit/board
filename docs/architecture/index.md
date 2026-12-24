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
process holds the lock or wrote first, the refresh runs again, waiting for
the lock as [A busy index](#a-busy-index) says. A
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

### Facts in batches

A refresh takes the write lock at its first write of a row that changes in
place (slots, inputs, sets, sources, mounts and the `state` rows) or at its
end, not at its first write. Every other row it writes is a fact: blobs,
links, bodies, texts, trees, validations, references, mounted sources'
pointer lists and probes are keyed by their content, and the working
tree's stat rows and directory listings say what a path held at a stat,
which a later stat that differs never trusts. A fact is true wherever its
key appears, and readers reach facts only through a committed run's rows,
so committing one early changes no answer.

The run keeps the facts it puts in memory, where its own reads find them.
Up to 2,000 rows wait there and go into the run's own transaction at its
end, so a refresh after a put commits once, as before. Past 2,000 rows a
second connection commits them in transactions of at most 100 ms each, by
the run's clock, which closes a batch after the row that reaches the
limit. Each batch moves the file past the snapshot the run reads, so its
first write of a row that changes in place fails busy, and it runs again
holding the lock as [A busy index](#a-busy-index) says, finding every
fact present. A cold build therefore holds the lock in batches of 100 ms
and then for one warm pass. Once a run holds the lock, its facts go
straight into its own transaction, and an index in memory never batches.

The time the refresh began, which says which stat rows to trust, is
written only in the run's own transaction, never in a batch, so a run
that stops after its batches leaves its facts and rows for the next run,
which hashes the files again but parses and stores only what is missing.
A prune between the batches and the second pass may delete facts nothing
reached yet; the second pass computes them again. A kept decision's rows
and references follow the write of its set, so they go into the run's own
transaction.

Once the index has doubled in pages since its last prune or first refresh, a
prune begins. It deletes the fact rows that neither the working tree,
`HEAD`'s tree nor a mounted commit reaches, and gives the freed pages back,
one limited step in each refresh that writes, so no command carries the
whole of it ([performance/warm/index.md](performance/warm/index.md)). A
query another process prunes under runs again, at most three times. A plugin call takes at most one snapshot of each kind
(performance/budgets.md).

## A busy index

A refresh whose first attempt finds another process holding the write
lock runs again in a transaction that waits for the lock. How long it
waits depends on how many files the board's git index tracks, which
board-tree reads from the entry count in the index's 12-byte header
(`board_tree::Repository::tracked_files`), only on this path. For a linked
worktree that is the index in its own git directory.

| Files git tracks | Wait |
| --- | --- |
| under 48,000 | 5 s |
| 48,000 or more | 90 s |

If the wait runs out, the refresh runs in an index in memory, which it
indexes whole and then throws away, so the index lock never refuses a
`query` or a `call`. The command's output then notes that the index is in
memory because another process held it past the wait.

Indexing a board again in memory took 0.69 to 1.10 ms for each tracked file
when measured, so a large board pays about a minute for a fallback and
about 2 GB of memory, while a writer that refreshes after a put or a mount
move held the lock for 1.6 to 2.7 s. A cold build of a new index file held
the lock in one stretch and committed once: 61.5 s on a board of 55,130
tracked files, before [facts went in batches](#facts-in-batches). The
count comes from git's index and not from Board's because a building
index is missing rows until the build ends. 90 s covers that
build one and a half times. At 48,000 files a fallback takes over 30 s,
longer than the stop of any hook that runs Board, so a hook that the long
wait stops would have stopped anyway; a smaller board keeps the 5 s wait.
An index git cannot read counts 0 files, so it waits 5 s.

The run's usage-log line records the wait as `lock_ms`, and a fallback as
the label `busy` under `facts.labels.index_fallback`
([usage-log.md](usage-log.md)). Opening is unchanged: with no cache
directory, or a file that cannot be used, the index is in memory at once.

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
