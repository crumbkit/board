// What the mod makes of `board --personal --json call workflow.for-skill`:
// the block Board wrote for the skill, or why there is none. Board writes
// the block's text; the mod only caps it.

/** The most words the block adds to a skill's result, the cut line included. workflow.for-skill warns past 85% of it (crates/board-plugin-workflow, BLOCK_WORDS). */
export const MAX_WORDS = 800

/** A skill name the workflow plugin reads: a slug, so no plugin-namespaced name such as `codex:rescue`. */
export const SKILL = /^[a-z0-9]+(-[a-z0-9]+)*$/

/** What one run of the call gave: the block, no workflow for the skill, or a failure to log. */
export type Answer =
  | { kind: 'block'; text: string }
  | { kind: 'none' }
  | { kind: 'failed'; why: string; late?: true }

/** Reads one run of the call. */
export function parseAnswer(exitCode: number, stdout: string, stderr: string): Answer {
  if (exitCode === 0) {
    try {
      const output = (JSON.parse(stdout) as { data?: { output?: { text?: unknown } } }).data?.output
      if (output !== undefined && typeof output.text === 'string') return { kind: 'block', text: output.text }
      if (output !== undefined && output.text === null) return { kind: 'none' }
    } catch {
      // read as a failure below
    }
    return { kind: 'failed', why: 'board printed no workflow.for-skill output' }
  }
  try {
    const failure = JSON.parse(stdout) as { code?: unknown; message?: unknown }
    if (typeof failure.code === 'string') return { kind: 'failed', why: `${failure.code}: ${String(failure.message)}` }
  } catch {
    // read below
  }
  const said = (stderr.trim() || stdout.trim()).slice(0, 500)
  return { kind: 'failed', why: said === '' ? `exit ${exitCode}` : said }
}

/** `text` cut so that it and its last line, which names the command that prints the rest, hold at most MAX_WORDS words. */
export function capped(skill: string, text: string): string {
  const words = text.split(/\s+/).filter(word => word !== '')
  if (words.length <= MAX_WORDS) return text.trimEnd()
  const note =
    `… The workflow was cut to fit ${MAX_WORDS} words; \`board workflow for-skill --skill ${skill}\` prints all of it.`
  const kept = MAX_WORDS - note.split(/\s+/).length
  return `${words.slice(0, kept).join(' ')}\n\n${note}`
}
