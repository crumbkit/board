# The band above the prompt

This file holds detail for docs/plugins/claude-code.md. It says what the
band above the Claude Code prompt shows and how mods draw it together.

The band is one row of badges, which wraps on a narrow terminal:

`[Waiting 8 · 5 blocking]`

A badge with nothing to show is left out. When every badge is left out, the
band draws nothing. While a survey holds the band, no mod draws in it.

## Badges

- **Waiting button**, from `board-plans`: `Waiting <total> · <blocking>
  blocking` from `board --json call plans.waiting`, or `Waiting <total>`
  when nothing blocks. On a Board whose plans plugin has no `waiting`
  capability, Board refuses the call with `board::plugin::no_capability`,
  and the button counts the open questions instead, as `Questions <n>`. The mod then stops
  asking for `waiting` until it loads again. The button opens the open
  questions pane. When the read of the count the button draws fails, the
  button turns red and reads `<count>: the last read failed`, or `Questions
  could not be read` when none has worked. The pane says why only for a
  failed `plans.open`; a failed `plans.waiting` is in the debug log.

## How the mods share the row

The mods share nothing but the band. Claude Code asks each plugin that hooks
`AbovePrompt` for a row of its own, names that plugin in `e.plugin`, and
stacks the rows. A mod's `ui.render` hook matches every plugin and draws its
part into the row of each Board mod, so every Board row holds the whole band.
Each mod also hooks `AbovePromptList`, the stacking step. Of the rows that
hold a band, a Box keyed `board-band`, it keeps the one with the most parts;
every other row passes unchanged. This needs Claude Code 2.1.325 or later,
the first to name the plugin.

Within a row, each hook reads the parts of the hooks beneath it from the
tree `next(e)` returns. A part is a Box keyed `band:<slot>`. The row is the
Box keyed `board-band`, the first child of the band's column. Each mod adds
its parts to that row, sorts the parts by key, puts a dim `|` between
sections, and returns the whole band. A line that is not a badge follows
the row. A tree beneath that is not a band, such as another plugin's, is
kept as a line after the row.

The plans mod draws the slot `b3-waiting`; the letter is the section. `board-plans` is the only Board mod that draws in the band, and its
`hooks/band.ts` holds this logic. A mod that draws in the band later keeps an
identical copy, because a mod installs alone, and the `mods` workflow fails
when a copy differs from the plans mod's. The plans mod's
`tests/band.test.ts` tests the logic.
