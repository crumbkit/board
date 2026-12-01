import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'

import { NOW, row, world } from './world'
import type { World } from './world'

// These prove that a turn a scheduled task started is recorded as a run of the
// schedule its prompt names, for the slot that was latest when the turn
// started, when the main loop's turn ends, with nothing asked of the agent;
// and that no other turn is recorded. A run is recognised as the live check of
// 1 Dec 2026 saw one arrive: a prompt of origin scheduled-trigger, wrapped in
// the app's `<scheduled-task name="<id>">` tag, holding the run line with the
// token the mod wrote into that task's prompt and kept in its store.

const TOKEN = '0123456789abcdef'
const LINE = `Board schedule: /schedules/sweep run ${TOKEN}`
/** A prompt as the app sends a fired task's: its tag, a preamble, then the stored prompt. */
const wrapped = (id: string, body: string) =>
  `<scheduled-task name="${id}" file="/home/me/.claude/scheduled-tasks/${id}/SKILL.md">\n` +
  'This is an automated run of a scheduled task. The user is not present to answer questions.\n\n' +
  `${body}\n</scheduled-task>`
const FIRED = wrapped('board-sweep', `${LINE}\n\nRun the weekly sweep.`)

type Kind = 'scheduled-trigger' | 'composer' | 'sdk' | 'unclassified' | 'peer'

async function fire($: Engine, text: string, kind: Kind = 'scheduled-trigger') {
  await $.prompt.submit({ text, wait: false, origin: { kind } } as never)
  await $.turn.start({ text, turnId: 't1' })
}

const runs = (w: World) => w.board.filter(b => b.argv.includes('schedules.ran'))
const dues = (w: World) => w.board.filter(b => b.argv.includes('schedules.due'))

/** A world whose store holds the task board-sweep with TOKEN, as a reconcile that created it leaves it. */
function armed(on: Parameters<typeof world>[0], env: Record<string, string> = {}) {
  const w = world(on, env)
  w.server = false
  w.store.mirrored = { 'board-sweep': { schedule: 'sweep', token: TOKEN, hash: 'h' } }
  return w
}

test('a turn a scheduled task started records an ok run of its schedule when it ends', async ($, on) => {
  const clock = mock.clock(on, { now: NOW })
  const w = armed(on)
  w.rows = [{ ...row('other', 'ok'), slot: '2026-12-01T07:00:00Z' }, { ...row('sweep', 'due'), slot: '2026-12-01T07:45:00Z' }]
  await fire($, FIRED)
  await clock.advance(90_000)
  await $.turn.complete({ answer: 'Swept.', durationMs: 90_000, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(dues(w).map(d => d.input)).toEqual([{ at: '2026-12-01T08:00:00Z', all: true }])
  expect(runs(w).map(r => r.argv)).toEqual([['board', '--personal', '--json', 'call', 'schedules.ran']])
  expect(runs(w)[0]?.input).toEqual({
    schedule: '/schedules/sweep',
    outcome: 'ok',
    due: '2026-12-01T07:45:00Z',
    harness: 'claude-code',
    started: '2026-12-01T08:00:00Z',
    finished: '2026-12-01T08:01:30Z',
    session: 'local_ab12',
    program: 'claude-code',
  })
  expect(w.logs).toContainEqual({ text: 'board schedules: recorded the run of /schedules/sweep as /schedules/sweep/runs/20261201T080000Z', to: 'transcript' })

  await fire($, 'And another thing.')
  await $.turn.complete({ answer: 'Done.', durationMs: 1, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w)).toHaveLength(1)
})

test('a scheduled turn that ends on an error records a failed run with the error as its note', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  await fire($, FIRED)
  await $.turn.complete({ answer: '', durationMs: 5, isAborted: false, turnId: 't1', reason: 'error' })
  expect(runs(w)[0]?.input).toMatchObject({ schedule: '/schedules/sweep', outcome: 'failed', note: 'The turn ended on an API error.' })
})

test('a scheduled turn that is refused or interrupted records a failed run that says so', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  await fire($, FIRED)
  await $.turn.complete({ answer: '', durationMs: 5, isAborted: false, turnId: 't1', reason: 'refusal', refusal: { category: 'cyber', explanation: 'Declined.' } })
  await fire($, FIRED)
  await $.turn.complete({ answer: '', durationMs: 5, isAborted: true, turnId: 't1', reason: 'aborted' })
  expect(runs(w).map(r => r.input)).toMatchObject([
    { outcome: 'failed', note: 'The model refused the turn: Declined.' },
    { outcome: 'failed', note: 'The turn was interrupted.' },
  ])
})

test('a run in a session with no local_ host id names the session as its agent', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on, { CLAUDE_CODE_HOST_SESSION_ID: '' })
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w)[0]?.input).toMatchObject({ schedule: '/schedules/sweep', outcome: 'ok', program: 'claude-code', agent: 'session-1' })
})

test('a run whose slot cannot be read leaves the slot to schedules.ran', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  w.dueFails = { schema: 'board/failure/v1', code: 'board::plugin::not_installed', message: 'plugin schedules is not installed' }
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  w.dueFails = undefined
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w).map(r => 'due' in (r.input as object))).toEqual([false, false])
  expect(runs(w)).toHaveLength(2)
})

test('a scheduled-trigger prompt records nothing without the tag, the run line, the stored token, or a tag naming the task the store holds', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  for (const text of [
    wrapped('board-sweep', 'Board schedule: /schedules/sweep\n\nRun the weekly sweep.'),
    wrapped('board-sweep', 'Board schedule: /schedules/sweep run ffffffffffffffff\n\nRun the weekly sweep.'),
    wrapped('board-sweep', `Board schedule: /schedules/other run ${TOKEN}\n\nRun it.`),
    wrapped('board-sweep', 'Run the skill.'),
    wrapped('board-other', `${LINE}\n\nRun the weekly sweep.`),
    `${LINE}\n\nRun the weekly sweep.`,
  ]) {
    await fire($, text)
    await $.turn.complete({ answer: 'Done.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  }
  expect(runs(w)).toEqual([])
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w).map(r => (r.input as { schedule: string }).schedule)).toEqual(['/schedules/sweep'])
})

for (const kind of ['sdk', 'unclassified', 'composer', 'peer'] as const) {
  test(`a prompt of origin ${kind} records nothing, even as the whole fired prompt with its token`, async ($, on) => {
    mock.clock(on, { now: NOW })
    const w = armed(on)
    await fire($, FIRED, kind as never)
    await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
    expect(runs(w)).toEqual([])
  })
}

test('a run of a task the mod gave a fresh id records a run of the schedule its entry names', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  w.store.mirrored = { 'board-sweep-2': { schedule: 'sweep', token: TOKEN, hash: 'h' } }
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w)).toEqual([])
  await fire($, wrapped('board-sweep-2', `${LINE}\n\nRun the weekly sweep.`))
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w).map(r => (r.input as { schedule: string }).schedule)).toEqual(['/schedules/sweep'])
})

test('a prompt that holds the token after the store dropped the task records nothing', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  w.store.mirrored = {}
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w)).toEqual([])
})

test('a subagent turn that ends does not record the run; the main turn does', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Found it.', durationMs: 5, isAborted: false, turnId: 't2', reason: 'answer', agentId: 'a1' })
  expect(runs(w)).toEqual([])
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w)).toHaveLength(1)
})

test('a refused run is logged where the person sees it', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  w.ranFails = { schema: 'board/failure/v1', code: 'schedules::schedule::not_found', message: 'nothing is at /schedules/sweep' }
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(w.logs).toContainEqual({
    text: 'board schedules: no run of /schedules/sweep: schedules::schedule::not_found nothing is at /schedules/sweep',
    to: 'transcript',
  })
})
