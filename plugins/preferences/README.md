# preferences

A Board plugin that keeps the owner's preferences as typed Markdown records
in any board, each with the conditions under which it applies and the
preference it refines. A session starts with the preferences that apply to
its board, and an agent records a correction as a new or replaced
preference.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable preferences

This writes the schema it ships to `.board/types/preferences/`. The mod in
`claude-code/` puts the block in each Claude Code session; it is installed
on its own (docs/plugins/claude-code/preferences/README.md).

## Records

`preferences/preference/v1` is the frontmatter of a Markdown file at
`/preferences/<name>.md`, whose body is the preference's full text:

```markdown
---
$type: preferences/preference/v1
name: no-drafts-in-board
description: "Never hand the owner a draft pull request of Board; mark it ready once CI is green."
date: 2026-11-29
when:
  repo: ["crumbkit/board"]
refines: "/preferences/no-drafts.md"
priority: high
roles: ["lead"]
---

The full text: the rule, why the owner wants it, and how to apply it.
```

- `name` equals the file's stem.
- `description` is the rule in one line of at most 500 characters.
- `date` is the day the owner stated or last changed it.
- `when` sets any of `board` (a board's id, as `board id show` prints it), `repo`
  (`owner/name`), `org` (an owner, lowercase) and `path` (a logical path
  prefix). Each takes one value or a list, and a list matches any of its
  values. Left out, the preference applies wherever its board is read.
- `refines` names the preference this one narrows. It sets every facet its
  parent sets, each to a subset, and at least one more narrowly.
- `priority: high` sorts it before the others.
- `roles` names the roles it binds, such as `lead`. A preference that sets
  roles is left out of a load that names none of them.

## Capabilities

- `load [--role <role>] [--max-count <n>] [--max-bytes <n>]` gives the
  session's `facets`, the block's `text`, the preferences it lists in
  `shown` and those it left out for its budgets in `left_out`, each with
  its `board`, `path`, `name`, `description` and `conflicts`. `skipped`
  lists the files in `/preferences` that are not typed preferences, with
  Board's code or `preferences::record::untyped`, and `unread` each board
  that could not be read, such as a personal board Board cannot find; the
  block names each such board and Board's code. It reads the board the call opened and the personal board. When no board
  holds or mounts the caller's directory, as when a session outside every
  board runs `board --personal preferences load`, or the board holds no
  id, the `board` facet is null and no preference that sets `when.board`
  applies. `facets.name` is the name the block shows for the board.
- `find --words <words>` lists at most 10 preferences of the session's
  board and the personal board that share words with `words`, each with
  its `score`, the share of words both hold.
- `write --name <slug> --description <rule> --text <body>` adds the
  preference to the board the call opened, or replaces the one of the same
  name, the one `--replaces` names, or the one on the same subject. The
  input sets `when` or `--everywhere`, so the writer chooses where it
  applies; a preference with neither is refused. `when`, `refines`,
  `priority` and `roles` go on stdin with the rest of the input. Left out,
  `refines`, `priority` and `roles` keep a replaced preference's own. `--new` adds it beside a
  preference on a near subject. It gives `path`, `name` and `replaced`.
  A preference whose name and rule share at least half their words with
  the new one is on the same subject; one that shares a fifth to a half is
  on a near subject. Every check runs before the one put.
- `migrate [--yes]` lists each untyped file of the board the call opened
  in `files`, with its legacy `scope` and what it `becomes`, and each file
  it cannot type in `refused`, with the reason in `why`. A file is refused
  when Board's own check of the rewritten file refuses it, or when it holds
  a line the standard layout has no place for, such as a comment, a blank
  line, an unknown key or a value over several lines; `why` gives that
  line's number, counting the opening `---` as line 1, and its text. With
  `--yes` it rewrites each file in the layout `write` renders for the same
  preference, keeping the file's own date and its body's text, in one bulk
  commit, or refuses and writes nothing when any file is refused. A scope
  that names the board becomes `when.board` with the board's id, and is
  refused when the board holds none. `typed` counts the files already
  typed, which it leaves.

## Codes

- `preferences::write::secret`: the description or text looks like it holds
  a credential.
- `preferences::write::near_duplicate`: a preference on a near subject
  exists; `near` names up to three. Pass `replaces` or `new`.
- `preferences::write::not_narrower`: the refinement does not narrow the
  preference it refines; the message says which facet.
- `preferences::write::multiline`: the description holds a line break.
- `preferences::write::replaces_and_new`: the input sets both.
- `preferences::write::where_unset`: the input sets neither `when` nor
  `everywhere`.
- `preferences::write::when_and_everywhere`: the input sets both.
- `preferences::refines::not_found`: no typed preference of the board is at
  `refines`.
- `preferences::replaces::not_found`: no typed preference of the board has
  the name `replaces` gives.
- `preferences::migrate::refused`: a file cannot be typed; `paths` names
  each, and nothing was written.
- `preferences::board::refused`: Board refused the plugin's query, get or
  put; `fields.code` holds Board's code, such as `board::put::stale` when
  the file changed since the call read it.
- `preferences::call::bad_input` and `preferences::call::unknown_capability`
  as for every built-in plugin.
