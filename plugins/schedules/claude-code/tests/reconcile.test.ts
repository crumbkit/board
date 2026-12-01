import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'

import type { Mirrored } from '../types'
import { digest } from '../hooks/cadence'
import { NOW, daily, row, skill, skillText, world } from './world'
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
/** A store entry for the task of schedule `schedule`, as the mod writes one. */
const held = (hash?: string, token = TOKEN, schedule?: string) => ({ ...(schedule === undefined ? {} : { schedule }), token, ...(hash === undefined ? {} : { hash }) })
/** The same entry with the schedule named, as every entry the mod now writes names it. */
const own = (schedule: string, hash?: string, token = TOKEN) => held(hash, token, schedule)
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
  w.files.set(skill(`board-${name}`), skillText(`board-${name}`, prompt(name, text)))
  w.store.mirrored = { ...mirrored(w), [`board-${name}`]: own(name, hash(name, text)) }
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
    'board-changed': own('changed', hash('changed', 'Now this.', '0 10 * * *')),
    'board-fresh': own('fresh', hash('fresh', 'Go.', '0 9 * * *', fresh), fresh),
    'board-adopted': own('adopted', hash('adopted', 'Kept.')),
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
  expect(mirrored(w)).toEqual({ 'board-fresh': own('fresh', hash('fresh', 'Go.', '0 9 * * *', token), token) })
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
  expect(mirrored(w)).toEqual({ 'board-kept': own('kept', hash('kept', 'Go.')) })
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
  expect(mirrored(w)).toEqual({ 'board-fresh': own('fresh', hash('fresh', 'Go.')) })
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
  expect(mirrored(w)).toEqual({ 'board-fresh': own('fresh', undefined, token) })

  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh', 'list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({ 'board-fresh': own('fresh', hash('fresh', 'Go.', '0 9 * * *', token), token) })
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
  expect(mirrored(w)).toEqual({ 'board-sweep': own('sweep', hash('sweep', 'New.')) })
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

test('a schedule that comes back after its task was deleted gets a fresh id, because the app leaves the old folder and refuses its id', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  current(w, 'sweep')
  const kept = { rows: w.rows, records: w.records }
  w.rows = []
  await start($)
  await clock.advance(0)
  expect(w.tasks.has('board-sweep')).toBe(false)
  expect(w.files.has(skill('board-sweep'))).toBe(true)
  w.rows = kept.rows
  w.records = kept.records
  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'delete_scheduled_task board-sweep', 'list_scheduled_tasks', 'create_scheduled_task board-sweep-2'])
  const token = tokenOf(w, 'board-sweep-2')
  expect(token).not.toBe(TOKEN)
  expect(w.calls[3]?.args.prompt).toBe(prompt('sweep', 'Go.', token))
  expect(mirrored(w)).toEqual({ 'board-sweep-2': own('sweep', hash('sweep', 'Go.', '0 9 * * *', token), token) })
  expect(w.files.get(skill('board-sweep'))).toBe(skillText('board-sweep', prompt('sweep', 'Go.')))
  expect(w.status()).toBe('board schedules: 1 mirrored, 0 due, 0 missed')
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

// Every Desktop account on a Mac shares one folder of task prompts, while each
// account lists its own tasks. These prove that a schedule fires in one
// account only, the one whose session created its task first, and that a
// session of another account never drops that account's store entry.

/** The store entry, folder and list entry of `board-sweep`, as the account `other` created it. */
function inOtherAccount(w: World, entry = true) {
  w.rows = [row('sweep', 'ok')]
  w.records = { '/schedules/sweep': daily('Go.') }
  w.files.set(skill('board-sweep'), skillText('board-sweep', prompt('sweep', 'Go.')))
  w.elsewhere.set('acct-other', ['board-sweep'])
  if (entry) w.store.mirrored = { 'board-sweep': own('sweep', hash('sweep', 'Go.')) }
}

test('a session of a second account leaves a task another account lists to that account and keeps its store entry, and that account still updates it', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  inOtherAccount(w)
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({ 'board-sweep': own('sweep', hash('sweep', 'Go.')) })
  expect(w.status()).toBe('board schedules: 1 mirrored, 0 due, 0 missed; in another account: board-sweep')

  // The next reconcile runs in the account that lists the task, after the schedule changed.
  w.elsewhere.clear()
  w.tasks.set('board-sweep', { taskId: 'board-sweep', cronExpression: '0 9 * * *', prompt: prompt('sweep', 'Go.'), enabled: true })
  w.records['/schedules/sweep'] = daily('Go further.')
  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'list_scheduled_tasks', 'update_scheduled_task board-sweep'])
  expect(mirrored(w)).toEqual({ 'board-sweep': own('sweep', hash('sweep', 'Go further.')) })
})

test('a session of a second account whose store lost the entry still leaves the task to the account that lists it', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  inOtherAccount(w, false)
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.status()).toBe('board schedules: 1 mirrored, 0 due, 0 missed; in another account: board-sweep')
})

test('a hand-made board- task in another account is named taken and never rewritten, here or there', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  inOtherAccount(w, false)
  w.files.set(skill('board-sweep'), skillText('board-sweep', 'Sweep by hand.'))
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.files.get(skill('board-sweep'))).toBe(skillText('board-sweep', 'Sweep by hand.'))
  expect(mirrored(w)).toBeUndefined()
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; taken: board-sweep')
})

test('the account that lists a task whose store entry was lost takes the token back from its prompt, with no write', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  current(w, 'sweep')
  w.store.mirrored = {}
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({ 'board-sweep': own('sweep', hash('sweep', 'Go.')) })
  expect(w.status()).toBe('board schedules: 1 mirrored, 0 due, 0 missed')
})

test('a held task that no account lists and whose folder stays, as after a delete by hand, is mirrored again under a fresh id', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  inOtherAccount(w)
  w.elsewhere.clear()
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-sweep-2'])
  const token = tokenOf(w, 'board-sweep-2')
  expect(mirrored(w)).toEqual({ 'board-sweep-2': own('sweep', hash('sweep', 'Go.', '0 9 * * *', token), token) })
  expect(w.files.get(skill('board-sweep'))).toBe(skillText('board-sweep', prompt('sweep', 'Go.')))
})

test('with the other accounts unreadable, a held task missing here is neither created again nor dropped', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  inOtherAccount(w)
  w.accountsReadable = false
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({ 'board-sweep': own('sweep', hash('sweep', 'Go.')) })
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; other accounts unread: board-sweep')
})

for (const list of ['unreadable', 'unparsable'] as const) {
  test(`with another account's task list ${list}, a held task missing here is neither created again nor dropped, and an ended schedule's entry is kept`, async ($, on) => {
    const clock = mock.clock(on, { now: NOW })
    const w = world(on)
    inOtherAccount(w)
    w.elsewhere.clear()
    w.lists.set('acct-other', list)
    w.store.mirrored = { ...mirrored(w), 'board-gone': own('gone', 'y') }
    await start($)
    await clock.advance(0)
    expect(w.tools()).toEqual(['list_scheduled_tasks'])
    expect(mirrored(w)).toEqual({ 'board-sweep': own('sweep', hash('sweep', 'Go.')), 'board-gone': own('gone', 'y') })
    expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; other accounts unread: board-sweep')
  })
}

for (const list of ['unreadable', 'unparsable'] as const) {
  test(`with another account's task list ${list}, a new schedule's task is not created, and the next reconcile creates it once the list reads`, async ($, on) => {
    const clock = mock.clock(on, { now: NOW })
    const w = world(on)
    w.rows = [row('fresh', 'due')]
    w.records = { '/schedules/fresh': daily('Go.') }
    w.lists.set('acct-other', list)
    await start($)
    await clock.advance(0)
    expect(w.tools()).toEqual(['list_scheduled_tasks'])
    expect(mirrored(w)).toBeUndefined()
    expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; other accounts unread: board-fresh')

    w.lists.set('acct-other', 'missing')
    await clock.advance(HOUR)
    expect(w.tools()).toEqual(['list_scheduled_tasks', 'list_scheduled_tasks', 'create_scheduled_task board-fresh'])
  })
}

test("with another account's task list missing, a new schedule's task is created", async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.lists.set('acct-other', 'missing')
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh'])
  const token = tokenOf(w, 'board-fresh')
  expect(mirrored(w)).toEqual({ 'board-fresh': own('fresh', hash('fresh', 'Go.', '0 9 * * *', token), token) })
})

test("with another account's task list missing, that account lists nothing, so a held task no account lists is created again and an ended schedule's entry is dropped", async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  inOtherAccount(w)
  w.elsewhere.clear()
  w.lists.set('acct-other', 'missing')
  w.store.mirrored = { ...mirrored(w), 'board-gone': own('gone', 'y') }
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-sweep-2'])
  const token = tokenOf(w, 'board-sweep-2')
  expect(mirrored(w)).toEqual({ 'board-sweep-2': own('sweep', hash('sweep', 'Go.', '0 9 * * *', token), token) })
})

test('a leftover folder without the mod token and an id another account lists are never touched, and the next free id is used', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('sweep', 'due')]
  w.records = { '/schedules/sweep': daily('Go.') }
  w.files.set(skill('board-sweep'), skillText('board-sweep', 'Left over from a task made by hand.'))
  w.elsewhere.set('acct-other', ['board-sweep-2'])
  w.files.set(skill('board-sweep-2'), skillText('board-sweep-2', 'Another hand-made task.'))
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-sweep-3'])
  expect(w.files.get(skill('board-sweep'))).toBe(skillText('board-sweep', 'Left over from a task made by hand.'))
  expect(w.files.get(skill('board-sweep-2'))).toBe(skillText('board-sweep-2', 'Another hand-made task.'))
  expect(Object.keys(mirrored(w) ?? {})).toEqual(['board-sweep-3'])
})

test('an entry whose task another account lists is kept when no schedule owns it, for that account to delete', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.store.mirrored = { 'board-gone': own('gone', 'y') }
  w.elsewhere.set('acct-other', ['board-gone'])
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(mirrored(w)).toEqual({ 'board-gone': own('gone', 'y') })
})

test('a refused create of a token stored by an earlier reconcile keeps the entry, and the next reconcile creates with that token', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.store.mirrored = { 'board-fresh': own('fresh') }
  w.refuse.create_scheduled_task = 'The app is busy.'
  await start($)
  await clock.advance(0)
  expect(mirrored(w)).toEqual({ 'board-fresh': own('fresh') })
  await clock.advance(HOUR)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh', 'list_scheduled_tasks', 'create_scheduled_task board-fresh'])
  expect(mirrored(w)).toEqual({ 'board-fresh': own('fresh', hash('fresh', 'Go.')) })
})

// Every session reconciles on its own timer. These prove that one reconcile
// runs at a time on a Mac, and that a store write changes only its own entry.

test('a reconcile while another session holds the lock calls no tool, writes nothing and says so', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.lock = NOW - 60_000
  await start($)
  await clock.advance(0)
  expect(w.calls).toEqual([])
  expect(mirrored(w)).toBeUndefined()
  expect(w.lock).toBe(NOW - 60_000)
  expect(w.status()).toBe('board schedules: another session is reconciling, the next tick tries again')
})

test('a lock older than 15 minutes, left by a session that stopped, is taken over and released after the reconcile', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.lock = NOW - 16 * 60_000
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh'])
  expect(w.lock).toBeUndefined()
})

test('the lock is released after a reconcile that stops on an error', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.storeSetFails = true
  await start($)
  await clock.advance(0)
  expect(w.status()).toBe('board schedules: the reconcile stopped, the next one repairs it')
  expect(w.lock).toBeUndefined()
})

test('a store write keeps an entry another session wrote while the reconcile ran', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  w.elsewhere.set('acct-other', ['board-other'])
  w.meanwhile = () => {
    w.store.mirrored = { ...mirrored(w), 'board-other': own('other', 'h', 'bbbbbbbbbbbbbbbb') }
  }
  await start($)
  await clock.advance(0)
  const token = tokenOf(w, 'board-fresh')
  expect(mirrored(w)).toEqual({
    'board-other': own('other', 'h', 'bbbbbbbbbbbbbbbb'),
    'board-fresh': own('fresh', hash('fresh', 'Go.', '0 9 * * *', token), token),
  })
})

test('a lock folder that cannot be made at all does not stop the reconcile', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on, { TMPDIR: '/nowhere' })
  w.rows = [row('fresh', 'due')]
  w.records = { '/schedules/fresh': daily('Go.') }
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks', 'create_scheduled_task board-fresh'])
})

test('a held id with no digest whose listed task carries no run line of the mod is named taken and not rewritten', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = world(on)
  w.rows = [row('sweep', 'due')]
  w.records = { '/schedules/sweep': daily('Go.') }
  // Another session stored this token for a create that a hand-made task with the same id got to first.
  w.store.mirrored = { 'board-sweep': own('sweep') }
  w.tasks.set('board-sweep', { taskId: 'board-sweep', cronExpression: '0 6 * * 1', prompt: 'Sweep by hand.', enabled: true })
  await start($)
  await clock.advance(0)
  expect(w.tools()).toEqual(['list_scheduled_tasks'])
  expect(w.tasks.get('board-sweep')?.prompt).toBe('Sweep by hand.')
  expect(w.status()).toBe('board schedules: 0 mirrored, 0 due, 0 missed; taken: board-sweep')
})
