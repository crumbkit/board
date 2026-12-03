import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

import type { Loaded } from '../types'
import { BLOCK, contextText, parseLoad } from './block'

// The mod only reads. As the session starts it runs `board --json call
// preferences.load` in the session's directory, which reads the board that
// holds or mounts it and the personal board. A directory no board holds is
// refused as board::config::not_found, and the mod runs the call again with
// --personal. It keeps the answer for the session and sends it as one
// block in the first request, and again after a compaction or /clear.

const loaded = atom({ plugin: 'board-preferences', key: 'loaded' } as const, null as Loaded | null)

// Board lives in ~/.local/bin, which a session's PATH may lack. Each value
// reaches board as its own argument through "$@". The call reads stdin
// only with --stdin, and /dev/null keeps it from waiting.
const RUN = 'PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH" exec board "$@" < /dev/null'
// A slow or missing board holds the session start no longer than this.
const TIMEOUT_MS = 10_000

/** One run of the call in `cwd`, read as what it loaded. */
async function run($: EngineInterface, cwd: string, personal: boolean): Promise<Loaded> {
  const where = personal ? ['--personal'] : []
  try {
    const ran = await $.process.run(['/bin/sh', '-c', RUN, 'board', ...where, '--json', 'call', 'preferences.load'], { cwd, timeoutMs: TIMEOUT_MS })
    return parseLoad(ran.exitCode, ran.stdout, ran.stderr)
  } catch (error) {
    return { kind: 'failed', code: 'not run', message: `board did not answer within ${TIMEOUT_MS / 1000} s: ${String(error)}` }
  }
}

/** The session's board's preferences, else the personal board's. */
async function load($: EngineInterface, cwd: string): Promise<Loaded> {
  const own = await run($, cwd, false)
  return own.kind === 'none' ? run($, cwd, true) : own
}

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    const started = await next(e)
    const answer = await load($, e.cwd)
    await update($, loaded, () => answer)
    if (answer.kind === 'failed') $.ui.log(`board: preferences did not load: ${answer.code}: ${answer.message}`, { to: 'debug' })
    return started
  })

  on('prompt.context', async ($, e, next) => {
    const context = await next(e)
    const text = contextText(await read($, loaded))
    if (text === null) return context
    return { ...context, blocks: [...context.blocks.filter(b => b.name !== BLOCK), { name: BLOCK, text }] }
  })
}
