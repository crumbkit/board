import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'

import type { Mirrored } from '../types'
import { digest } from '../hooks/cadence'
import { NOW, daily, row, world } from './world'
import type { World } from './world'

// These prove how a reconcile makes the Desktop app's `board-` scheduled tasks
// match the Board schedules meant for this harness and machine: which tools it
// calls, what it keeps in its store, and what the status line says. Each read
// failure is shown to write and delete nothing, and a `board-` task the store
// does not hold is shown never to be rewritten or deleted.

const HOUR = 3_600_000
const TOKEN = 'aaaaaaaaaaaaaaaa'
const prompt = (name: string, text: string, token = TOKEN) => `Board schedule: /schedules/${name} run ${token}\n\n${text}`
const hash = (name: string, text: string, cron = '0 9 * * *', token = TOKEN) => digest(prompt(name, text, token), { cronExpression: cron })
const held = (hash?: string, token = TOKEN) => ({ token, ...(hash === undefined ? {} : { hash }) })
const mirrored = (w: World) => w.store.mirrored as Mirrored | undefined
/** The token the mod gave the task `id` when it created it. */
const tokenOf = (w: World, id: string) => mirrored(w)?.[id]?.token ?? ''

async function start($: Engine) {
  await $.session.start({ cwd: '/work', surface: 'desktop', isInteractive: true })
}

/** One schedule named `name`, ok, whose task is current. */
function current(w: World, name: string, text = 'Go.') {
  w.rows.push(row(name, 'ok'))
  w.records[`/schedules/${name}`] = daily(text)
  w.tasks.set(`board-${name}`, { taskId: `board-${name}`, cronExpression: '0 9 * * *', prompt: prompt(name, text), enabled: true })
  w.store.mirrored = { ...mirrored(w), [`board-${name}`]: held(hash(name, text)) }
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
  // board-adopted was created just before a crash: the store holds its token and no digest yet.
  w.store.mirrored = { 'board-changed': held(hash('changed', 'Then that.')), 'board-adopted': held(), 'board-gone': held(hash('gone', 'Old.', '0 8 * * *')) }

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
  const fresh = tokenOf(w, 'board-fresh')
  expect(fresh).toMatch(/^[0-9a-f]{16}$/)
  expect(w.calls[2]?.args).toEqual({
    taskId: 'board-fresh',
    title: 'board-fresh',
    prompt: prompt('fresh', 'Go.', fresh),
    description: 'The fresh schedule.',
    cronExpression: '0 9 * * *',
    notifyOnCompletion: false,
  })
  expect(w.tasks.has('daily-standup')).toBe(true)
  expect(mirrored(w)).toEqual({
    'board-changed': held(hash('changed', 'Now this.', '0 10 * * *')),
    'board-fresh': held(hash('fresh', 'Go.', '0 9 * * *', fresh), fresh),
    'board-adopted': held(hash('adopted', 'Kept.')),
  })
  expect(w.status()).toBe('board schedules: 3 mirrored, 1 due, 1 missed')
})

test('a board- task the mod did not create survives every reconcile, while one it created is deleted', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-search-unreadable-reading', {
    taskId: 'board-search-unreadable-reading',
    cronExpression: '0 7 * * *',
    prompt: 'Search the board for unreadable readings.',
    enabled: true,
  })
  w.tasks.set('board-stale-work-sweep-2', { taskId: 'board-stale-work-sweep-2', cronExpression: '0 6 * * 1', enabled: true })
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', prompt: prompt('gone', 'Old.'), enabled: true })
  w.store.mirrored = { 'board-gone': held('y') }

  await start($)
  await clock.advance(0)
  w.listsPrompts = false
  await clock.advance(HOUR)

  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone', 'list_scheduled_tasks'])
  expect([...w.tasks.keys()]).toEqual(['board-search-unreadable-reading', 'board-stale-work-sweep-2'])
  expect(mirrored(w)).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed')
})

test('a held board- task whose listed prompt lacks its run line is left alone and let go, while one that carries it is deleted', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-edited', { taskId: 'board-edited', cronExpression: '0 8 * * *', prompt: 'Rewritten by hand.', enabled: true })
  w.tasks.set('board-other', { taskId: 'board-other', cronExpression: '0 8 * * *', prompt: prompt('other', 'Old.', 'bbbbbbbbbbbbbbbb'), enabled: true })
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', prompt: prompt('gone', 'Old.'), enabled: true })
  w.store.mirrored = { 'board-edited': held('x'), 'board-other': held('y'), 'board-gone': held('z') }

  await start($)
  await clock.advance(0)

  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone'])
  expect(w.tasks.has('board-edited')).toBe(true)
  expect(w.tasks.has('board-other')).toBe(true)
  expect(mirrored(w)).toEqual({})
  expect(w.logs).toContainEqual({ text: 'board schedules: left board-edited, board-other: their prompts no longer carry the run line the mod wrote', to: 'transcript' })
})

test('a schedule whose task id a task the store does not hold already has is skipped and named taken, and that task is never rewritten', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('stale-work-sweep-2', 'due')]
  w.records = { '/schedules/stale-work-sweep-2': daily('Sweep.') }
  w.tasks.set('board-stale-work-sweep-2', { taskId: 'board-stale-work-sweep-2', cronExpression: '0 6 * * 1', prompt: 'Sweep stale work.', enabled: true })

  await start($)
  await clock.advance(0)

  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.tasks.get('board-stale-work-sweep-2')?.prompt).toBe('Sweep stale work.')
  expect(mirrored(w)).toBeUndefined()
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; taken: board-stale-work-sweep-2')
})

test('a refused create leaves no store entry and is named, and the next reconcile creates the task', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.refuse.create_scheduled_task = 'A scheduled task with ID "board-fresh" already exists.'

  await start($)
  await clock.advance(0)
  expect(mirrored(w)).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; create refused: board-fresh')

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh', 'list_scheduled_tasks', 'create_scheduled_task board-fresh'])
  const token = tokenOf(w, 'board-fresh')
  expect(mirrored(w)).toEqual({ 'board-fresh': held(hash('fresh', 'Go.', '0 9 * * *', token), token) })
  expect(w.status()).toBe('board schedules: 1 mirrored, 1 due, 0 missed')
})

test('a board- task whose schedule is gone, and one whose one-shot ran, are each deleted and their store entries dropped', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  current(w, 'kept')
  w.rows.push(row('once', 'done'))
  w.tasks.set('board-once', { taskId: 'board-once', fireAt: '2026-11-30T09:00:00Z', prompt: prompt('once', 'Once.'), enabled: false })
  // The list shows no prompt for this one, so the store alone decides.
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { ...mirrored(w), 'board-once': held('x'), 'board-gone': held('y') }

  await start($)
  await clock.advance(0)

  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-once', 'delete_scheduled_task board-gone'])
  expect(w.board[1]?.argv).toEqual(['board', '--personal', '--json', 'get', '/schedules/kept'])
  expect(mirrored(w)).toEqual({ 'board-kept': held(hash('kept', 'Go.')) })
  expect(w.status()).toBe('board schedules: 1 mirrored, 0 due, 0 missed')
})

test('a refused delete keeps the task and its store entry and names it, and the next reconcile deletes it', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': held('y') }
  w.refuse.delete_scheduled_task = 'Refusing to delete the scheduled task that launched this session. Delete it from a regular session instead.'

  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-gone')).toBe(true)
  expect(mirrored(w)).toEqual({ 'board-gone': held('y') })
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; delete refused: board-gone')
  expect(w.logs).toContainEqual({
    text: 'board schedules: delete board-gone refused: Refusing to delete the scheduled task that launched this session. Delete it from a regular session instead.',
    to: 'transcript',
  })

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone', 'list_scheduled_tasks', 'delete_scheduled_task board-gone'])
  expect(w.tasks.has('board-gone')).toBe(false)
  expect(mirrored(w)).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed')
})

test('a task already removed by hand and missing from the list is counted as deleted, with no call and no error', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.store.mirrored = { 'board-gone': held('y') }
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed')
})

test('a delete answered not found is counted as deleted, with no error', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': held('y') }
  w.refuse.delete_scheduled_task = 'Scheduled task "board-gone" not found. Use list_scheduled_tasks to see available tasks.'
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone'])
  expect(mirrored(w)).toEqual({})
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed')
  expect(w.logs.filter(l => l.to === 'transcript')).toEqual([])
})

test('a crash after a delete and before the store write leaves an entry that the next reconcile drops with no tool call', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': held('y') }
  w.storeSetFails = true
  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-gone')).toBe(false)
  expect(mirrored(w)).toEqual({ 'board-gone': held('y') })

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-gone', 'list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({})
})

test('a crash before a create, after its token is stored, is repaired by a create with the same token', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.store.mirrored = { 'board-fresh': held() }
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh'])
  expect(w.calls[1]?.args.prompt).toBe(prompt('fresh', 'Go.'))
  expect(mirrored(w)).toEqual({ 'board-fresh': held(hash('fresh', 'Go.')) })
})

test('a crash while storing a new token stops the reconcile before the create, and the next reconcile creates the task', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.storeSetFails = true
  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-fresh')).toBe(false)
  expect(mirrored(w)).toBeUndefined()

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'list_scheduled_tasks', 'create_scheduled_task board-fresh'])
  expect(w.tasks.has('board-fresh')).toBe(true)
})

test('a crash after a create and before its digest is stored leaves a task that the next reconcile adopts', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.storeSetFails = true
  w.storeSetSkips = 1
  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-fresh')).toBe(true)
  const token = tokenOf(w, 'board-fresh')
  expect(mirrored(w)).toEqual({ 'board-fresh': held(undefined, token) })

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh', 'list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({ 'board-fresh': held(hash('fresh', 'Go.', '0 9 * * *', token), token) })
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
  expect(mirrored(w)).toEqual({ 'board-sweep': held(hash('sweep', 'New.')) })
})

test('a failed list read creates, updates and deletes nothing, and the status line says why', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': held('y') }
  w.listFails = true
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({ 'board-gone': held('y') })
  expect(w.status()).toBe('board schedules: list_scheduled_tasks failed, nothing changed')
})

test('a failed due read calls no scheduled-tasks tool, and the status line names the code', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.tasks.set('board-gone', { taskId: 'board-gone', cronExpression: '0 8 * * *', enabled: true })
  w.store.mirrored = { 'board-gone': held('y') }
  w.dueFails = { schema: 'board/failure/v1', code: 'board::plugin::not_installed', message: 'plugin schedules is not installed' }
  await start($)
  await clock.advance(0)
  expect(w.calls).toEqual([])
  expect(mirrored(w)).toEqual({ 'board-gone': held('y') })
  expect(w.status()).toBe('board schedules: due failed (board::plugin::not_installed), nothing changed')
})

test('a schedule whose record cannot be read, or that due cannot read, keeps its task untouched', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('lost', 'ok'), row('broken', null, 'schedules::schedule::unreadable')]
  w.tasks.set('board-lost', { taskId: 'board-lost', cronExpression: '0 9 * * *', enabled: true })
  w.tasks.set('board-broken', { taskId: 'board-broken', cronExpression: '0 9 * * *', enabled: true })
  w.store.mirrored = { 'board-lost': held('x'), 'board-broken': held('y') }
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; unread: broken, lost')
})

test('a schedule that comes back after its task was deleted gets a new task with the same id and a new token', async ($, on) => {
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
  const token = tokenOf(w, 'board-sweep')
  expect(token).not.toBe(TOKEN)
  expect(mirrored(w)).toEqual({ 'board-sweep': held(hash('sweep', 'Go.', '0 9 * * *', token), token) })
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
