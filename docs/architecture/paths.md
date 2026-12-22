# Paths

This file holds detail for docs/architecture.md. It says how a logical path
names an entry, how resolution follows links and mounts, and which paths a
write refuses.

## Logical paths

A logical path is `/` alone, the board's root, or `/` followed by segments
separated by `/`. A segment is non-empty UTF-8 of at most 255 bytes, and is
not `.` or `..`. It holds no `/` and no character that can make a path look
like another:

- no control character, such as NUL;
- no Unicode format character, such as a bidi control (U+202E) or a
  zero-width space (U+200B);
- no line or paragraph separator (U+2028, U+2029);
- no Hangul filler (U+115F, U+1160, U+3164, U+FFA0).

The zero-width joiner and non-joiner (U+200D, U+200C) are allowed for emoji
and scripts such as Persian.

A path on the command line or in a put is refused, naming the first such
character as U+XXXX. A file already in the tree
with such a name is degraded with `board::path::malformed`, and `check` and
`ls` print its name with each such character escaped, as `\u{202e}`.

A path is at most 4,096 bytes. A record's file name adds `.json`, so its
segment is at most 250 bytes.
Paths are read from the root of the board that holds them;
architecture/paths/uris.md says how `board://` URIs name one in a known board.
The working tree must also fit the OS's `PATH_MAX` (1,024 bytes on macOS, 4,096
on Linux) with its checkout prefix; Board keeps its own limit because paths
read through mounts never touch the file system.

In a directory, a segment `x` names one of:

- a record or pointer stored as `x.json`;
- a directory `x/`;
- a non-JSON file whose whole name is `x`, such as `notes.md`.

A `.json` file is addressed only without its extension, so every entry has one
address. A record `x.json` and a directory `x/` may sit side by side, so a
record can have children: `/x` names the record, `/x/y` continues into the
directory, and `ls /x` lists the directory. Any other match of one segment to
more than one entry, including a readable record of pointer type beside a
directory whether or not it is a valid pointer, or a schema file that holds
one, degrades each with `board::path::shadowed`, and resolution refuses with
the same code. Two names in one directory that differ only by ASCII case are
degraded with `board::path::case_collision`, because a macOS working tree
cannot hold both; resolution still matches names exactly. A name that is not a valid segment is
`board::path::malformed` and cannot be reached; so is a mount nested past the
path limit, which is not walked. A path that names nothing,
including one that continues through a file, is `board::path::not_found`. A
repository that cannot be opened, or a missing or corrupt object, is
`board::repo::unreadable`.

A git symlink to a file in the same repository reads as that file at the
symlink's own path; architecture/paths/symlinks.md says how Board follows it.

## Pointers: links and mounts

A pointer is a record of type `board/mount/v1` holding exactly one target,
or a repo record, of type `board/repo/v1`, with a `checkout`, which is a
mount; architecture/paths/repos.md describes repo records.

```json
{ "$type": "board/mount/v1", "path": "/work/company-name/projects/x" }
```

```json
{
  "$type": "board/mount/v1",
  "repo": "~/src/company-board",
  "follow": "main",
  "commit": "3f9a…"
}
```

The first links within the board; the second mounts another repository at
one commit. `board mount add` writes a mount of a clone, following its
checked-out branch, with `repo` absolute unless it starts with `~/`.
`board mount update` advances `commit`, which Board reads, to what `follow`
names. A URL is `board::mount::remote_unsupported`. A mount's `repo` is a
local path, read from `~/` or relative to the board; without a clone it
degrades to `board::mount::repo_missing`.

A pointer at `dir/name.json` makes `/dir/name` its point: resolution continues
through it. Only a plain `.json` record file is a pointer; a schema under
`.board/types/` holding one is a schema. The semantics are POSIX symlinks':

- Reaching a link restarts at the link's `path` in the board that holds it,
  then continues with the remaining segments. Reaching a mount continues at the
  root of the mounted tree at `commit`.
- A resolution follows at most 40 pointers (`board::resolve::too_many_hops`).
  Returning to a board and path already visited is `board::resolve::cycle`.
- An absolute path in a mounted board means that board's path.
- A pointer whose target is missing is degraded with `board::ref::dangling`;
  nothing else breaks.
- The root board is read from its working tree, uncommitted edits included and
  marked. Resolution there hashes only the files it picks or reads, once per
  snapshot, however many files lie beside them. A
  mounted board is read from committed objects at `commit`, so a commit fully
  determines everything under its mounts.
- A mounted repository that holds nothing under `.board/` is no board, so its
  JSON and Markdown files are plain files: none is a record, and none is
  degraded for its text, its type or its links. `refs` still lists its links.
  A mount in it, a symlink that leads nowhere, a submodule and a file that
  cannot be read are reported as in a board.
- Mounting brings data and schemas, never code. A mounted board's plugin list
  is ignored.

Resolution returns a `Location`: the board (repository and source, either the
working tree or a commit), the physical path, the object (a blob hash, or a
directory), and every pointer followed. A Location's identity is its board,
source and physical path; two logical paths that reach one identity are one
object, reported once. The display path replaces every link with its target and
keeps mount points.

Resolving follows pointers. Walking (`ls`, the index) does not: a walk reports
a pointer as an entry, as `find` does without `-L`. The index includes every
board reachable through mounts, and stops at a mount of a board above it
(architecture/paths/walking.md). Only `board-tree` reads pointers.

## Writes

`board put` resolves the path, following pointers, so a write through a link
lands at its target. architecture/paths/writes.md says which paths a write
refuses.
