# workflow

A Board plugin that gives a skill the steps that go with it, keyed by the
skill's name: a board's own workflow at `/flows/skills/<name>`, else the
default a Board skill ships beside its SKILL.md. Its Claude Code mod, in
`claude-code/`, adds the steps to a session when the skill loads.
docs/plugins/built-in/workflow/README.md says why it works this way.

## Enabling

Board has the plugin built in, so nothing is installed:

    board plugin enable workflow

`board init --personal` enables it. The plugin ships no record type; a
workflow is a `changes/flow/v1`, so a board that writes its own copy also
enables `changes`.

## Reading a skill's workflow

    board workflow for-skill --skill handoff

prints the workflow that applies to the skill:

| Field | Holds |
| --- | --- |
| `skill` | The skill's name. |
| `source` | `/flows/skills/<name>` for the board's own copy, `shipped` for Board's default, or `none`. |
| `workflow` | The `changes/flow/v1` that applies, or null. |
| `text` | The block the mod adds: each warning's line, then the steps, numbered, each with its agent, and the source; null when there is nothing to say. |
| `words` | How many words `text` holds, warning lines included, which is what the mod counts against its cap of 800; null with no workflow. |
| `warnings` | Each warning below; left out when there is none. |

## Giving a skill this board's own steps

Edit the `workflow` that `--json` prints and write it back:

```bash
board --json workflow for-skill --skill handoff | jq '.data.output.workflow' > handoff.json
# edit handoff.json: keep "name": "handoff", change each phase's instruction
board put /flows/skills/handoff < handoff.json
```

The copy replaces the default whole. Its `name` must be the skill's name
and its phases' `checks` stay empty. A copy works for any skill name, but
only the board's own tree counts: a copy in a mounted repository is
ignored.

## Warnings

Each warning leaves the call's exit code at 0, and the mod adds its line
to the block.

- `workflow::flow::unreadable`: the board's copy is not a `changes/flow/v1`,
  Board's check refuses it, or its `name` is not the skill's. The default
  applies, or none. Run `board check /flows/skills/<name>` and fix the copy.
- `workflow::flow::unreadable` also names a record at
  `/flows/skills/<name>.json`, which `board put` stores as
  `flows/skills/<name>.json.json` and Board never reads. Write the copy
  with `board put /flows/skills/<name>` and remove the other with
  `board rm /flows/skills/<name>.json`.
- `workflow::block::near_limit`: the block holds more than 680 words, 85%
  of the 800 the mod adds to a session, counting every warning line
  including this one.
- `workflow::block::over_limit`: the block holds more than 800 words,
  warning lines included, so the mod cuts it and adds a line naming the
  command that prints it all. Steps under 800 words can reach this once a
  warning line is added.

For either block warning, shorten the phases' instructions, or move their
detail into the skill, then check `words` again.

## The mod

`board-workflow` runs `board --personal --json call workflow.for-skill`
when the Skill tool loads a skill, and adds the block to the skill's
result, at most 800 words with the cut line included. It adds nothing for a
skill with no workflow, and logs one debug line when the call fails.
Install it with `claude plugin install board-workflow@board`.

The mod waits at most 2 seconds for the call; past that the skill loads
without its workflow. It shows a line in the session when the call takes
over 1.5 seconds, and when it runs out of time. When you see either line:

1. Run `board timing check`. If the board's hot commands are over budget
   too, follow what its report says.
2. If the call alone is slow, raise `TIMEOUT_MS` in
   claude-code/hooks/register.ts, and `SLOW_MS` with it, and reinstall the
   mod; a skill's result then waits longer for its workflow.
