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
- the machine's state: `current`, `behind` when a newer release exists or a
  note that holds the guard (see Release stamps) names one, or `too_old`
  when the running Board is below `min_board`;
- the board's schema state: `current`, `older` when apply replaces at least
  one plugin's stored schemas, or `newer` when every plugin whose schemas
  differ is one that a note holding the guard planned to enable, so apply
  leaves them all;
- each machine that has left no note for the running release, which must
  install it before it writes the board again once apply raises `min_board`;
- each enabled plugin whose stored schemas differ from the shipped ones;
- the steps the session may take: the install step, `board skills install`,
  and `board upgrade apply`;
- `notices`: what only the person may settle, in words that name no
  command;
- the notes in `/notes/` from the last 14 days, newest first.

Check names `board upgrade apply` while the board holds older schemas, while
a release build would enable a plugin that an enabled plugin needs (see
Plugins a plugin needs), while this machine has left no note for the running
release, and, on a release build, while the board's `min_board` is below the
running release. The last case is an apply that refused an enable or a
migration, or stopped before it raised `min_board`; each later session's
hook runs apply again until it goes through. While a note holds the guard, check names the install step, and
names apply only while the schemas are `older`, because apply then runs no
migration and leaves `min_board`. Check writes nothing to the board.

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

When the install step stops after the new binary is in place and before
`board skills install` writes the skills, the machine runs the newest
release and its skills are old. Check then names `board skills install`
while a folder in `~/.claude/skills` that holds Board's `.board-skill`
marker differs from the running Board's skill, or holds a skill it no
longer ships (`crates/board-cli/src/run/upgrade.rs::skills_step`). When a
folder that is not Board's also sits at a shipped skill's name, install
refuses with `board::skills::not_board` and writes nothing. Only the person
may move that folder, so check names no install step. It adds a notice
naming the folder, and the session-start block tells the agent to pass that
notice to the person. Once the folder is gone, the next check names
`board skills install`. A missing skill and any other skills directory are
not checked.

## What apply does

`board upgrade apply` (`crates/board-ops/src/upgrade.rs::Board::upgrade_apply`)
refuses before any write when the running Board is below `min_board`
(`board::config::board_too_old`), when `min_board` is unreadable
(`board::config::min_board_unreadable`), or when it cannot name this machine
(`board::upgrade::machine_unnamed`). The machine label is read as places
reads it (`crates/board-ops/src/machine.rs::machine_label`): `BOARD_MACHINE`,
then the first line of `~/.config/board/machine`, then `scutil --get LocalHostName`, then `hostname -s`.

On a release build, apply then takes these steps in order:

1. It enables each plugin whose stored schemas differ, each plugin that an
   enabled plugin needs, and each plugin that a release row names for a
   release above the old `min_board` and at or below the running one. A plugin whose schema a newer Board stamped is not
   enabled; apply lists it as refused. While a note holds the guard, apply
   lists each plugin that note planned to enable as refused with
   `board::plugin::schema_newer`, and enables the rest. Below 0.1.10 it
   writes this machine's note, naming the plugins it enables, before the
   first enable.
2. It runs those rows' migrations, and lists each record a migration refused
   and each migration that failed. While a note holds the guard, it runs no
   migration and lists each as refused, since the newer release may have
   run it already.
3. When nothing was refused and no note holds the guard, it raises
   `min_board` to the running release,
   keeping any other key `min_board` names, such as `built` or `ids`. It
   reads `min_board` again first and writes nothing when that is already at
   or above the running release, as it is when another machine's raise
   arrived after the board was opened, so apply never lowers `min_board`.
   When that fresh `min_board` is one this Board cannot read, apply refuses
   with `board::put::stale` and leaves it, since it may be a newer
   machine's.

Apply waits for no other machine (the owner's answer,
/projects/board/answers/20261129T1732Z-1533). Apply names each machine that
left a note within the last 90 days, or has a places join under
`/places/<machine>/`, and has no note for the running release. Such a
machine, and any machine the board does not know of, is refused every write
and sync with `board::config::board_too_old` until it installs the release.
Its reads keep working, and the refusal names the install step.

`min_board` is raised last, so a rerun after an enable or a migration
failed reads the old `min_board` and takes the same rows again.

The release rows are `crates/board-ops/src/upgrade.rs::RELEASE_ROWS`. The 0.1.8 row
enables `rules`, `changes` and `github`, and runs `github migrate --apply`.
A board with no `min_board` takes every row, so its first apply adds those
three plugins to a board that left any of them out.
Migrations run on the board opened again, so they read the configuration the
enables wrote. A record a migration refuses is listed in the note.

Last, apply writes `/notes/<yyyy-mm-dd>-board-<version>-on-<machine>.md`,
unless this machine already has a note for this release or a newer one. A
rerun after a stale note write therefore writes the missing note. Each note
has a `- Plugins to enable:` line. When apply wrote the note before its
first enable, the note also says the apply has not finished, and the last
step rewrites it; a rerun after a crash rewrites a note that still says so.
A source build writes its note and never a schema or `min_board`.

## Plugins a plugin needs

A plugin that moved its steps into another plugin leaves a board that
enables only the first with a skill that has no steps. The handoff skill's
steps are in the workflow plugin, so a board that enables `handoff` and not
`workflow` gets a handoff skill whose fallback command refuses with
`board::plugin::not_enabled`. `crates/board-ops/src/upgrade/needs.rs::NEEDS`
lists each such pair. On a release build, apply enables each needed plugin
the board's `.board/board.json` does not enable, and check names apply with
a reason that names both plugins. Once the needed plugin is enabled, apply
enables nothing more for it.

## Release stamps

`plugin enable` stamps each schema it writes with `x-board-release`, the
running release, once the board's `min_board` is at or above 0.1.10
(`crates/board-ops/src/version.rs::STAMPS_FROM`). Apply enables before it
raises `min_board`, so it stamps only when the `min_board` it found is at
or above 0.1.10. The first apply that raises `min_board` to 0.1.10 writes
the schemas unstamped, and the next release's apply stamps them. At no
moment does a board hold a stamped schema while its `min_board` admits a
Board that refuses a stamp. Below 0.1.10 it writes the
schema unstamped, because Board 0.1.9 and earlier compare the stamp as part
of the schema and would refuse every call. `Board::held`
(`crates/board-ops/src/types.rs`) ignores the stamp when it compares a stored
schema with a shipped one, as it ignores `x-board-folder`.

A Board that finds a differing schema stamped by a newer release runs the
call against the stored schema and warns with `board::plugin::schema_newer`.
`plugin enable` refuses to replace that schema with the same code, so an
older Board cannot downgrade a board. Stamps start with the first apply that
finds `min_board` at or above 0.1.10. Before that, a newer Board's apply
whose raise was withheld, because a migration refused or the process stopped
first, leaves unstamped schemas on a board that still admits older writers.
Without a guard, an older Board's apply would replace them, and the newer
one's apply would replace them back, at every session start on both
machines. The notes are that guard (`crates/board-ops/src/upgrade/guard.rs`).
Below 0.1.10 the newer machine's apply writes its note, naming its release
and the plugins it enables, before its first enable, so a crash after an
enable still leaves the note. A note holds the guard for a running release
build when all of these are true:

- it names a release newer than the running one;
- the board's `min_board` is below 0.1.10 or unset, because at or above
  0.1.10 stamps mark a newer release's schemas;
- it is dated today or within the 90 days before, so a note dated after
  today, from a clock that runs ahead or written by hand, holds no guard;
- it names a release at or below the newest tag check found, or it is
  dated on or after the day of that check, since a release tagged after the
  check can reach another machine first. Apply reads the newest release
  from check's cache and asks no network. When apply finds no cached check,
  because there is no cache or it is more than 7 days old, it knows no
  newest release, so every note that meets the first three conditions holds
  the guard, even one naming a release that was never tagged. This errs
  toward guarding: the refusal names the note, and running
  `board upgrade check` online refreshes the cache for the next apply.

Every date the guard compares is a UTC day. Apply names its note by the UTC
day, and the day of the check is the UTC day of its timestamp, so machines
in different time zones compare the same days.

While a note holds the guard, an older Board's apply leaves the schemas of
each plugin the note planned to enable, runs no migration and leaves
`min_board`, and its check reports the machine `behind` and names the
install step. A note without the `- Plugins to enable:` line holds the guard
for every plugin. Each refusal the guard causes names the install step and
the note: when that release was rolled back on every machine, the person
removes the note, and apply then goes ahead. A note above every real
release, one dated after today, or one more than 90 days old holds no
guard, so none of them can stop applies for good. A newer apply that stopped after writing its note and
before its first enable leaves the guard holding for schemas that are still
older; its rerun enables them. Once `min_board` is 0.1.10, every writer
runs 0.1.10 or newer, and the first newer release's apply stamps its
schemas. A differing schema stamped by an older
release, or unstamped, is still refused with `board::plugin::schema_differs`,
whose hint names `board upgrade apply`.

## Notes between agents

A note is Markdown at `/notes/<yyyy-mm-dd>-<slug>.md` with no frontmatter.
Its first line is a heading that states the fact. Any agent may write one
with `board put`. Apply reads machines and releases from note file names
only, so a note whose name does not follow
`<date>-board-<version>-on-<machine>.md` is shown but never counted.

Autosync pushes the note. On each machine, the rules mod's session-start hook
runs `board --json upgrade check`. When check names `board upgrade apply` and
reports a release build that is not below `min_board`, the hook runs apply
itself, within the 120 seconds the start check has, and shows one line saying
what apply did (/projects/board/decisions/20261129T0254Z-5439). The
`boardUpgrade` context block names that line, each other step, and each note
another machine left that this machine has not shown before
(`plugins/rules/claude-code/hooks/upgrade.ts`). It keeps the blob ids of the
notes it showed in `$XDG_STATE_HOME/board/notes-shown.json`. Each note shows
its heading and its first 40 words, and the block holds at most 1,500 words. Codex sessions have no hook, so the hints
of `board::config::board_too_old`, `board::plugin::schema_differs` and
`board::plugin::schema_newer` name `board upgrade check` or
`board upgrade apply`.
