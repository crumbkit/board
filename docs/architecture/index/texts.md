# The text index

This file holds the detail of the `texts` and `texts_fts` tables for
docs/architecture/index.md. `board search` reads them
(docs/commands/search.md).

`texts` keeps each Markdown file's and each untyped JSON file's first
heading and its prose after any frontmatter, cut at 64 KiB, once for each
blob. Each row has an integer `id`, its `INTEGER PRIMARY KEY`, so a full
`VACUUM` keeps it.

`texts_fts` is an FTS5 table with the trigram tokenizer over the prose of
`texts`, by `id`. It is an external-content table, so it keeps the trigrams
and no second copy of the prose. One trigger adds a text's trigrams when
the text is stored, and another deletes them when a prune deletes the text,
in the same transaction. A refresh therefore indexes only the texts it
stores.

A query sees `texts` filtered to the current tree, as every fact table.
`texts_fts` is not filtered, because `MATCH` needs the table itself. It
holds every text the cache keeps, including those of files since edited or
deleted, until a prune deletes them. `board search` therefore joins its
`rowid` to the `id` of the `main.texts` row that it finds by the blob of
each current entry, so a text that no current entry holds matches nothing.

The index keeps the board's prose, so Board creates the board's cache
directory, `<root-hash>/`, with mode 0700, and the index file with mode
0600. SQLite gives the `-wal` and `-shm` journals the mode of the file. A
`<root-hash>/` directory that is already there, such as one an older build
made with mode 0755, is set to 0700 when its mode lets anyone else read it.
The other files and directories in the cache keep their modes.

`bodies_fts` is the same kind of table over `bodies`, by their `id`, with
the same two triggers. It keeps no copy of the bodies. The trigger that
deletes a body's trigrams leaves them in place beside a mark that they are
deleted, and a body has no size cap, so their pages stay in use until FTS5
merges the two. A prune counts the bytes of the bodies it deletes. Once the
bytes deleted since the last merge reach a tenth of the index file, the
prune merges `bodies_fts` towards one segment, which drops them and frees
their pages. A whole merge rewrites the table: on copies of a board of
61,000 bodies, 74 MB of them, `optimize` took 1.3 to 3.5 s. So the prune's
merge step runs FTS5's `merge` with a negative page count, which merges
every level as `optimize` does but writes at most that many pages, and the
step repeats in later refreshes until nothing is left to merge. A prune
that deletes fewer bytes skips it. Each deleted byte leaves about two bytes
of trigrams, so they stay under a fifth of the file. A `merge` with a
positive count merges only segments of one level and freed almost none of
the pages, and the `secure-delete` option took 578 s to delete a third of
those bodies.

`board search` scans every entry but looks a text up only for a Markdown
file or an untyped JSON file, and a body only for a record. Before it looks
anything up, it counts the bodies and texts the two trigram tables find for
each word of three or more characters that is not excluded and holds no
`"`, `\` or control character. Each such word that at most a quarter of the
bodies and texts hold narrows the entries to those whose body or text the
trigram tables find for it, or whose path or heading holds it. A body that
`LIKE` finds a word in is always one the trigram table finds, because the
trigram tokenizer folds Unicode case where `LIKE` folds ASCII case, so the
narrowing leaves out only entries that do not match. A word that most
entries hold does not narrow, because reading its trigrams costs more than
it saves. A word of three or more characters matches a text through its set
in `texts_fts`, so the search reads no prose. Each connection maps up to
1 GiB of the index file into memory, so a warm search reads pages with no
system call each.
