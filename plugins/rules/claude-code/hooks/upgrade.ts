// What `board upgrade check --json` answered, and the block a session reads
// from it: each step the session may take, and each recent note in /notes/
// that this machine has not shown before. Pure functions, so the tests can
// pin every word.

/** The name of the context block the session's first message carries. */
export const UPGRADE_BLOCK = 'boardUpgrade'

/** The most words of a note's text the block shows; the rest is a `board get` away. */
const NOTE_WORDS = 40

/** A step `upgrade check` says the session may take, and why. */
export type Step = { command: string; why: string }

/** A note `upgrade check` listed: its path, blob, date and text. */
export type Note = { path: string; blob: string; date: string; text: string }

/** What the mod read from `upgrade check`: its steps and notes, or why it read nothing. */
export type Upgrade = { kind: 'read'; steps: Step[]; notes: Note[] } | { kind: 'failed'; code: string; message: string }

function record(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : null
}

function strings<T extends string>(value: unknown, keys: readonly T[]): Record<T, string> | null {
  const read = record(value)
  if (read === null) return null
  const out = {} as Record<T, string>
  for (const key of keys) {
    const field = read[key]
    if (typeof field !== 'string') return null
    out[key] = field
  }
  return out
}

/** Reads `upgrade check --json`'s stdout; a refusal or an unreadable report is `failed`, with its code. */
export function parseUpgrade(exitCode: number, stdout: string): Upgrade {
  let report: Record<string, unknown> | null = null
  try {
    report = record(JSON.parse(stdout))
  } catch {
    report = null
  }
  const data = record(report?.data)
  if (exitCode === 0 && report?.schema === 'board/upgrade-check-report/v1' && data !== null) {
    const list = (value: unknown) => (Array.isArray(value) ? value : [])
    const steps = list(data.steps).flatMap(step => {
      const read = strings(step, ['command', 'why'] as const)
      return read === null ? [] : [read]
    })
    const notes = list(data.notes).flatMap(note => {
      const read = strings(note, ['path', 'blob', 'date', 'text'] as const)
      return read === null ? [] : [read]
    })
    return { kind: 'read', steps, notes }
  }
  const failed = record(list0(report?.failures)) ?? report
  const code = typeof failed?.code === 'string' ? failed.code : `exit ${exitCode}`
  const message = typeof failed?.message === 'string' ? failed.message : stdout.trim().slice(0, 300) || 'board printed nothing'
  return { kind: 'failed', code, message }
}

function list0(value: unknown): unknown {
  return Array.isArray(value) ? value[0] : undefined
}

/** The notes of `upgrade` that `shown`, the blobs this machine showed before, does not hold. */
export function unshown(upgrade: Upgrade, shown: readonly string[]): Note[] {
  if (upgrade.kind !== 'read') return []
  const seen = new Set(shown)
  return upgrade.notes.filter(note => !seen.has(note.blob))
}

/** A note's first line and the first words of the rest. */
function noteLine(note: Note): string {
  const [heading = '', ...rest] = note.text.split('\n')
  const words = rest.join(' ').split(/\s+/).filter(word => word !== '')
  const body = words.slice(0, NOTE_WORDS).join(' ')
  const more = words.length > NOTE_WORDS ? ` ... (\`board get ${note.path}\` prints the rest)` : ''
  const title = heading.replace(/^#+\s*/, '').trim()
  return `- ${note.path}: ${title}${body === '' ? '' : `. ${body}`}${more}`
}

/**
 * The block naming each step and each note in `notes`; null when there is
 * neither. A check that failed names its code, so the session knows the
 * upgrade state is unknown.
 */
export function upgradeText(upgrade: Upgrade, notes: Note[]): string | null {
  if (upgrade.kind === 'failed') {
    return `\`board upgrade check\` failed with ${upgrade.code}, so whether Board or this board needs an upgrade is unknown: ${upgrade.message}`
  }
  if (upgrade.steps.length === 0 && notes.length === 0) return null
  const lines: string[] = []
  if (upgrade.steps.length > 0) {
    lines.push(
      'A Board upgrade is waiting. Run each step below through your shell. When the harness refuses one, file one question with `board call plans.ask` titled "Install the newest Board on this machine", and go on with your task.',
    )
    for (const step of upgrade.steps) lines.push(`- \`${step.command}\`: ${step.why}`)
  }
  if (notes.length > 0) {
    lines.push('Agents on other machines left these notes since this machine last showed one:')
    for (const note of notes) lines.push(noteLine(note))
  }
  return lines.join('\n')
}
