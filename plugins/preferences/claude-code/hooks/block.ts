import type { Loaded } from '../types'

// What the mod makes of `board --json call preferences.load`: the block
// Board wrote, a failure with Board's code, or nothing when no board holds
// the session's directory. Board writes the block's text and keeps its
// budgets; the mod adds only the text that says the call failed.

/** The context block's name. */
export const BLOCK = 'boardPreferences'

/** Board's code for a directory that no board holds, or a personal board it cannot find. */
export const NOT_FOUND = 'board::config::not_found'

/** Board's failure document on stdout, if it printed one. */
function failure(stdout: string): { code: string; message: string } | null {
  try {
    const value = JSON.parse(stdout) as { code?: unknown; message?: unknown }
    return typeof value.code === 'string' && typeof value.message === 'string' ? { code: value.code, message: value.message } : null
  } catch {
    return null
  }
}

/**
 * Reads one run of the call. A run that Board refused as `NOT_FOUND` is
 * `none`, so the mod can try the personal board next.
 */
export function parseLoad(exitCode: number, stdout: string, stderr: string): Loaded {
  if (exitCode === 0) {
    try {
      const output = (JSON.parse(stdout) as { data?: { output?: { text?: unknown; facets?: { name?: unknown; board?: unknown } } } })
        .data?.output
      if (typeof output?.text === 'string') {
        const text = (value: unknown) => (typeof value === 'string' ? value : null)
        return { kind: 'read', name: text(output.facets?.name), board: text(output.facets?.board), text: output.text }
      }
    } catch {
      // read as a failure below
    }
    return { kind: 'failed', code: 'unreadable', message: 'board printed no preferences.load output' }
  }
  const failed = failure(stdout)
  if (failed?.code === NOT_FOUND) return { kind: 'none' }
  if (failed !== null) return { kind: 'failed', ...failed }
  const said = (stderr.trim() || stdout.trim()).slice(0, 500)
  return { kind: 'failed', code: `exit ${exitCode}`, message: said === '' ? 'board printed nothing' : said }
}

/** The block's text, or null for no block. */
export function contextText(loaded: Loaded | null): string | null {
  if (loaded === null || loaded.kind === 'none') return null
  if (loaded.kind === 'read') return loaded.text.trimEnd()
  return (
    "The owner's preferences for this session did not load, because `board call preferences.load` failed with " +
    `${loaded.code}: ${loaded.message}\n\nRun \`board preferences load\` in this directory to read them.`
  )
}
