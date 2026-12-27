# Architecture

This file describes Board as built: logical paths, resolution and walking,
links and mounts, records, schemas and references, the index, canonical form,
plugins, and the commands under Commands.

Board is a fast, validated view of a git tree. Git does history, branching,
merging and transport. Board indexes what is in a tree, validates the records
it understands, resolves references through links and mounts, and makes
records easy to read and write.

## Boards and entries

A board is the working tree of a git repository whose root holds
`.board/board.json`. Board finds it by searching upward from the current
directory, as git does. Both names must be listed in that exact spelling, so
`.Board/board.json` holds no board even where the file system ignores case. No
board is `board::config::not_found`, and a `board.json` Board cannot read is
`board::config::invalid`. A dangling `board.json` symlink is
`board::symlink::dangling`.

When the search finds no board but the directory is in a git repository,
Board reads the known boards in `$XDG_CONFIG_HOME/board/config.json`
(`~/.config/board/config.json` by default), shaped
`{"boards": ["/Users/me/Code/board"]}`. A relative path is read against the
file's directory. A missing or empty file lists none, and any other file
that is not this shape is `board::config::invalid`. So is a `day_start`
that is not `HH:MM`, or an `agent` that is not a list of strings. `agent`
is the argv of the model agent a plugin starts, such as `review.run`'s
reviewer, which a plugin receives as
`BOARD_AGENT` unless that variable is already set. Board refreshes each
known board's index and reads the mounts in its working tree. A board
listed under several spellings counts once. A mount
matches when its repository has the same git common directory as the
directory's repository, so a linked worktree matches too. A mount also
matches when its repository has the same origin, so a separate clone
matches. Of several matches Board takes the mount whose `follow` is the
checkout's branch, then a mount beneath no record, such as `/repos/<name>`,
and leaves out a mount beneath a record whose `phase` is `done` or
`dropped` (architecture/paths/places.md). With exactly one
match, Board runs as that board, as git runs from a subdirectory. The prefix
is the mount's path joined with the directory's path beneath the
repository's root, such as `/repos/crumbkit/docs`. When no known board has such a mount, a repo record whose
`remote` is the repository's origin matches instead, with its own path as
the prefix (architecture/paths/repos.md). A directory inside the git directory has no prefix and
matches nothing. No match is `board::config::not_found`. When the file lists
boards, the message says they were read and none has a mount or repo record
for the repository, and the hint says to add a repo record; otherwise the
hint says to list a board. More
than one match that sorts first, counting every known board, is
`board::config::ambiguous`; `-C` then picks a board. A known board that
cannot be opened or refreshed is passed over, and a `not_found` message
names it. `-C` into a mounted repository finds its board the same way.

The same file may name the user's personal board, which `--personal` runs
as and `board init --personal` sets
([architecture/paths/personal.md](architecture/paths/personal.md)).

`--checkout` reads the mount holding the directory at its checkout's HEAD
for one run ([architecture/paths/checkout.md](architecture/paths/checkout.md)).

A path given to `get`, `ls`, `refs`, `check` or `put` that does not start
with `/` is relative to the prefix. In a board, the prefix is the directory's
path beneath the board's root, such as `/rules`. `-C` sets the directory, as in git, so `board -C ~/Code/board ls .`
lists `/`. A run with no prefix reads from `/`. `.` and `./` are the prefix
itself, and `x` and `./x` are `x` beneath it. One trailing `/` on a relative
or an absolute path, which a shell adds to a directory, is dropped, so
`board ls /tasks/` lists `/tasks`. `/` stays the root, and a path ending in
two is refused, as is `.//`. A plugin's path flag on `call` drops one trailing
`/` the same way, for every capability, including one that writes. `put`
and `rm` without `-r` name a file, so they refuse a path ending in `/` with
`board::cli::usage`; the hint names `put --new` for a folder and `rm -r` for
a directory. `rm -r` removes a folder, so it reads `docs/` as `docs`. The result must be a logical path, so any
other `.` or `..` segment is refused with `board::cli::usage`. The refusal
names the path as typed, and for a `..` that stays at or below `/` its hint
gives the absolute path. Board reads the prefix only for a relative path.
A directory whose name is not a logical path, such as one holding a tab,
refuses a relative path with `board::path::malformed`.
`mount update` takes only an absolute path, and refuses one ending in `/`. A run
from a mounted repository reads the mount's commit, never the files on disk.

Every file git sees
under the root is an entry: tracked files, and untracked files that are not
ignored. `.git` is never an entry. An entry has a path, a blob hash, a size, a
kind and a status.

| Kind | What it is |
| --- | --- |
| record | a `.json` file whose top-level object has a `$type` string, [typed Markdown](architecture/records/frontmatter.md), or a file the board's `types` [type by its path](architecture/records/typing.md); `.board/board.json` is one |
| pointer | a record of type `board/mount/v1` (a link or a mount), or a `board/repo/v1` record with a `checkout` (a mount) |
| schema | a file under `.board/types/` ending `.schema.json` |
| json | any other `.json` file |
| file | anything else: Markdown, images, code |

A mounted repository with nothing under `.board/` holds no records
([architecture/paths.md](architecture/paths.md)). An entry's status is `ok` or `degraded` with exactly one code (see Codes).
Board never refuses to index a file; the worst it says is a path and a code.
A file or directory that cannot be read is `board::repo::unreadable`. A
degraded directory passes its code to every entry beneath it. Working-tree
files are hashed as stored, with no clean filter, so a file under end-of-line
conversion or LFS shows as uncommitted. A symlink to a file in the repository
reads as that file (docs/architecture/paths/symlinks.md). A submodule is degraded with
`board::repo::submodule` and never descended.

`.board/board.json` is `board/config/v1`:

```json
{
  "$type": "board/config/v1",
  "commit_on_put": true,
  "plugins": ["tasks"],
  "store": {"backend": "directory", "location": "/Users/me/objects"}
}
```

`store`, when set, is where `put --file` sends a large or binary file, as
[architecture/attachments.md](architecture/attachments.md) says. `types`
gives files a type by their path ([architecture/records/typing.md](architecture/records/typing.md)).

## Records

`$type` is `<namespace>/<kind>/v<n>`. Namespace and kind are lowercase ASCII
letters, digits and hyphens; `n` is a positive integer. The `board`
namespace is reserved for Board's own documents. A record's schema is
`.board/types/<namespace>/<kind>/v<n>.schema.json` in the same board as the
record, so a mounted board's records are checked against its own schemas.
[records/board-id.md](architecture/records/board-id.md) gives a board's own id.
Schemas are JSON Schema 2020-12. Board's own `board/*` types change in place
until a release or a second user; afterwards a changed one is a new
version. A user's type changes when its owner adds the next version's
schema file with `board put --batch`, or edits its schema file.

Parsing is strict, and the first failure is the entry's code: over 16 MiB
(`too_large`), not UTF-8, git conflict markers (`merge_conflict`), not JSON
(`parse`), a duplicate key at any depth, then a number that a double or a
64-bit integer cannot hold exactly (`lossy_number`). These rules follow RFC
7493 (I-JSON), except that an integer may use the full 64-bit range.
A JSON file with no `$type` may hold `//` and `/* */` comments
and trailing commas, as editors' settings files do; a record or a schema may
not, and `put` refuses them. A
malformed `$type` is `record::bad_type`; a type with no schema file is
`record::unknown_type`, and so is one whose schema file git ignores and does
not track, or whose schema path is spelled in another case on disk. In `check`
and `put` alike, a record whose schema file cannot be read is
`repo::unreadable`, though `get` still returns it. A file under
`.board/types/board/` is `schema::invalid`, because Board's own types are
checked by Rust types. A schema that does not compile is `schema::invalid`,
and so is each record of its type. `record::invalid` names the first failing
instance pointer in sorted order.

Board's own documents (`board/*`) refuse unknown fields. User records follow
their schema. Board knows `board/config/v1`, `board/mount/v1`, `board/repo/v1`, `board/repo/v2`,
`board/plugin-manifest/v1`, `board/attachment/v1` and `board/conflict/v1`. A manifest is checked by its content alone; a
broken one is `plugin::bad_manifest`. Any other `board/*` type is
`record::unknown_type`.

### Typed references

A schema marks a string as a reference with `"format": "board-ref"`, and a
reference is an absolute logical path; each link in a Markdown file is one
too. [records/typed-references.md](architecture/records/typed-references.md)
says how Board finds, reads and checks them.

### Canonical form

Every file `put` writes is canonical JSON, with one key per line so git's
line merge combines most concurrent edits.
[records/canonical.md](architecture/records/canonical.md) gives the form.

## Paths, links and mounts

A logical path names an entry from the root of the board that holds it. A
pointer is a record that links to a path in the same board or mounts another
repository at an exact commit. [architecture/paths.md](architecture/paths.md)
holds the segment rules, addressing, shadowing and case collisions, how
resolution follows links and mounts, and which paths a write refuses.

## The index

The index is a SQLite cache of what the tree holds. It is disposable:
deleting it changes no answer, only speed.
[architecture/index.md](architecture/index.md) holds where it lives, its
tables and views, how a refresh decides what to redo, and `board query` and
`board refs`.

## Writes

`board put <path>` reads one JSON record from stdin, then:

1. takes `board.lock` in the worktree's git directory, trying every 20
   milliseconds for 5 seconds, or for as long as `--wait` says, then refusing with `board::put::locked`. It first takes `board.flock` and clears the lock files `board-locks` names. Concurrent puts each land in their own commit. The steps below
   run under the lock, so a record is checked against the board it is written
   to;
2. drops the fields its schema does not name
   ([records/drops.md](architecture/records/drops.md)) and checks it with the codes `check` uses: size and strict parse, `$type`,
   schema, validity, and that references parse. A reference need not resolve.
   Input that is not JSON is `board::json::parse`.
   `board/mount/v1`, `board/repo/v1`, `board/repo/v2`, `board/config/v1` to `v3` and `board/attachment/v1` are checked
   as their own types. A record that fails a check whose class warns, such
   as one its schema refuses, is written anyway with a warning and a task,
   and valid JSON with no `$type` is written with a warning and no task,
   unless the put is strict
   ([architecture/writes.md](architecture/writes.md), Warnings);
3. resolves and checks the path, as architecture/paths.md says under Writes;
4. with `--expect <blob>`, or `--expect none` for a new file, refuses with
   `board::put::stale` unless the target's current blob matches. Without
   `--expect`, a put overwrites;
5. writes canonical bytes through a temporary file and a rename. A kill leaves
   the old file or the new one; Board claims kill safety, not durability across
   power loss;
6. commits, when `commit_on_put` is set, as `git commit <paths>` does: only the
   written paths, onto HEAD. The author is git's `user.name` and `user.email`;
   without them the put is refused before writing with
   `board::put::no_identity`. During a merge, cherry-pick, revert or rebase it
   is refused before writing with `board::put::locked`. No hooks run. [commit.md](architecture/writes/commit.md) says how it waits for
   `index.lock` and stages again when HEAD moved. If a written path
   changed meanwhile, the files stay uncommitted, with
   `board::put::head_moved`. Any other failure is `board::put::failed`, and
   says whether the commit was made.

`board put <path> --file`, or `board put` of an `.md` path given no JSON
object, writes stdin as a file at its whole name. It takes steps 1, 3, 4, 5
and 6, checks the size and frontmatter claiming a `$type`, and follows
Markdown links for the report. A path that names a directory,
or ends `.json`, which Board reads as a record, is `board::put::not_a_file`.
Bytes that are UTF-8 are text, and text holding NUL is written with the
warning `board::put::nul`, whose hint gives the first NUL's byte offset; a
file already in the tree that holds NUL is read as before.
With a `store` in `.board/board.json`, a file over 1 MiB or not UTF-8 is
uploaded under its digest and a `board/attachment/v1` record is written in
its place, as [architecture/attachments.md](architecture/attachments.md)
says.

`board put <path> --as-is` stores stdin's bytes unchanged at `<path>.json`,
with no check and one `board::put::unchecked` warning, as
[architecture/writes.md](architecture/writes.md), Storing a file unchecked,
says.

`board put --new <folder>/` writes a record at a new name, in its type's
folder when no folder is given, as
[architecture/paths/writes.md](architecture/paths/writes.md) says.

`board put --batch` reads at most 10,000 JSON Lines of `{path, expect,
record}`, `{path, expect, text}`, `{path, expect, remove}` or `{new, record}`, where `text` is written as a file, then
takes the lock with the same wait; when no line parses, it is refused without the lock. A line
holding both `record` and `text`, or neither and no `remove`, is `board::put::invalid`. A
record line at a schema's path, such as `/.board/types/lr/note/v1.schema`,
takes no expect and is checked first: its type must be outside the reserved
`board` namespace, its schema must be JSON that compiles, and a schema that
differs from the one the board holds is
`board::schema::differs`; an equal schema
is committed if HEAD lacks it, unless a symlink holds it. Every line is checked against one snapshot of
the working tree, and every expect is compared before any write; two
lines resolving to one file, one line refused or one stale expect refuse the
whole batch, listing each failing line with its code, as
[architecture/errors.md](architecture/errors.md) describes. A line that
only warns is written. A line may hold `"strict": true`, which refuses it
where Board would write it with a warning. Writes go in input
order, then one commit.

The report is `board/put-report/v3`, whose `data` holds `writes`, each with its Location, display
path, `previous` blob (null for a new file), `blob` and `warnings` (each
with `code`, `message`, `fields`, `pointer` and the `task` it filed, then
what `check` finds wrong with the written record); and `commit` (null when
none was made).

`board rm <path>` removes one file, or with `-r` every file beneath a
directory, and commits the removal, and a
`put --batch` line with `"remove": true` removes one in the batch's commit.
[architecture/writes/removing.md](architecture/writes/removing.md) holds the
rules.

[architecture/writes.md](architecture/writes.md) says how a put of one record
or a batch writes through a mount and moves the pin, how `board mount update`
moves a pin to the commit its `follow` ref names, and how `board sync`
merges this clone's commits with the branch it follows.

When `board sync` moves HEAD, it compares the board's own mount pointers at
the old and new HEAD. For each changed pointer whose repository opens here
and lacks the pinned commit, it fetches that repository's upstream branch
into its tracking ref after the sync has released every lock, so a read
straight after the sync finds the commit. The fetch passes
`-c core.askPass= -c credential.interactive=false`, so git runs no askpass
program, and keeps the owner's credential helpers. A failed fetch leaves
the sync's result unchanged, and reads report `board::mount::commit_missing`
as before. Pointers inside mounted boards are not compared.

## Commands

[crates/board-cli/docs/commands.md](../crates/board-cli/docs/commands.md)
lists every command with its arguments, examples and effects. It is
generated from the help, and a test fails when the two differ.
[architecture/index.md](architecture/index.md) says how `refs` reads
references, Writes covers `put` and `rm`, and docs/plugins.md covers
`call`.

[architecture/records/get.md](architecture/records/get.md) says how `board get`
prints several files, its report, and how it bounds its output.

Each command returns one typed report. `--json` prints it as crumbkit's
`board/<command>-report/v2`, or `board/failure/v1` on failure;
[architecture/errors.md](architecture/errors.md) gives both shapes. Exit codes: 0 done,
1 failed, 2 a refused command line (`board::cli::usage`).

`-C <dir>` before the command runs it as if Board started in `<dir>`. Several
combine as in git: a relative one is taken from the one before. A `<dir>` naming
no directory is `board::cli::usage`, naming where a relative `<dir>` was
taken from and led. `--personal` starts from the personal
board's root instead of the current directory.

### Leaving entries out of check

A `board/config/v3` may hold `leave_out`, a list of `{"code": <one of
Board's codes>, "paths": [<patterns>]}` read as `refuse` is, with `paths`
required and not empty, so that entries known to be falsely degraded stop
hiding real ones:

```json
{"$type": "board/config/v3", "leave_out": [{"code": "board::ref::dangling", "paths": ["docs/*"]}]}
```

`Board::leave_out` in `crates/board-ops/src/check/left_out.rs` runs in
`checked`, after the snapshot. It moves each degraded entry of the root
board whose code is listed at its physical path to the report's
`left_out`, unless the entry fails on another code too: `Tally` marks a
record whose failing references have different codes as mixed, `joined`
marks one whose Markdown links fail on a code other than its record
failure's, the index keeps that mark with the entry's detail, and no output
prints it. A left-out
entry is not listed and does not make `check` exit 1. The summary counts
them in `left_out`, and as text `, N left out by .board/board.json` when N
is above 0. `--left-out` names each one in a note line `left out: degraded
<code> <path>` and in the summary's `left_out_entries`, a list of `{path,
code}`. A mixed entry fails with its first failing reference, which may
have a left-out code. A record that fails its schema check counts as
failing on one code, that of the check's first fault, and its references
are not followed, so another fault in that check, such as a malformed
reference, or a failing reference does not make it mixed. Mounted boards and
the results of plugin checks are not left out.

`check`, `ls`, `refs`, `plugin list` and `plugin find` show 100 entries unless
`--limit` or `--all` says otherwise; an entry is a printed line: a `refs`
pointer, a `plugin list` plugin. Text names an entry by its logical path,
or its file when it has none or is shadowed; JSON gives both.
STANDARDS.md 23 to 26 hold the rules.

## Crates

| Crate | Owns | Depends on |
| --- | --- | --- |
| `board-types` | the types of the put and get reports, the failure document, a `put --batch` line and the runs records, for programs outside Board; Board prints and parses through them | serde, crumbkit-client |
| `board-model` | pure types and decisions: logical paths, Locations, record types, codes and their hints, refusals, canonical JSON, the duplicate-key parse | serde, serde_json, thiserror |
| `board-tree` | every read and write of git objects and the working tree; resolution; walking a board and every board its mounts reach | board-model, board-plugin, gix |
| `board-validate` | JSON Schema validation of record bytes against schema bytes | board-model, jsonschema |
| `board-index` | the index and the cache directory | board-model, board-tree, rusqlite |
| `board-plugin` | manifests, discovery, child processes, signals, schema shapes | board-model, board-validate, schemars, rustix and signal-hook (Unix) |
| `board-ops` | every operation as a typed function returning its report; opening the board a directory is in, or the known board that mounts it; what a plugin may not write; the host of built-in plugins | all of the above |
| `board-plugins` | plugins built into the binary, each a shipped folder `plugins/<name>/` behind a feature; [plugins/built-in.md](plugins/built-in.md) lists them | board-ops |
| `board-cli` | the `board` binary: arguments (clap), configuration, the one printer | board-model, board-ops, board-plugin, board-plugins, board-tree, board-types |

`board-cli` only parses arguments, reads configuration and prints, so a later
adapter, such as a server, needs no logic of its own. Rust code names the
app only through `DISPLAY_NAME` (`Board`) and `BINARY_NAME` (`board`) in
`board-model`; neither governs codes, the `board` type namespace, crate names
or paths. A plugin runs the installed executable by its name, so a rename also
changes plugins such as `tasks`.

## Codes

Codes are `board::<area>::<reason>`, spelled once in code, and change as
STANDARDS.md 3 and 4 say. [architecture/errors.md](architecture/errors.md)
lists the codes and the values an error names in text and in
`board/failure/v1`.

## Released interfaces

After a release, a changed type is a new version and the old version stays
readable, a `--json` report keeps every field it had, and a code is never
renamed or removed.

## Testing

`board-scenario` builds real git repositories in temporary directories, so
links, mounts, cycles and writes are tested against git itself. STANDARDS.md 19
and 20 set the property and work-count tests. Its degraded seed board
(`board_scenario::seed`) holds an entry for every degraded code `check`
reports, each listed with its code. A test requires `board check --json` to
give exactly those codes from a cold index, a warm one and one in memory.
Another requires commands run against it and a few other fixtures to produce
every code except the codes it lists as not reproduced.

## Performance

Each operation has a time budget, measured on a generated 10,000-record board,
and `cargo xtask bench` fails above three times a budget.
[architecture/performance/budgets.md](architecture/performance/budgets.md)
lists the budgets and targets.
The index keeps each source's decision under a key of what it
depends on, so a warm query reads it instead of deciding again
([architecture/performance/warm/decisions.md](architecture/performance/warm/decisions.md)).
Each run appends one line saying what it ran and how long it took to a
usage log in the user's state directory, which `board self usage` and the
other `self` commands read back ([architecture/usage-log.md](architecture/usage-log.md)).
