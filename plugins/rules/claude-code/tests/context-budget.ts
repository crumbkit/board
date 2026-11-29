// lint.toml's [mod_context] budget for the block a mod adds to a session's
// context. A mod's tests cannot read lint.toml, so each mod that adds a block
// keeps this file, and `cargo xtask lint` fails when a copy differs from
// another or sets other numbers than lint.toml. Change lint.toml and every
// copy together, in a change that says why.

/** The most words a block's fixed text may hold. */
export const MAX_WORDS = 400
/** The most words each item a block lists may add. */
export const PER_ITEM_WORDS = 60

/** How many items a block is measured with. */
export const ITEMS = 5

/** Whitespace-separated words, as `cargo xtask lint` counts them; no block has none. */
export const words = (text: string | null) => (text === null ? 0 : text.split(/\s+/).filter(word => word !== '').length)

/** A block's fixed text and the words each of its items adds, first item first. */
export type Measured = { fixed: number; items: number[] }

/**
 * Measures `render`, which gives the block that lists the fixture's items
 * at the indexes it is given, in order. Each item adds the words the block
 * with all ITEMS items holds beyond the block without that item, and the
 * fixed text is what the full block holds beyond its items.
 */
export function measure(render: (items: number[]) => string | null): Measured {
  const all = Array.from({ length: ITEMS }, (_, index) => index)
  const total = words(render(all))
  const items = all.map(item => total - words(render(all.filter(index => index !== item))))
  return { fixed: total - items.reduce((sum, added) => sum + added, 0), items }
}

/** What is over budget in `measured`, with what to do about it, or `null`. */
export function overBudget(measured: Measured): string | null {
  const over: string[] = []
  if (measured.fixed > MAX_WORDS) {
    over.push(`the fixed text holds ${measured.fixed} words, over mod_context.max_words = ${MAX_WORDS}`)
  }
  measured.items.forEach((added, index) => {
    if (added > PER_ITEM_WORDS) {
      over.push(`item ${index + 1} adds ${added} words, over mod_context.per_item_words = ${PER_ITEM_WORDS}`)
    }
  })
  if (over.length === 0) return null
  return (
    `${over.join('; ')}. Move detail behind a command the agent runs when it needs it, ` +
    'or raise the budget in lint.toml and tests/context-budget.ts in a change that says why.'
  )
}
