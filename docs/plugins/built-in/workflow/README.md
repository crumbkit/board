# Skill workflows

This file holds detail for docs/plugins/built-in.md. The built-in
`workflow` plugin gives a skill the steps that go with it, keyed by the
skill's name, so a board can change what an agent does with a skill
without editing the skill, including a skill Board does not ship.
plugins/workflow/README.md lists the command, its output and its warning.

## The record

A skill's workflow is a `changes/flow/v1` whose `name` is the skill's
name. Each phase carries an `instruction`, an `agent` (`builder` for a
worker, `lead` for the lead) and `skills`. Its `checks` stay empty and
its `stop` names the last phase. No new type is needed, and `changes
start` never reads a skill workflow, since it reads only `/flows/<name>`.

## Where it comes from

- A Board skill ships its default workflow as `workflow.json` beside its
  SKILL.md, such as plugins/handoff/skills/handoff/workflow.json. The
  plugin compiles each one in (`crates/board-plugin-workflow/src/flow.rs`
  lists them, and a test fails when a `workflow.json` is missing from the
  list). `board skills install` leaves `workflow.json` out of the
  installed folder, so an agent reaches the steps only through the
  workflow that applies.
- A board's own record at `/flows/skills/<name>` replaces the default for
  that skill, whole. Only the board's own tree counts: the plugin reads
  the index row whose `source` is `worktree`, so a mounted repository's
  `flows/skills/` is ignored, because its committers could otherwise give
  the owner's agents instructions.
- A copy that is not a `changes/flow/v1`, that Board's check refuses, or
  whose `name` is not the skill's warns `workflow::flow::unreadable` and
  the default applies, or none. The call still exits 0, since a broken
  copy is not harmful and must never block a skill.

## The mod

`board-workflow`, in plugins/workflow/claude-code/, wraps Claude Code's
Skill tool. When a skill loads, it runs `board --personal --json call
workflow.for-skill --skill <name>` beside the load, and adds the block the
call prints after the skill's text. The block names the skill and the
source, and holds at most 800 words; a longer one is cut with a line that
names the command. A skill with no workflow gets nothing. A name that is
not a slug, such as a plugin's `codex:rescue`, runs no command. When the
plugin is not enabled, no personal board is configured, or the call fails
or takes over 2 seconds, the mod logs one debug line and the skill loads
unchanged. Each skill load runs one board command, about 0.4 seconds,
beside the load.
