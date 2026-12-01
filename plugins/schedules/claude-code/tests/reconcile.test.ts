import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'

import { digest } from '../hooks/cadence'
import { NOW, daily, row, world } from './world'
import type { World } from './world'

// These prove how a reconcile makes the Desktop app's `board-` scheduled tasks
// match the Board schedules meant for this harness and machine: which tools it
// calls, what it keeps in its store, and what the status line says. Each read
// failure is shown to write and delete nothing.

const HOUR = 3_600_000
const prompt = (name: string, text: string) => `Board schedule: /schedules/${name}\n\n${text}`
const hash = (name: string, text: string, cron = '0 9 * * *') => digest(prompt(name, text), { cronExpression: cron })

async function start($: Engine) {
  await $.session.start({ cwd: '/work', surface: 'desktop', isInteractive: true })
}

/** One schedule named `name`, due, whose task is current. */
function current(w: World, name: string, text = 'Go.') {
  w.rows.push(row(name, 'ok'))
  w.records[`/schedules/${name}`] = daily(text)
  w.tasks.set(`board-${name}`, { taskId: `board-${name}`, cronExpression: '0 9 * * *', prompt: prompt(name, text), enabled: true })
  w.store.mirrored = { ...(w.store.mirrored as object), [`board-${name}`]: hash(name, text) }
}

test('a reconcile creates, updates, adopts and deletes board- tasks, and leaves every other task alone', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('changed', 'missed'), row('fresh', 'due'), row('adopted', 'ok')]
  w.records = { '/schedules/fresh': daily('Go.'), '/schedules/changed': daily('Now this.', '0 10 * * *'), '/schedules/adopted': daily('Kept.') }
  w.tasks.set('board-changed', { taskId: 'board-changed', cronExpression: '0 9 * * *', prompt: prompt('changed', 'Then that.'), enabled: true })
  w.tasks.set('board-adopted', { taskId: 'board-adopted', cronExpression: '0 9 * * *', prompt: prompt('adopted', 'Kept.'), enabled: true })
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', prompt: prompt('gone', 'Old.'), enabled: true })
  w.tasks.set('daily-standup', { taskId: 'daily-standup', cronExpression: '0 9 * * 1-5', enabled: true })
  w.store.mirrored = { 'board-changed': hash('changed', 'Then that.'), 'board-gone': hash('gone', 'Old.', '0 8 * * *') }

  await start($)
  await clock.advance(0)

  expect(w.board.map(b => b.argv)).toEqual([
    ['board', '--personal', '--json', 'call', 'schedules.due'],
    ['board', '--personal', '--json', 'get', '/schedules/changed', '/schedules/fresh', '/schedules/adopted'],
  ])
  expect(w.board[0]?.input).toEqual({ all: true, harness: 'claude-code', machine: 'studio' })
  expect(w.tools()).toEqual([
    'list_scheduled_tasks',
    'update_scheduled_task board-changed',
    'create_scheduled_task board-fresh',
    'delete_scheduled_task board-gone',
  ])
  expect(w.calls[1]?.args).toEqual({
    taskId: 'board-changed',
    prompt: prompt('changed', 'Now this.'),
    description: 'The changed schedule.',
    cronExpression: '0 10 * * *',
  })
  expect(w.calls[2]?.args).toEqual({
    taskId: 'board-fresh',
    title: 'board-fresh',
    prompt: prompt('fresh', 'Go.'),
    description: 'The fresh schedule.',
    cronExpression: '0 9 * * *',
    notifyOnCompletion: false,
  })
  expect(w.tasks.has('daily-standup')).toBe(true)
  expect(w.store.mirrored).toEqual({
    'board-changed': hash('changed', 'Now this.', '0 10 * * *'),
    'board-fresh': hash('fresh', 'Go.'),
    'board-adopted': hash('adopted', 'Kept.'),
  })
  expect(w.status()).toBe('board schedules: 3 mirrored, 1 due, 1 missed')
})

test('a board- task whose schedule is gone, and one whose one-shot ran, are each deleted and their store entries dropped', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  current(w, 'kept')
  w.rows.push(row('once', 'done'))
  w.tasks.set('board-once', { taskId: 'board-once', fireAt: '2026-11-30T09:00:00Z', prompt: prompt('once', 'Once.'), enabled: false })
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { ...(w.store.mirrored as object), 'board-once': 'x', 'board-gone': 'y' }

  await start($)
  await clock.advance(0)

  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-once', 'delete_scheduled_task board-gone'])
  expect(w.board[1]?.argv).toEqual(['board', '--personal', '--json', 'get', '/schedules/kept'])
  expect(w.store.mirrored).toEqual({ 'board-kept': hash('kept', 'Go.') })
  expect(w.status()).toBe('board schedules: 1 mirrored, 0 due, 0 missed')
})

test('a refused delete keeps the task and its store entry and names it, and the next reconcile deletes it', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': 'y' }
  w.refuse.delete_scheduled_task = 'Refusing to delete the scheduled task that launched this session. Delete it from a regular session instead.'

  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-gone')).toBe(true)
  expect(w.store.mirrored).toEqual({ 'board-gone': 'y' })
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; delete refused: board-gone')
  expect(w.logs).toContainEqual({
    text: 'board schedules: delete board-gone refused: Refusing to delete the scheduled task that launched this session. Delete it from a regular session instead.',
    to: 'transcript',
  })

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone', 'list_scheduled_tasks', 'delete_scheduled_task board-gone'])
  expect(w.tasks.has('board-gone')).toBe(false)
  expect(w.store.mirrored).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed')
})

test('a task already removed by hand and missing from the list is counted as deleted, with no call and no error', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.store.mirrored = { 'board-gone': 'y' }
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.store.mirrored).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed')
})

test('a delete answered not found is counted as deleted, with no error', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': 'y' }
  w.refuse.delete_scheduled_task = 'Scheduled task "board-gone" not found. Use list_scheduled_tasks to see available tasks.'
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone'])
  expect(w.store.mirrored).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed')
  expect(w.logs.filter(l => l.to === 'transcript')).toEqual([])
})

test('a crash after a delete and before the store write leaves an entry that the next reconcile drops with no tool call', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': 'y' }
  w.storeSetFails = true
  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-gone')).toBe(false)
  expect(w.store.mirrored).toEqual({ 'board-gone': 'y' })

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone', 'list_scheduled_tasks'])
  expect(w.store.mirrored).toEqual({})
})

test('a crash after a create and before the store write leaves a task that the next reconcile adopts', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.storeSetFails = true
  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-fresh')).toBe(true)
  expect(w.store.mirrored).toBeUndefined()

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh', 'list_scheduled_tasks'])
  expect(w.store.mirrored).toEqual({ 'board-fresh': hash('fresh', 'Go.') })
})

test('a crash after an update and before the store write is repaired by the same update again when the list shows no prompt', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.listsPrompts = false
  current(w, 'sweep', 'Old.')
  w.records['/schedules/sweep'] = daily('New.')
  w.storeSetFails = true
  await start($)
  await clock.advance(0)
  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'update_scheduled_task board-sweep', 'list_scheduled_tasks', 'update_scheduled_task board-sweep'])
  expect(w.calls[3]?.args).toEqual(w.calls[1]?.args)
  expect(w.store.mirrored).toEqual({ 'board-sweep': hash('sweep', 'New.') })
})

test('a failed list read creates, updates and deletes nothing, and the status line says why', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': 'y' }
  w.listFails = true
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.store.mirrored).toEqual({ 'board-gone': 'y' })
  expect(w.status()).toBe('board schedules: list_scheduled_tasks failed, nothing changed')
})

test('a failed due read calls no scheduled-tasks tool, and the status line names the code', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': 'y' }
  w.dueFails = { schema: 'board/failure/v1', code: 'board::plugin::not_installed', message: 'plugin schedules is not installed' }
  await start($)
  await clock.advance(0)
  expect(w.calls).toEqual([])
  expect(w.store.mirrored).toEqual({ 'board-gone': 'y' })
  expect(w.status()).toBe('board schedules: due failed (board::plugin::not_installed), nothing changed')
})

test('a schedule whose record cannot be read, or that due cannot read, keeps its task untouched', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('lost', 'ok'), row('broken', null, 'schedules::schedule::unreadable')]
  w.tasks.set('board-lost', { taskId: 'board-lost', cronExpression: '0 9 * * *', enabled: true })
  w.tasks.set('board-broken', { taskId: 'board-broken', cronExpression: '0 9 * * *', enabled: true })
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; unread: broken, lost')
})

test('a schedule that comes back after its task was deleted gets a new task with the same id', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  current(w, 'sweep')
  const kept = { rows: w.rows, records: w.records }
  w.rows = []
  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-sweep')).toBe(false)
  w.rows = kept.rows
  w.records = kept.records
  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-sweep', 'list_scheduled_tasks', 'create_scheduled_task board-sweep'])
  expect(w.store.mirrored).toEqual({ 'board-sweep': hash('sweep', 'Go.') })
})

test('a cadence no cron expresses is left unmirrored, keeps any task it had, and is named in the status line', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  current(w, 'sweep')
  w.records['/schedules/sweep'] = daily('Go.', '0 9 * * *', 'America/New_York')
  w.rows.push(row('odd', 'due'))
  w.records['/schedules/odd'] = { ...daily('Odd.'), cadence: { every: '45m', from: '2026-11-01T00:00:00Z' } }
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.tasks.has('board-sweep')).toBe(true)
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; not mirrored: odd, sweep')
  expect(w.logs).toContainEqual({ text: 'board schedules: odd is not mirrored: no cron repeats exactly every 45m', to: 'debug' })
})

test('a session without the scheduled-tasks server mirrors nothing and says so', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.server = false
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  await start($)
  await clock.advance(0)
  expect(w.board).toEqual([])
  expect(w.calls).toEqual([])
  expect(w.status()).toBe('board schedules: no scheduled-tasks server in this session, nothing mirrored')
})

test('the configured board and interval are used, and the reconcile runs again each interval', { options: { board: '/boards/home', interval_minutes: 15 } }, async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  await start($)
  await clock.advance(0)
  expect(w.board[0]?.argv).toEqual(['board', '-C', '/boards/home', '--json', 'call', 'schedules.due'])
  await clock.advance(15 * 60_000)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'list_scheduled_tasks'])
})
