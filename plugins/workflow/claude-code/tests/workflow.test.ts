import { expect, mock, test } from 'claude-code/testing'
import type { On } from 'claude-code'
import type { Engine } from 'claude-code/testing'

import { MAX_WORDS, capped, parseAnswer } from '../hooks/block'
import { SLOW_MS, TIMEOUT_MS } from '../hooks/register'

// These pin what the mod adds to a Skill call's result, with `board`
// stood in by a process.run hook. board-cli's workflow tests
// (src/tests/built_in/workflow.rs) prove what workflow.for-skill prints.

const whole = { stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
const BLOCK =
  "The handoff skill's workflow, shipped with Board. Do the phase whose agent is your role.\n" +
  'Hand work off.\n\n1. worker-hands-off (builder): Push and record state.\n2. lead-collects (lead): Keep one record.'
const report = (text: string | null, source = 'shipped') =>
  JSON.stringify({
    schema: 'board/call-report/v2',
    data: { plugin: 'workflow', capability: 'for-skill', output: { skill: 'handoff', source, workflow: null, text } },
  })
const NOT_ENABLED = JSON.stringify({
  schema: 'board/failure/v1',
  code: 'board::plugin::not_enabled',
  message: 'the board does not enable workflow',
})

const NOW = Date.UTC(2026, 11, 4, 12, 0, 0)

type Answer = { exitCode: number; stdout: string } | 'throws'

/** Stands in for `board`, which gives `answer`, and the Skill tool; `ran` lists each board argv, `logs` each debug line. */
function engine(on: On, answer: Answer) {
  const ran: (readonly string[])[] = []
  const logs: string[] = []
  const timeouts: (number | undefined)[] = []
  mock.clock(on, { now: NOW })
  on('process.run', (_, e) => {
    ran.push(e.argv)
    timeouts.push(e.init?.timeoutMs)
    if (answer === 'throws') throw new Error('timed out')
    return { value: { ...whole, ...answer } }
  })
  on('ui.log', (_, e) => {
    logs.push(e.text)
    return { value: undefined }
  })
  on('tool.call', () => ({ result: { success: true, commandName: 'handoff' } }) as never)
  return { ran, logs, timeouts }
}

const skill = ($: Engine, name: string) => $.tool.call({ tool: 'Skill', skill: name })

test('a skill with a workflow loads with the block for-skill printed, asked of the personal board', async ($, on) => {
  const { ran, timeouts } = engine(on, { exitCode: 0, stdout: report(BLOCK) })
  const loaded = await skill($, 'handoff')
  expect(loaded.context).toEqual([BLOCK])
  expect(ran.length).toBe(1)
  expect(ran[0]?.slice(3)).toEqual(['board', '--personal', '--json', 'call', 'workflow.for-skill', '--skill', 'handoff'])
  expect(timeouts).toEqual([TIMEOUT_MS])
  expect(TIMEOUT_MS).toBe(2000)
})

test('a board copy for a skill Board does not ship reaches the session, naming its path', async ($, on) => {
  const text = "The grilling skill's workflow, from /flows/skills/grilling.\n\n1. only (lead): Ask one question."
  engine(on, { exitCode: 0, stdout: report(text, '/flows/skills/grilling') })
  expect((await skill($, 'grilling')).context).toEqual([text])
})

test('a skill with no workflow gets nothing added, and one with a workflow does', async ($, on) => {
  let answer: Answer = { exitCode: 0, stdout: report(null, 'none') }
  mock.clock(on, { now: NOW })
  on('process.run', () => {
    if (answer === 'throws') throw new Error('timed out')
    return { value: { ...whole, ...answer } }
  })
  on('ui.log', () => ({ value: undefined }))
  on('tool.call', () => ({ result: { success: true, commandName: 'grilling' } }) as never)
  expect((await skill($, 'grilling')).context).toBeUndefined()
  answer = { exitCode: 0, stdout: report(BLOCK) }
  expect((await skill($, 'grilling')).context).toEqual([BLOCK])
})

test('a refused or failed call adds nothing and logs one debug line, and the skill still loads', async ($, on) => {
  const { logs } = engine(on, { exitCode: 1, stdout: NOT_ENABLED })
  const loaded = await skill($, 'handoff')
  expect(loaded.context).toBeUndefined()
  expect(loaded.result).toEqual({ success: true, commandName: 'handoff' })
  expect(logs).toEqual(['board: no workflow for the handoff skill: board::plugin::not_enabled: the board does not enable workflow'])
})

test('a call that does not answer in time adds nothing, shows a line naming the next step, and the skill still loads', async ($, on) => {
  const { logs } = engine(on, 'throws')
  const loaded = await skill($, 'handoff')
  expect(loaded.context).toBeUndefined()
  expect(loaded.result).toEqual({ success: true, commandName: 'handoff' })
  expect(logs.length).toBe(1)
  expect(logs[0]).toMatch(/^board: no workflow for the handoff skill: board did not answer within 2 s/)
  expect(logs[0]).toContain('run `board timing check` and follow its report')
  expect(logs[0]).toContain('raise TIMEOUT_MS and SLOW_MS in plugins/workflow/claude-code/hooks/register.ts in crumbkit/board')
})

test('a plugin-namespaced skill runs no board command, and a plain name does', async ($, on) => {
  const { ran } = engine(on, { exitCode: 0, stdout: report(BLOCK) })
  expect((await skill($, 'codex:rescue')).context).toBeUndefined()
  expect(ran).toEqual([])
  await skill($, 'rescue')
  expect(ran.length).toBe(1)
})

test('the block is capped at 800 words with a line naming the command, and one within the cap is kept whole', () => {
  expect(MAX_WORDS).toBe(800)
  const within = Array.from({ length: MAX_WORDS }, (_, at) => `w${at}`).join(' ')
  expect(capped('handoff', within)).toBe(within)
  const over = `${within} past`
  const cut = capped('handoff', over)
  expect(cut).not.toContain('past')
  expect(cut.endsWith('`board workflow for-skill --skill handoff` prints all of it.')).toBe(true)
  expect(cut).toContain('The workflow was cut to fit 800 words;')
  expect(cut.split(/\s+/).filter(word => word !== '').length).toBeLessThanOrEqual(MAX_WORDS)
  expect(cut).toContain(`w${MAX_WORDS - 30}`)
})

/** Stands in for a `board` that answers with BLOCK after `took` milliseconds; `logs` lists each log line and where it went. */
function slowEngine(on: On, took: number) {
  const clock = mock.clock(on, { now: NOW })
  const logs: { text: string; to: unknown }[] = []
  on('process.run', async () => {
    await clock.advance(took)
    return { value: { ...whole, exitCode: 0, stdout: report(BLOCK) } }
  })
  on('ui.log', (_, e) => {
    logs.push({ text: e.text, to: e.to })
    return { value: undefined }
  })
  on('tool.call', () => ({ result: { success: true, commandName: 'handoff' } }) as never)
  return logs
}

test('a call that takes over 1.5 s shows a line naming the 2 s limit and the next step, and a quicker one shows none', async ($, on) => {
  expect(SLOW_MS).toBe(1500)
  const logs = slowEngine(on, 1600)
  expect((await skill($, 'handoff')).context).toEqual([BLOCK])
  expect(logs.length).toBe(1)
  expect(logs[0]?.to).not.toBe('debug')
  expect(logs[0]?.text).toBe(
    'board: workflow.for-skill took 1.6 s for the handoff skill; past 2 s the skill loads without its workflow. ' +
      'Run `board workflow for-skill --skill handoff` to time it, then run `board timing check` and follow its report; ' +
      'if only this call is slow, raise TIMEOUT_MS and SLOW_MS in plugins/workflow/claude-code/hooks/register.ts ' +
      'in crumbkit/board and reinstall the mod.',
  )
})

test('a call that answers within 1.5 s shows no line', async ($, on) => {
  const logs = slowEngine(on, 1000)
  expect((await skill($, 'handoff')).context).toEqual([BLOCK])
  expect(logs).toEqual([])
})

test('the answer reads a block, no workflow, and a failure', () => {
  expect(parseAnswer(0, report(BLOCK), '')).toEqual({ kind: 'block', text: BLOCK })
  expect(parseAnswer(0, report(null, 'none'), '')).toEqual({ kind: 'none' })
  expect(parseAnswer(0, 'not json', '')).toEqual({ kind: 'failed', why: 'board printed no workflow.for-skill output' })
  expect(parseAnswer(127, '', 'board: not found')).toEqual({ kind: 'failed', why: 'board: not found' })
})
