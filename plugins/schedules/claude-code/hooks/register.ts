import { atom, read, update } from 'claude-code'
import type { EngineInterface, PluginOptions, PromptOrigin, Register, TurnCompleteInput } from 'claude-code'

import type { Noted } from '../types'
import { call } from './board'
import { scheduleOf } from './prompt'
import { reconcile } from './reconcile'

// The mod mirrors Board schedules into Claude Desktop scheduled tasks at
// session start and every `interval_minutes` after, and records each turn a
// scheduled task started as a run of its schedule when the turn ends. A hook
// never blocks what it watches: a failure is logged, never thrown.

const noted = atom({ plugin: 'board-schedules', key: 'noted' } as const, null as Noted)

// A prompt from one of these may be a scheduled task firing: the in-process
// scheduler marks its own, and the Desktop app starts a task's session through
// the SDK. A prompt the person typed, or another session sent, is never a run.
const FIRED: readonly PromptOrigin['kind'][] = ['scheduled-trigger', 'sdk', 'unclassified']

type Config = { board: string; intervalMs: number }

// The options' defaults are in plugin.json, which fills them in.
const config = (options: PluginOptions): Config => ({
  board: String(options.board ?? ''),
  intervalMs: Math.max(1, Number(options.interval_minutes) || 60) * 60_000,
})

const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, 'Z')

/** Who ran it: Claude Code, in the session the desktop app names by its `local_` id, else the session's own id as the agent. */
async function actor($: EngineInterface): Promise<{ program: string; session?: string; agent?: string }> {
  const host = await $.env.get('CLAUDE_CODE_HOST_SESSION_ID')
  if (host?.startsWith('local_')) return { program: 'claude-code', session: host }
  return { program: 'claude-code', agent: await $.session.id() }
}

/** How a turn that ended for `e.reason` went, and the note a failed one carries. */
function outcome(e: TurnCompleteInput): { outcome: 'ok' } | { outcome: 'failed'; note: string } {
  switch (e.reason) {
    case 'answer':
      return { outcome: 'ok' }
    case 'error':
      return { outcome: 'failed', note: 'The turn ended on an API error.' }
    case 'aborted':
      return { outcome: 'failed', note: 'The turn was interrupted.' }
    case 'refusal':
      return { outcome: 'failed', note: e.refusal.explanation ? `The model refused the turn: ${e.refusal.explanation}` : 'The model refused the turn.' }
  }
}

/** Records the noted run through `schedules.ran`. A failure is logged, never thrown. */
async function record($: EngineInterface, board: string, run: NonNullable<Noted>, e: TurnCompleteInput) {
  try {
    const finished = await $.clock.now()
    const input = { schedule: run.schedule, ...outcome(e), harness: 'claude-code', started: iso(run.started), finished: iso(finished), ...(await actor($)) }
    const ran = await call<{ path: string }>($, board, 'schedules.ran', input)
    if ('refused' in ran) $.ui.log(`board schedules: no run of ${run.schedule}: ${ran.refused.code} ${ran.refused.message}`, { to: 'transcript' })
    else $.ui.log(`board schedules: recorded the run of ${run.schedule} as ${ran.output.path}`, { to: 'transcript' })
  } catch (error) {
    $.ui.log(`board schedules: no run of ${run.schedule}: ${String(error)}`, { to: 'transcript' })
  }
}

// Whether a reconcile is under way, so a tick that comes during one skips;
// and whether this load's timer runs. A reload starts both over.
let running = false
let ticking = false

/** Runs one reconcile unless one is under way. A failure is shown and logged, never thrown. */
async function mirror($: EngineInterface, board: string) {
  if (running) return
  running = true
  try {
    await reconcile($, board)
  } catch (error) {
    $.ui.status('board schedules: the reconcile stopped, the next one repairs it')
    $.ui.log(`board schedules: the reconcile stopped: ${String(error)}`, { to: 'transcript' })
  } finally {
    running = false
  }
}

export const register: Register = (on, options) => {
  const cfg = config(options)
  on('session.start', async ($, e, next) => {
    // The session does not wait for the board or the app.
    void mirror($, cfg.board)
    if (!ticking) {
      ticking = true
      $.clock.every(cfg.intervalMs, () => void mirror($, cfg.board))
    }
    return next(e)
  })

  on('prompt.submit', async ($, e, next) => {
    try {
      const schedule = FIRED.includes(e.origin.kind) ? scheduleOf(e.text) : undefined
      if (schedule !== undefined) {
        const started = await $.clock.now()
        await update($, noted, () => ({ schedule, started }))
      }
    } catch (error) {
      $.ui.log(`board schedules: ${String(error)}`, { to: 'debug' })
    }
    return next(e)
  })

  on('turn.complete', async ($, e, next) => {
    const result = await next(e)
    if (e.agentId !== undefined) return result
    const run = await read($, noted)
    if (run === null) return result
    await update($, noted, () => null)
    await record($, cfg.board, run, e)
    return result
  })
}
