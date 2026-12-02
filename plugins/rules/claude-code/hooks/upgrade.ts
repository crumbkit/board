// What `board upgrade check --json` answered, and the block a session reads
// from it: each step the session may take, and each recent note in /notes/
// that this machine has not shown before. Pure functions, so the tests can
// pin every word.

import type { Applied, Note, Upgrade } from '../types'

/** The name of the context block the session's first message carries. */
export const UPGRADE_BLOCK = 'boardUpgrade'

/** The most words of a note's text the block shows; the rest is a `board get` away. */
const NOTE_WORDS = 40

/** The most words the whole block holds; the notes past it are counted, not shown. */
export const BLOCK_WORDS = 1500

/** The step `board upgrade check` names when apply has something to do. */
const APPLY_STEP = 'board upgrade apply'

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
    // A report that does not say it is a release build counts as a source
    // build, so the hook never runs apply on it.
    const source = data.source !== false
    const machine = typeof data.machine === 'string' ? data.machine : null
    const state = typeof data.state === 'string' ? data.state : 'current'
    const notices = list(data.notices).filter((notice): notice is string => typeof notice === 'string')
    return { kind: 'read', steps, notices, notes, source, machine, state }
  }
  return failure(exitCode, stdout, report)
}

function list0(value: unknown): unknown {
  return Array.isArray(value) ? value[0] : undefined
}

/** The failure a refusal or an unreadable report names. */
function failure(exitCode: number, stdout: string, report: Record<string, unknown> | null) {
  const failed = record(list0(report?.failures)) ?? report
  const code = typeof failed?.code === 'string' ? failed.code : `exit ${exitCode}`
  const message = typeof failed?.message === 'string' ? failed.message : stdout.trim().slice(0, 300) || 'board printed nothing'
  return { kind: 'failed' as const, code, message }
}

/**
 * Whether the session-start hook runs `board upgrade apply`: check names it
 * as a step, the running Board is a release build that check reported as
 * one, and it is not below `min_board`.
 */
export function shouldApply(upgrade: Upgrade): boolean {
  return upgrade.kind === 'read' && !upgrade.source && upgrade.state !== 'too_old' && upgrade.steps.some(step => step.command === APPLY_STEP)
}

/** Reads `upgrade apply --json`'s stdout; a refusal or an unreadable report is `failed`, with its code. */
export function parseApplied(exitCode: number, stdout: string): Applied {
  let report: Record<string, unknown> | null = null
  try {
    report = record(JSON.parse(stdout))
  } catch {
    report = null
  }
  const data = record(report?.data)
  if (exitCode !== 0 || report?.schema !== 'board/upgrade-apply-report/v1' || data === null) return failure(exitCode, stdout, report)
  const texts = (value: unknown) => (Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : [])
  const text = (value: unknown) => (typeof value === 'string' ? value : null)
  return {
    kind: 'applied',
    raised: text(data.raised),
    enabled: texts(data.enabled),
    migrated: texts(data.migrated),
    refused: texts(data.refused),
    note: text(data.note),
    waiting: texts(data.waiting),
  }
}

/** One line saying what the hook's apply did, or the code it failed with. */
export function appliedLine(applied: Applied): string {
  if (applied.kind === 'failed') return `\`board upgrade apply\` ran at session start and failed with ${applied.code}: ${applied.message}`
  const did: string[] = []
  if (applied.raised !== null) did.push(`raised min_board to ${applied.raised}`)
  if (applied.enabled.length > 0) did.push(`enabled ${applied.enabled.join(', ')}`)
  if (applied.migrated.length > 0) did.push(`ran ${applied.migrated.join(', ')}`)
  if (applied.refused.length > 0) did.push(`refused ${applied.refused.join('; ')}`)
  if (applied.note !== null) did.push(`wrote ${applied.note}`)
  if (applied.waiting.length > 0) did.push(`${applied.waiting.join(', ')} must install this release before writing the board again`)
  return `\`board upgrade apply\` ran at session start: ${did.length === 0 ? 'nothing to apply' : did.join('; ')}.`
}

/**
 * The notes of `upgrade` that `shown`, the blobs this machine showed before,
 * does not hold, leaving out the notes this machine wrote itself.
 */
export function unshown(upgrade: Upgrade, shown: readonly string[]): Note[] {
  if (upgrade.kind !== 'read') return []
  const seen = new Set(shown)
  const own = upgrade.machine === null ? null : `-on-${upgrade.machine}.md`
  return upgrade.notes.filter(note => !seen.has(note.blob) && (own === null || !note.path.endsWith(own)))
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
 * The block naming each step, each notice for the person and each note in `notes`, and the line of the
 * hook's `applied` when it ran apply, with the notes it shows; null when
 * there is none of them. A check that failed names its code, so the
 * session knows the upgrade state is unknown. The block holds at most
 * BLOCK_WORDS words; the notes past that are counted, and are not among
 * the notes it shows, so they show in a later session.
 */
export function upgradeBlock(upgrade: Upgrade, notes: Note[], applied: Applied | null = null): { text: string; shown: Note[] } | null {
  if (upgrade.kind === 'failed') {
    return {
      text: `\`board upgrade check\` failed with ${upgrade.code}, so whether Board or this board needs an upgrade is unknown: ${upgrade.message}`,
      shown: [],
    }
  }
  const steps = applied === null ? upgrade.steps : upgrade.steps.filter(step => step.command !== APPLY_STEP)
  if (steps.length === 0 && upgrade.notices.length === 0 && notes.length === 0 && applied === null) return null
  const lines: string[] = []
  const shown: Note[] = []
  if (applied !== null) lines.push(appliedLine(applied))
  if (steps.length > 0) {
    lines.push(
      'A Board upgrade is waiting. Run each step below through your shell. When the harness refuses one, file one question with `board call plans.ask` titled "Install the newest Board on this machine", and go on with your task.',
    )
    for (const step of steps) lines.push(`- \`${step.command}\`: ${step.why}`)
  }
  // A notice is for the person to settle, so the block names no step for it.
  for (const notice of upgrade.notices) lines.push(`Tell the person: ${notice}`)
  if (notes.length > 0) {
    lines.push('Agents on other machines left these notes since this machine last showed one:')
    const count = (text: string) => text.split(/\s+/).filter(word => word !== '').length
    // Room for the line that counts the notes left out.
    let used = count(lines.join(' ')) + 12
    for (const note of notes) {
      const line = noteLine(note)
      if (used + count(line) > BLOCK_WORDS) break
      lines.push(line)
      used += count(line)
      shown.push(note)
    }
    const left = notes.length - shown.length
    if (left > 0) lines.push(`- ${left} more ${left === 1 ? 'note' : 'notes'} left out; \`board upgrade check\` lists them.`)
  }
  return { text: lines.join('\n'), shown }
}

/** The text of `upgradeBlock`. */
export function upgradeText(upgrade: Upgrade, notes: Note[], applied: Applied | null = null): string | null {
  return upgradeBlock(upgrade, notes, applied)?.text ?? null
}
