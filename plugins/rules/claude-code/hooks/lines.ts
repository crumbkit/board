// The lines that name a rule: the short line the session-start block and a
// later check's row print, and the full line an edit's row prints and the
// block prints for a rule with no path patterns and no usage.

import type { Rule } from '../types'

/** How many of a rule's path patterns its short line shows. */
const SHOWN_GLOBS = 5

/** Whether `path`, a glob of a stated rule or a file of a measured or version rule, lies in a mounted repository. */
const mounted = (path: unknown) => typeof path === 'string' && /^\/?repos\//.test(path)

/**
 * Whether `path` lies in one of the board's own record folders: outside
 * repos/ and naming JSON or Markdown, the files `board put` writes. This
 * reads only the path, so it holds only in a board that mounts repositories,
 * as the personal board does; a repository that is its own board keeps its
 * docs at its root, where the path alone cannot tell them from records.
 * Board's types would tell record folders exactly, once rules.check reports
 * that.
 */
const inRecords = (path: unknown) => typeof path === 'string' && !mounted(path) && /\.(json|md)$/.test(path)

/** Whether any of the lists of paths `lists` names a path in a mounted repository, which means the board mounts repositories. */
export const mountsRepositories = (lists: readonly unknown[]) => lists.some(list => Array.isArray(list) && list.some(mounted))

/**
 * `{ records: true }` when the board mounts repositories and `paths` names
 * at least one path, every one in a board record folder; nothing otherwise.
 */
export function onRecords(paths: unknown, mounts: boolean): { records?: true } {
  const listed = Array.isArray(paths) ? paths : []
  return mounts && listed.length > 0 && listed.every(inRecords) ? { records: true } : {}
}

/**
 * Whether the block and a later check's row give `c` in full. A rule with no
 * path patterns and no usage, such as one on commit messages or on files
 * outside the repository, may never be matched by an edit, so its
 * requirement would reach no one if the block left it out. A rule on board
 * record folders covers files that agents write with `board put` in a Bash
 * command, which the edit row never sees, so it is given in full too.
 */
export const inFull = (c: Rule) => c.records === true || ((c.paths ?? []).length === 0 && c.usage === undefined)

/** The rules in `rules` that the block or a later check's row gives in full, which count as told. */
export const toldInFull = (rules: readonly Rule[]) => rules.filter(inFull).map(c => c.rule)

/**
 * A rule's line in the session-start block and the row a later check
 * appends. A rule with path patterns or usage gets a short line: its path,
 * its path patterns or else its usage, and whether it is an obligation, with
 * the requirement left to rules.for-path, which the edit row and the block's
 * intro name. A rule that inFull names gets its full line.
 */
export function nameLine(c: Rule): string {
  if (inFull(c)) return line(c)
  const paths = c.paths ?? []
  const more = paths.length > SHOWN_GLOBS ? ` and ${paths.length - SHOWN_GLOBS} more` : ''
  const on = paths.length > 0 ? ` on ${paths.slice(0, SHOWN_GLOBS).join(', ')}${more}` : ''
  const usage = c.usage ? ` (now ${c.usage})` : ''
  return `- ${c.rule}${on}${usage}${c.kind === 'obligation' ? ' (obligation)' : ''}`
}

/** What the block and the row after a later check say of their lines and how to read a rule's requirement. */
export const HOW_TO_READ =
  'Each line names a rule, and the files it covers when the rule gives path patterns. A rule with neither path ' +
  "patterns nor usage, or one whose files all lie in the board's own record folders, which `board put` writes, gives " +
  'its requirement in full. Before you edit a file, run ' +
  '`board call rules.for-path --path <file>` in its directory to read the requirements on it, or `board get <rule>` ' +
  "to read one rule. An edit of a file a rule covers also adds that rule's requirement to this conversation."

/** A rule's line in a list, with an obligation's close line indented beneath it. */
export function line(c: Rule): string {
  const head = `- ${c.rule}: ${c.requirement}${c.usage ? ` (now ${c.usage})` : ''}${c.described ? ' (described)' : ''}`
  return c.close ? `${head}\n  ${c.close}` : head
}
