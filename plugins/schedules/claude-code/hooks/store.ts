// The mod's store: for each task it created, the schedule the task mirrors,
// the run token in its prompt and a digest of what it last wrote. Every Desktop
// session on the Mac shares this one file, so each write reads the store again
// and changes only its own entry, never writing back a whole snapshot that
// could drop an entry another session wrote meanwhile.

import type { EngineInterface } from 'claude-code'

import type { Held, Mirrored } from '../types'

export const KEY = 'mirrored'
export const PREFIX = 'board-'

/** The store's entries, keeping only those of the shape this mod writes. An entry from before `schedule` was kept names the schedule its id names. */
export function held(value: unknown): Mirrored {
  const store: Mirrored = {}
  if (typeof value !== 'object' || value === null) return store
  for (const [id, entry] of Object.entries(value as Record<string, unknown>)) {
    const each = entry as Partial<Held> | null
    if (typeof each?.token !== 'string') continue
    const schedule = typeof each.schedule === 'string' ? each.schedule : id.slice(PREFIX.length)
    store[id] = { schedule, token: each.token, ...(typeof each.hash === 'string' ? { hash: each.hash } : {}) }
  }
  return store
}

/** Reads the store as it stands now. */
export async function load($: EngineInterface): Promise<Mirrored> {
  return held(await $.store.get(KEY))
}

/**
 * Sets the entry of task `id` to `entry`, or removes it when `entry` is
 * undefined, in the store as it stands now, and updates `mine`, the
 * reconcile's own view, to match. With `onlyIf`, it removes the entry only
 * while it still holds that token, so a session never drops an entry another
 * session replaced.
 */
export async function put($: EngineInterface, mine: Mirrored, id: string, entry: Held | undefined, onlyIf?: string): Promise<void> {
  const now = await load($)
  if (entry === undefined) {
    if (onlyIf === undefined || now[id]?.token === onlyIf) delete now[id]
  } else {
    now[id] = entry
  }
  await $.store.set(KEY, now)
  for (const key of Object.keys(mine)) delete mine[key]
  Object.assign(mine, now)
}
