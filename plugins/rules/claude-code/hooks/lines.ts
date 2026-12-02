// The lines that name a rule: the short line the session-start block and a
// later check's row print, and the full line an edit's row prints.

import type { Rule } from '../types'

/** How many of a rule's path patterns its short line shows. */
const SHOWN_GLOBS = 5

/**
 * A rule's short line in the session-start block and the row a later check
 * appends: its path, its path patterns or else its usage, and whether it is
 * an obligation. The requirement is left to rules.for-path, which the edit
 * row and the block's intro name.
 */
export function nameLine(c: Rule): string {
  const paths = c.paths ?? []
  const more = paths.length > SHOWN_GLOBS ? ` and ${paths.length - SHOWN_GLOBS} more` : ''
  const on = paths.length > 0 ? ` on ${paths.slice(0, SHOWN_GLOBS).join(', ')}${more}` : ''
  const usage = c.usage ? ` (now ${c.usage})` : ''
  return `- ${c.rule}${on}${usage}${c.kind === 'obligation' ? ' (obligation)' : ''}`
}

/** What the block and the row after a later check say of their lines and how to read a rule's requirement. */
export const HOW_TO_READ =
  'Each line names a rule, and the files it covers when the rule gives path patterns. Before you edit a file, run ' +
  '`board call rules.for-path --path <file>` in its directory to read the requirements on it, or `board get <rule>` ' +
  "to read one rule. An edit of a file a rule covers also adds that rule's requirement to this conversation."

/** A rule's line in a list, with an obligation's close line indented beneath it. */
export function line(c: Rule): string {
  const head = `- ${c.rule}: ${c.requirement}${c.usage ? ` (now ${c.usage})` : ''}${c.described ? ' (described)' : ''}`
  return c.close ? `${head}\n  ${c.close}` : head
}
