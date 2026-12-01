import { expect, mock, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'

import { NOW, row, world } from './world'
import type { World } from './world'

// These prove that a turn a scheduled task started is recorded as a run of the
// schedule its prompt names, for the slot that was latest when the turn
// started, when the main loop's turn ends, with nothing asked of the agent;
// and that no other turn is recorded. A run is recognised only by the token
// the mod wrote into the task's prompt and kept in its store, so a typed or
// pasted schedule line records nothing.

const TOKEN = '0123456789abcdef'
const FIRED = `Board schedule: /schedules/sweep run ${TOKEN}\n\nRun the weekly sweep.`

type Kind = 'scheduled-trigger' | 'composer' | 'sdk' | 'unclassified'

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
  w.store.mirrored = { 'board-sweep': { token: TOKEN, hash: 'h' } }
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

test('a desktop session started by the app with the schedule line records its run too', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on, { CLAUDE_CODE_HOST_SESSION_ID: '' })
  await fire($, FIRED, 'sdk')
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

for (const kind of ['sdk', 'unclassified', 'scheduled-trigger'] as const) {
  test(`a prompt of origin ${kind} with the schedule line but no token, a wrong token or only the task tag records nothing`, async ($, on) => {
    mock.clock(on, { now: NOW })
    const w = armed(on)
    for (const text of [
      'Board schedule: /schedules/sweep\n\nRun the weekly sweep.',
      'Board schedule: /schedules/sweep run ffffffffffffffff\n\nRun the weekly sweep.',
      'Board schedule: /schedules/other run 0123456789abcdef\n\nRun it.',
      '<scheduled-task name="board-sweep" file="/x/SKILL.md">\nRun the skill.\n</scheduled-task>',
    ]) {
      await fire($, text, kind)
      await $.turn.complete({ answer: 'Done.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
    }
    expect(runs(w)).toEqual([])
    await fire($, FIRED, kind)
    await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
    expect(runs(w).map(r => (r.input as { schedule: string }).schedule)).toEqual(['/schedules/sweep'])
  })
}

test('a prompt that holds the token after the store dropped the task records nothing', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  w.store.mirrored = {}
  await fire($, FIRED)
  await $.turn.complete({ answer: 'Swept.', durationMs: 5, isAborted: false, turnId: 't1', reason: 'answer' })
  expect(runs(w)).toEqual([])
})

test('a prompt the person typed records nothing, even when it carries the schedule line and its token', async ($, on) => {
  mock.clock(on, { now: NOW })
  const w = armed(on)
  await fire($, FIRED, 'composer')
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
