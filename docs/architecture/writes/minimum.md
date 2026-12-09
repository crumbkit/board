# Minimum version

`min_board` in `.board/board.json` names the oldest Board that may write the
board. A Board older than it refuses every write (put, rm, batch) and every
sync with `board::config::board_too_old`. The message names the version the
board needs, what is running (the version, and the `+<commit>` of a build
that knows its commit), and the step that installs a release new enough.
Reads and `check` still work. A write through a mount lands in the mounted
board, so it obeys that board's own `min_board`; it also obeys the root
board's, because the root board takes its write lock before it finds that the
path crosses a mount. A mounted board that sets none is therefore still gated
by the root.

`min_board` is an object with one or both of these keys:

- `version`, such as `{"version": "0.4.0"}`: `major.minor.patch`, with a `+`
  suffix ignored. A `-` suffix, as in `1.2.0-rc1`, marks a pre-release, which
  is older than `1.2.0`;
- `board_id`, the board's own id
  ([board-id.md](../records/board-id.md)), which names no floor.

## A `min_board` this Board cannot read

Any other value is one this Board cannot read: a string such as `"0.4.0"` or
a date, which Boards up to 0.1.12 read, an unknown key such as their `built`
and `ids`, a malformed version or `board_id`, or a key a newer Board
introduced.

A put or a batch that would write such a value to the board's own
`.board/board.json` writes nothing and is refused with
`board::config::invalid`, whose help shows the object form. A plugin's write
never reaches that file (`board::settings::from_plugin`).

A hand edit, a git merge or a sync from an older Board can still bring one
in. The board then opens and reads as usual, and every write and sync is
refused with `board::config::min_board_unreadable`, whose message says why
the value could not be read. Board refuses the put that would repair it too,
so when no newer Board wrote the value:

1. Edit `.board/board.json` so that `min_board` is an object such as
   `{"version": "0.4.0"}`, and keep the `board_id` it holds.
2. Commit the file with git.

`board::config::invalid` covers the rest of the config.

A Board from before this field cannot open the board at all, since it reads
the field as an unknown one, so it loses reads too. Run from a repository that
a board mounts, such a Board skips a known board it cannot open and may
report `board::config::not_found`. Before setting `min_board` in a board,
every Board on every machine that reads it must be at or after the merge that
added the field. This Board does not read a known board it cannot open as
no board: it goes on to the others, and when none mounts the repository it
refuses with the first such board's own code.

## Where the build comes from

The binary declares its build once, at the start of every run
(`board_ops::declare_build`), and every board opened after that gates its
writes as that build, including a board that a built-in plugin's request
opens and a mounted board reached through a put. A process that never
declares runs as `board-ops`' own version.
