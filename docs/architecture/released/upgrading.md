# Upgrading Board

A Board release can change the schemas its built-in plugins ship. The call
gate refuses a plugin call with `board::plugin::schema_differs` when the
board's copy of a schema differs from the shipped one, so every board used to
need `board plugin enable` after each release, on every machine. Two commands
and a context block now do those steps: `board upgrade check` says what a
machine and a board need, `board upgrade apply` takes the board-side steps,
and the rules mod for Claude Code tells each session what is waiting.

## What check prints

`board upgrade check` (`crates/board-ops/src/upgrade.rs::Board::upgrade_check`)
prints:

- the running Board, and whether it is a source build;
- the newest release, or `board::upgrade::release_unreachable`;
- the board's `min_board`;
- the machine's state: `current`, `behind` when a newer release exists, or
  `too-old` when the running Board is below `min_board`;
- the board's schema state: `current`, `older` when apply may write the
  newer schemas, or `waiting` when apply must wait for another machine;
- each machine that has left no note for the running release;
- each enabled plugin whose stored schemas differ from the shipped ones;
- the steps the session may take;
- the notes in `/notes/` from the last 14 days, newest first.

Check writes nothing to the board.

Board finds the newest release with
`git ls-remote --tags --refs https://github.com/crumbkit/board`, which
`crates/board-tree/src/transport.rs::remote_tags` runs with a 20-second
deadline. The greatest `v<major>.<minor>.<patch>` tag is the newest release;
pre-release tags and other names are ignored. The answer is kept in
`$XDG_CACHE_HOME/board/release.json` for 24 hours. When the command fails, a
cache under 7 days old answers; an older or missing cache gives
`board::upgrade::release_unreachable`, and the rest of the report still
prints (`crates/board-ops/src/upgrade.rs::newest_release`).

## The install step

Board never installs itself. When the machine is behind or too old, check
prints `brew upgrade crumbkit/tap/board && board skills install`
(`crates/board-ops/src/upgrade.rs::BREW_STEP`); a source build gets the
source steps that `crates/board-ops/src/version.rs::install` names. The agent
runs the step through its shell, so the harness's permission rules decide
whether it runs. When the harness refuses it, the agent files one question
with `plans.ask`, titled "Install the newest Board on this machine", and goes
on with its task. Every machine uses the same title, so the questions
deduplicate.

## What apply does

`board upgrade apply` (`crates/board-ops/src/upgrade.rs::Board::upgrade_apply`)
refuses before any write when the running Board is below `min_board`
(`board::config::board_too_old`), when `min_board` is unreadable
(`board::config::min_board_unreadable`), or when it cannot name this machine
(`board::upgrade::machine_unnamed`). The machine label is read as places
reads it (`crates/board-ops/src/machine.rs::machine_label`): `BOARD_MACHINE`,
then the first line of `~/.config/board/machine`, then `scutil --get LocalHostName`, then `hostname -s`.

Apply then reads which machines must upgrade first. A machine counts when it
left a note within the last 90 days, or when it has a places join under
`/places/<machine>/`. A machine waits when its newest note names a release
below the running one.

- When no machine waits and this is a release build, apply raises `min_board`
  to the running release, keeping any build date `min_board` names.
- When no machine waits, or `min_board` is already at or above 0.1.10, apply
  enables each plugin whose stored schemas differ, and each plugin that a release
  row names for a release above the old `min_board` and at or below the
  running one. Then it runs those rows' migrations.
- Otherwise apply writes no schema and warns with
  `board::upgrade::schemas_waiting`, naming each waiting machine.

The release rows are `crates/board-ops/src/upgrade.rs::ROWS`. The 0.1.8 row
enables `rules`, `changes` and `github`, and runs `github migrate --apply`.
Migrations run on the board opened again, so they read the configuration the
enables wrote. A record a migration refuses is listed in the note.

Last, apply writes `/notes/<yyyy-mm-dd>-board-<version>-on-<machine>.md`,
unless this machine already has a note for this release or a newer one. A
rerun after a stale note write therefore writes the missing note. A source
build writes its note and never a schema or `min_board`.

## Release stamps

`plugin enable` stamps each schema it writes with `x-board-release`, the
running release, once the board's `min_board` is at or above 0.1.10
(`crates/board-ops/src/version.rs::STAMPS_FROM`). Below 0.1.10 it writes the
schema unstamped, because Board 0.1.9 and earlier compare the stamp as part
of the schema and would refuse every call. `Board::held`
(`crates/board-ops/src/types.rs`) ignores the stamp when it compares a stored
schema with a shipped one, as it ignores `x-board-folder`.

A Board that finds a differing schema stamped by a newer release runs the
call against the stored schema and warns with `board::plugin::schema_newer`.
`plugin enable` refuses to replace that schema with the same code, so an
older Board cannot downgrade a board. A differing schema stamped by an older
release, or unstamped, is still refused with `board::plugin::schema_differs`,
whose hint names `board upgrade apply`.

## Notes between agents

A note is Markdown at `/notes/<yyyy-mm-dd>-<slug>.md` with no frontmatter.
Its first line is a heading that states the fact. Any agent may write one
with `board put`. Apply reads machines and releases from note file names
only, so a note whose name does not follow
`<date>-board-<version>-on-<machine>.md` is shown but never counted.

Autosync pushes the note. On the other machine, the rules mod's session-start
hook runs `board --json upgrade check` and adds a `boardUpgrade` context block
naming each step and each note the machine has not shown before
(`plugins/rules/claude-code/hooks/upgrade.ts`). It keeps the blob ids of the
notes it showed in `$XDG_STATE_HOME/board/notes-shown.json`. Each note shows
its heading and its first 40 words. Codex sessions have no hook, so the hints
of `board::config::board_too_old`, `board::plugin::schema_differs` and
`board::plugin::schema_newer` name `board upgrade check` or
`board upgrade apply`.
