// One reconcile at a time on this Mac. Every Desktop session reconciles on its
// own timer, so the mod takes a lock first: a folder in the user's temporary
// directory, made with `mkdir`, which fails when the folder exists. A lock
// older than STALE_MS was left by a session that stopped mid-reconcile, and
// is taken over. One stuck session holds it for at most STALE_MS; a
// reconcile that waits longer than that on a permission prompt can overlap
// the next one, and the store's one-entry writes keep that safe. When no lock
// folder can be made at all, the reconcile runs unlocked rather than never.

import type { EngineInterface } from 'claude-code'

export const STALE_MS = 15 * 60_000

async function path($: EngineInterface): Promise<string> {
  const tmp = ((await $.env.get('TMPDIR')) ?? '').replace(/\/+$/, '') || '/tmp'
  return `${tmp}/board-schedules-reconcile.lock`
}

/** Makes the lock folder; true when this call made it, false when it exists or cannot be made. */
async function mkdir($: EngineInterface, at: string): Promise<boolean> {
  const made = await $.process.run(['mkdir', at]).catch(() => undefined)
  return made?.exitCode === 0
}

/** Runs `work` holding the lock; resolves `busy` without running it when another live session holds the lock. */
export async function locked($: EngineInterface, work: () => Promise<void>): Promise<'ran' | 'busy'> {
  const at = await path($)
  if (!(await mkdir($, at))) {
    const since = (await $.fs.stat(at).catch(() => undefined))?.mtimeMs
    if (since === undefined) {
      // No lock folder exists and none can be made, as with a missing temporary directory: the reconcile runs unlocked.
      await work()
      return 'ran'
    }
    if ((await $.clock.now()) - since <= STALE_MS) return 'busy'
    await $.process.run(['rmdir', at]).catch(() => undefined)
    if (!(await mkdir($, at))) return 'busy'
  }
  try {
    await work()
    return 'ran'
  } finally {
    await $.process.run(['rmdir', at]).catch(() => undefined)
  }
}
