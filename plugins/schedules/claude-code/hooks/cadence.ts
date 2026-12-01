// How a Board schedule's cadence becomes the trigger of a Claude Desktop
// scheduled task. Desktop reads a cron in the machine's own zone and takes a
// one-time `fireAt`; it has no interval. So a cron passes through only when
// its zone is the machine's, a one-shot becomes a `fireAt`, and an interval
// becomes a cron only when a cron repeats exactly as often from the same
// first slot. Anything else is left unmirrored, with a reason, and Board still
// reports its misses.

import type { Cadence, Trigger } from '../types'

/** The trigger to give Desktop, or why there is none. */
export type Converted = { trigger: Trigger } | { unmirrored: string }

const UNIT: Record<string, number> = { w: 604_800, d: 86_400, h: 3_600, m: 60, s: 1 }

/** A Board duration, such as `1h30m`, in seconds; undefined when it is not one. */
export function seconds(duration: string): number | undefined {
  if (!/^([1-9][0-9]*[wdhms])+$/.test(duration)) return undefined
  let total = 0
  for (const [, count, unit] of duration.matchAll(/([0-9]+)([wdhms])/g)) total += Number(count) * UNIT[unit!]!
  return total
}

type Wall = { minute: number; hour: number; weekday: number; offset: number }
const WEEKDAY: Record<string, number> = { Sun: 0, Mon: 1, Tue: 2, Wed: 3, Thu: 4, Fri: 5, Sat: 6 }

/** The wall clock in `zone` at `ms`, and the zone's offset from UTC then, in minutes. */
function wall(ms: number, zone: string): Wall {
  const format = new Intl.DateTimeFormat('en-US', {
    timeZone: zone,
    hourCycle: 'h23',
    year: 'numeric',
    month: 'numeric',
    day: 'numeric',
    hour: 'numeric',
    minute: 'numeric',
    weekday: 'short',
  })
  const part = Object.fromEntries(format.formatToParts(new Date(ms)).map(p => [p.type, p.value]))
  const n = (key: string) => Number(part[key])
  const local = Date.UTC(n('year'), n('month') - 1, n('day'), n('hour'), n('minute'))
  const whole = ms - (ms % 60_000)
  return { minute: n('minute'), hour: n('hour'), weekday: WEEKDAY[part.weekday!] ?? 0, offset: Math.round((local - whole) / 60_000) }
}

/** The zone's offsets at the start of January and of July of the year of `now`, in minutes. */
function offsets(zone: string, now: number): [number, number] {
  const year = new Date(now).getUTCFullYear()
  return [wall(Date.UTC(year, 0, 1), zone).offset, wall(Date.UTC(year, 6, 1), zone).offset]
}

/** `*` stepped by `step` from `first`: `*\/step` from 0, `first-last/step` otherwise. */
const stepped = (first: number, step: number, last: number) => (first === 0 ? `*/${step}` : `${first}-${last}/${step}`)

/** The cron that repeats every `every` from `from` in `zone`, or why none does. */
function interval(every: string, from: string, zone: string, now: number): Converted {
  const length = seconds(every)
  const first = Date.parse(from)
  if (length === undefined || Number.isNaN(first)) return { unmirrored: `its interval ${every} from ${from} cannot be read` }
  if (first % 60_000 !== 0) return { unmirrored: `its first slot, ${from}, is not on a whole minute` }
  const none = { unmirrored: `no cron repeats exactly every ${every}` }
  if (length % 60 !== 0) return none
  const minutes = length / 60
  const at = wall(first, zone)
  const [winter, summer] = offsets(zone, now)
  if (minutes <= 60 && 60 % minutes === 0) {
    // A clock change of whole hours keeps every minute step at the same local minutes.
    if ((winter - summer) % 60 !== 0) return { unmirrored: `${zone} moves its clock by part of an hour, so no cron repeats exactly every ${every}` }
    if (minutes === 1) return { trigger: { cronExpression: '* * * * *' } }
    if (minutes === 60) return { trigger: { cronExpression: `${at.minute} * * * *` } }
    return { trigger: { cronExpression: `${stepped(at.minute % minutes, minutes, 59)} * * * *` } }
  }
  if (minutes % 60 !== 0) return none
  const hours = minutes / 60
  const cron =
    hours < 24 && 24 % hours === 0
      ? `${at.minute} ${stepped(at.hour % hours, hours, 23)} * * *`
      : hours === 24
        ? `${at.minute} ${at.hour} * * *`
        : hours === 168
          ? `${at.minute} ${at.hour} * * ${at.weekday}`
          : undefined
  if (cron === undefined) return none
  // After a clock change a local cron of whole hours falls an hour away from slots counted in real time.
  if (winter !== summer) return { unmirrored: `${zone} changes its offset during the year, so no cron repeats exactly every ${every}` }
  return { trigger: { cronExpression: cron } }
}

/** The Desktop trigger for `cadence` on a machine in `zone` at `now`, or why there is none. */
export function trigger(cadence: Cadence, zone: string, now: number): Converted {
  if (cadence.cron !== undefined) {
    if (cadence.tz === zone) return { trigger: { cronExpression: cadence.cron } }
    return { unmirrored: `its cron is read in ${cadence.tz}, and this machine is in ${zone}` }
  }
  if (cadence.at !== undefined) {
    if (!(Date.parse(cadence.at) > now)) return { unmirrored: `its time, ${cadence.at}, has passed` }
    return { trigger: { fireAt: cadence.at } }
  }
  if (cadence.every !== undefined && cadence.from !== undefined) return interval(cadence.every, cadence.from, zone, now)
  return { unmirrored: 'it has no cadence this mod can read' }
}

/**
 * A short digest of a task's prompt and trigger, kept in the store to tell
 * whether a task still matches its schedule. It is cyrb53, which is not
 * cryptographic and needs not be: it only compares what this mod wrote.
 */
export function digest(prompt: string, trigger: Trigger): string {
  const text = JSON.stringify([prompt, 'cronExpression' in trigger ? trigger.cronExpression : null, 'fireAt' in trigger ? trigger.fireAt : null])
  let h1 = 0xdeadbeef
  let h2 = 0x41c6ce57
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i)
    h1 = Math.imul(h1 ^ c, 2654435761)
    h2 = Math.imul(h2 ^ c, 1597334677)
  }
  h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909)
  h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909)
  return (4294967296 * (2097151 & h2) + (h1 >>> 0)).toString(36)
}
