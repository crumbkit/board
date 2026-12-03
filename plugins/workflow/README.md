# workflow

A Board plugin that gives a skill the steps that go with it, keyed by the
skill's name: a board's own workflow at `/flows/skills/<name>`, else the
default a Board skill ships beside its SKILL.md. A board changes what an
agent does with a skill this way without editing the skill, including a
skill Board does not ship. Its Claude Code mod, in `claude-code/`, adds the
steps to a session when the skill loads.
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
| `text` | The block the mod adds: the steps, numbered, each with its agent, and the source; null when there is nothing to say. |
| `warning` | Set when the board's copy was passed over. |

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

## Warning

- `workflow::flow::unreadable`: the board's copy is not a `changes/flow/v1`,
  Board's check refuses it, or its `name` is not the skill's. The default
  applies, or none, and the call exits 0. Run `board check
  /flows/skills/<name>` and fix the copy. The mod adds the warning's line
  to its block.

## The mod

`board-workflow` runs `board --personal --json call workflow.for-skill`
when the Skill tool loads a skill, and adds the block to the skill's
result, at most 800 words. It adds nothing for a skill with no workflow,
and logs one debug line when the call fails or takes over 2 seconds.
Install it with `claude plugin install board-workflow@board`.
