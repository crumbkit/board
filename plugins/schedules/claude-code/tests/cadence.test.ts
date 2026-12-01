import { expect, test } from 'claude-code/testing'

import { digest, seconds, trigger } from '../hooks/cadence'

// These prove how a schedule's cadence becomes the trigger of a Claude
// Desktop scheduled task: a cron expression in the machine's zone, or a
// one-time fireAt. A cadence no cron repeats exactly is left unmirrored with
// a reason.

const NOW = Date.UTC(2026, 11, 1, 8, 0, 0)

test('a duration counts its units in seconds, and one that is not a duration counts nothing', () => {
  expect(seconds('15m')).toBe(900)
  expect(seconds('1h30m')).toBe(5400)
  expect(seconds('1d')).toBe(86_400)
  expect(seconds('1w')).toBe(604_800)
  expect(seconds('PT15M')).toBeUndefined()
  expect(seconds('')).toBeUndefined()
})

test('a cron read in the machine zone passes through unchanged', () => {
  expect(trigger({ cron: '0 9 * * 1', tz: 'Europe/London' }, 'Europe/London', NOW)).toEqual({ trigger: { cronExpression: '0 9 * * 1' } })
})

test('a cron read in another zone is left unmirrored, because Desktop reads every cron in the machine zone', () => {
  expect(trigger({ cron: '0 9 * * 1', tz: 'America/New_York' }, 'Europe/London', NOW)).toEqual({
    unmirrored: 'its cron is read in America/New_York, and this machine is in Europe/London',
  })
})

test('a one-shot still to come becomes a one-time task at its moment', () => {
  expect(trigger({ at: '2026-12-02T09:00:00Z' }, 'Europe/London', NOW)).toEqual({ trigger: { fireAt: '2026-12-02T09:00:00Z' } })
})

test('a one-shot whose moment has passed is left unmirrored, because Desktop refuses a past fireAt', () => {
  expect(trigger({ at: '2026-11-30T09:00:00Z' }, 'Europe/London', NOW)).toEqual({ unmirrored: 'its time, 2026-11-30T09:00:00Z, has passed' })
})

test('an interval that divides an hour becomes a minute step offset to its first slot, in any zone', () => {
  const from = '2026-11-01T00:05:00Z'
  expect(trigger({ every: '15m', from }, 'Europe/London', NOW)).toEqual({ trigger: { cronExpression: '5-59/15 * * * *' } })
  expect(trigger({ every: '30m', from: '2026-11-01T00:00:00Z' }, 'Europe/London', NOW)).toEqual({ trigger: { cronExpression: '*/30 * * * *' } })
  expect(trigger({ every: '1m', from }, 'Europe/London', NOW)).toEqual({ trigger: { cronExpression: '* * * * *' } })
  expect(trigger({ every: '1h', from }, 'Europe/London', NOW)).toEqual({ trigger: { cronExpression: '5 * * * *' } })
  expect(trigger({ every: '60m', from: '2026-11-01T00:00:00Z' }, 'Asia/Kolkata', NOW)).toEqual({ trigger: { cronExpression: '30 * * * *' } })
})

test('an interval of hours, a day or a week becomes a cron at its first slot local time, in a zone with one offset all year', () => {
  const from = '2026-11-02T09:30:00Z'
  expect(trigger({ every: '2h', from }, 'Asia/Tokyo', NOW)).toEqual({ trigger: { cronExpression: '30 */2 * * *' } })
  expect(trigger({ every: '6h', from }, 'Asia/Tokyo', NOW)).toEqual({ trigger: { cronExpression: '30 */6 * * *' } })
  expect(trigger({ every: '4h', from }, 'Asia/Tokyo', NOW)).toEqual({ trigger: { cronExpression: '30 2-23/4 * * *' } })
  expect(trigger({ every: '1d', from }, 'Asia/Tokyo', NOW)).toEqual({ trigger: { cronExpression: '30 18 * * *' } })
  expect(trigger({ every: '24h', from }, 'UTC', NOW)).toEqual({ trigger: { cronExpression: '30 9 * * *' } })
  expect(trigger({ every: '7d', from }, 'UTC', NOW)).toEqual({ trigger: { cronExpression: '30 9 * * 1' } })
  expect(trigger({ every: '1w', from }, 'Asia/Tokyo', NOW)).toEqual({ trigger: { cronExpression: '30 18 * * 1' } })
})

test('an interval of hours or days in a zone that changes its offset is left unmirrored, because its slots drift an hour against a local cron', () => {
  expect(trigger({ every: '1d', from: '2026-11-02T09:30:00Z' }, 'Europe/London', NOW)).toEqual({
    unmirrored: 'Europe/London changes its offset during the year, so no cron repeats exactly every 1d',
  })
})

test('an interval no cron repeats is left unmirrored, and so is one whose first slot is not on a whole minute', () => {
  expect(trigger({ every: '45m', from: '2026-11-01T00:00:00Z' }, 'UTC', NOW)).toEqual({ unmirrored: 'no cron repeats exactly every 45m' })
  expect(trigger({ every: '1h30m', from: '2026-11-01T00:00:00Z' }, 'UTC', NOW)).toEqual({ unmirrored: 'no cron repeats exactly every 1h30m' })
  expect(trigger({ every: '5h', from: '2026-11-01T00:00:00Z' }, 'UTC', NOW)).toEqual({ unmirrored: 'no cron repeats exactly every 5h' })
  expect(trigger({ every: '90s', from: '2026-11-01T00:00:00Z' }, 'UTC', NOW)).toEqual({ unmirrored: 'no cron repeats exactly every 90s' })
  expect(trigger({ every: '15m', from: '2026-11-01T00:00:30Z' }, 'UTC', NOW)).toEqual({ unmirrored: 'its first slot, 2026-11-01T00:00:30Z, is not on a whole minute' })
})

test('the digest changes with the prompt or the trigger and stays the same for the same task', () => {
  const a = digest('Board schedule: /schedules/a\n\nGo.', { cronExpression: '0 9 * * *' })
  expect(digest('Board schedule: /schedules/a\n\nGo.', { cronExpression: '0 9 * * *' })).toBe(a)
  expect(digest('Board schedule: /schedules/a\n\nStop.', { cronExpression: '0 9 * * *' })).not.toBe(a)
  expect(digest('Board schedule: /schedules/a\n\nGo.', { cronExpression: '0 10 * * *' })).not.toBe(a)
  expect(digest('Board schedule: /schedules/a\n\nGo.', { fireAt: '2026-12-02T09:00:00Z' })).not.toBe(a)
})
