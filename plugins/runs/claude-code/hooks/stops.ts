import type { EngineInterface } from 'claude-code'

import type { Stop } from '../types'

// The local log of delegated units that stopped. Each stop is one small file,
// so two sessions never rewrite the same file:
//
//   <config>/board-runs/stops/<board>/<YYYY-MM-DD>/<kind>-<session>-<id>.json
//
// `<config>` is CLAUDE_CONFIG_DIR or ~/.claude, `<board>` a segment made from
// the board's root and the suite, and the day is the stop's UTC day. A day
// folder gains a `recorded` file once its count is on the board. A day is
// deleted only once it is recorded and older than KEEP_DAYS.

const DAY_MS = 86_400_000
/** How many days a recorded day's stop files are kept. */
export const KEEP_DAYS = 14
const DATE = /^\d{4}-\d{2}-\d{2}$/
const RECORDED = 'recorded'

/** One day of one board's log that has stops and no count on the board yet. */
export type Day = { date: string; folder: string; subagentStops: number; taskCompletions: number; durationS: number }

const segment = (text: string) => text.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '')

/** The UTC day of `ms`, as `YYYY-MM-DD`. */
export const dateOf = (ms: number) => new Date(ms).toISOString().slice(0, 10)

/** The folder that holds the days of the suite `suite` in the board at `root`. */
export async function folderOf($: EngineInterface, root: string, suite: string): Promise<string> {
  const config = (await $.env.get('CLAUDE_CONFIG_DIR')) || `${(await $.env.get('HOME')) ?? ''}/.claude`
  return `${config}/board-runs/stops/${segment(`${root}${suite}`)}`
}

/** Writes the file of one stop in `folder`, in the day it finished. Throws when the write fails. */
export async function record($: EngineInterface, folder: string, session: string, id: string, stop: Stop): Promise<string> {
  const path = `${folder}/${stop.finished.slice(0, 10)}/${stop.kind}-${segment(session)}-${segment(id)}.json`
  await $.fs.write(path, JSON.stringify(stop))
  return path
}

/** Counts the stop files of one day folder. */
async function count($: EngineInterface, folder: string, date: string): Promise<Day> {
  const day: Day = { date, folder: `${folder}/${date}`, subagentStops: 0, taskCompletions: 0, durationS: 0 }
  for (const entry of await $.fs.list(day.folder)) {
    if (entry.kind !== 'file' || !entry.name.endsWith('.json')) continue
    if (entry.name.startsWith('subagent-')) day.subagentStops++
    else if (entry.name.startsWith('task-')) day.taskCompletions++
    else continue
    try {
      const { duration_s } = JSON.parse(await $.fs.read(`${day.folder}/${entry.name}`)) as Partial<Stop>
      if (typeof duration_s === 'number') day.durationS += duration_s
    } catch {
      // A file cut short still counts as a stop; its duration is unknown.
    }
  }
  return day
}

/** The day folders in `folder`, by name, with whether each is recorded. */
async function days($: EngineInterface, folder: string): Promise<{ date: string; recorded: boolean }[]> {
  const found: { date: string; recorded: boolean }[] = []
  const entries = await $.fs.list(folder)
  for (const entry of entries) {
    if (entry.kind !== 'dir' || !DATE.test(entry.name)) continue
    found.push({ date: entry.name, recorded: await $.fs.exists(`${folder}/${entry.name}/${RECORDED}`) })
  }
  return found.sort((a, b) => a.date.localeCompare(b.date))
}

/** Each day before `today` in `folder` that has stops and is not recorded, oldest first. */
export async function pending($: EngineInterface, folder: string, today: string): Promise<Day[]> {
  const counted: Day[] = []
  for (const { date, recorded } of await days($, folder)) {
    if (recorded || date >= today) continue
    const day = await count($, folder, date)
    if (day.subagentStops + day.taskCompletions > 0) counted.push(day)
  }
  return counted
}

/** Marks a day as recorded on the board. Throws when the write fails. */
export async function markRecorded($: EngineInterface, day: Day): Promise<void> {
  await $.fs.write(`${day.folder}/${RECORDED}`, '')
}

/**
 * Deletes each recorded day in `folder` older than KEEP_DAYS before `today`,
 * its files first and then its folder. A day that is not recorded stays,
 * whatever its age. Gives the dates deleted. Throws when a removal fails.
 */
export async function prune($: EngineInterface, folder: string, today: string): Promise<string[]> {
  const limit = Date.parse(`${today}T00:00:00Z`) - KEEP_DAYS * DAY_MS
  const deleted: string[] = []
  for (const { date, recorded } of await days($, folder)) {
    if (!recorded || !(Date.parse(`${date}T00:00:00Z`) < limit)) continue
    const day = `${folder}/${date}`
    for (const entry of await $.fs.list(day)) await $.fs.remove(`${day}/${entry.name}`)
    await $.fs.remove(day)
    deleted.push(date)
  }
  return deleted
}

/** The first 8 hex digits of the SHA-256 of `text`. */
export async function shortHash(text: string): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(text))
  return [...new Uint8Array(digest).slice(0, 4)].map(byte => byte.toString(16).padStart(2, '0')).join('')
}
