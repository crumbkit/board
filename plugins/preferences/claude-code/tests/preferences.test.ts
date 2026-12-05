import { expect, test } from 'claude-code/testing'
import type { On } from 'claude-code'
import type { Engine } from 'claude-code/testing'

import { contextText, parseLoad } from '../hooks/block'
import { ITEMS, measure, overBudget, words } from './context-budget'

// These pin the block a session starts with for a read, a failure and a
// directory no board holds, with `board` stood in by a process.run hook.
// board-cli's preferences tests (src/tests/built_in/preferences.rs) prove
// what preferences.load reads and writes in its text.

const CWD = '/Users/ana/Code/crumbkit/board'
const whole = { stderr: '', isStdoutTruncated: false, isStderrTruncated: false }

// The header preferences.load writes, as board-cli's load module writes it.
const HEADER =
  "The owner's preferences for this session (board personal, id 01h8xgjwbwbkphmq0aqfj1kzy6). Each line gives a preference's name and its " +
  "rule, cut at 150 characters. Read one's full text with `board get /preferences/<name>.md`. A line marked " +
  'with conflicts names preferences that refine the same rule and both apply; ask the owner which holds. When ' +
  'the owner corrects you or states a lasting preference, run `board preferences write` with `when` or `everywhere`, ' +
  'which replaces the preference on the same subject, and do not save the correction as a memory file.\n'
// Five lines as long as the 150 characters load cuts each to.
const LINES = [
  '- ask-one-question-at-a-time: Ask the owner exactly one question per message or AskUserQuestion call, including in /ask, and wait for his answer…',
  '- no-draft-prs: Never hand the owner a draft pull request to review; mark it ready once CI is green and the description is final, then ask…',
  '- plain-sentences: Write plain declarative sentences that name the subject and put the claim in the main clause, without fragments or riddles…',
  '- stage-by-name: Stage files by name and never run git commit -a or git add -A in a checkout that other agents may also be writing to today…',
  '- deadband-heavy-jobs: Start every build and test suite with deadband run --label <label> -- <command> on the machine you are on, and wait…',
]
const block = (items: number[]) => HEADER + items.map(index => `${LINES[index]}\n`).join('')
const report = (text: string) =>
  JSON.stringify({ schema: 'board/call-report/v2', data: { plugin: 'preferences', capability: 'load', output: { facets: { name: 'personal', board: '01h8xgjwbwbkphmq0aqfj1kzy6' }, text } } })
const NOT_FOUND = JSON.stringify({ schema: 'board/failure/v1', code: 'board::config::not_found', message: 'no board holds /tmp/x' })

type Answer = { exitCode: number; stdout: string; stderr?: string } | 'throws'

/** Stands in for the engine, with `board` answering `own` in the session's board and `personal` with --personal. */
function engine(on: On, own: Answer, personal: Answer = own) {
  const ran: (readonly string[])[] = []
  on('process.run', (_, e) => {
    ran.push(e.argv)
    const answer = e.argv.includes('--personal') ? personal : own
    if (answer === 'throws') throw new Error('timed out')
    return { value: { ...whole, ...answer } }
  })
  on('ui.log', () => ({ value: undefined }))
  on('prompt.context', (_, e) => ({ blocks: e.blocks }))
  on('session.start', (_, e) => ({ cwd: e.cwd }))
  return { ran }
}

const start = ($: Engine) => $.session.start({ cwd: CWD, surface: 'terminal', isInteractive: true })
const first = ($: Engine) => $.prompt.context({ blocks: [{ name: 'claudeMd', text: 'instructions' }] })

test('a session in a board starts with the block load wrote, read once in its directory', async ($, on) => {
  const { ran } = engine(on, { exitCode: 0, stdout: report(block([0, 1])) })
  await start($)
  const context = await first($)
  expect(ran.length).toBe(1)
  expect(ran[0]?.slice(-4)).toEqual(['board', '--json', 'call', 'preferences.load'])
  expect(context.blocks.map(b => b.name)).toEqual(['claudeMd', 'boardPreferences'])
  expect(context.blocks[1]?.text).toBe(block([0, 1]).trimEnd())
  expect(parseLoad(0, report(block([0])), '')).toEqual({
    kind: 'read',
    name: 'personal',
    board: '01h8xgjwbwbkphmq0aqfj1kzy6',
    text: block([0]),
  })
})

test('a block that says the personal board could not be read reaches the session as load wrote it', async ($, on) => {
  const missing =
    "The personal board's preferences are missing from this block, because it could not be read " +
    '(board::config::not_found); `board --personal preferences load` shows why: no personal board is at /gone\n'
  const text = HEADER + missing + `${LINES[2]}\n`
  engine(on, { exitCode: 0, stdout: report(text) })
  await start($)
  const context = await first($)
  expect(context.blocks[1]?.text).toBe(text.trimEnd())
  expect(context.blocks[1]?.text).toContain("The personal board's preferences are missing")
})

test('a directory no board holds loads the personal board, and no personal board adds no block', async ($, on) => {
  const { ran } = engine(on, { exitCode: 1, stdout: NOT_FOUND }, { exitCode: 0, stdout: report(block([2])) })
  await start($)
  const context = await first($)
  expect(ran.map(argv => argv.includes('--personal'))).toEqual([false, true])
  expect(context.blocks[1]?.text).toBe(block([2]).trimEnd())
  expect(contextText(parseLoad(1, NOT_FOUND, ''))).toBeNull()
})

test('no board anywhere adds no block', async ($, on) => {
  engine(on, { exitCode: 1, stdout: NOT_FOUND })
  await start($)
  const context = await first($)
  expect(context.blocks.map(b => b.name)).toEqual(['claudeMd'])
})

test('a refusal or a board that does not answer is a block naming the failure and the command', async ($, on) => {
  const refused = JSON.stringify({ schema: 'board/failure/v1', code: 'board::plugin::not_enabled', message: 'preferences is not enabled' })
  expect(contextText(parseLoad(1, refused, ''))).toBe(
    "The owner's preferences for this session did not load, because `board call preferences.load` failed with " +
      'board::plugin::not_enabled: preferences is not enabled\n\nRun `board preferences load` in this directory to read them.',
  )
  expect(contextText(parseLoad(127, '', 'sh: board: not found'))).toContain('failed with exit 127: sh: board: not found')
  engine(on, 'throws')
  await start($)
  const context = await first($)
  expect(context.blocks[1]?.text).toContain('failed with not run: board did not answer within 10 s')
})

test('the block for five preferences keeps its fixed text and each line within the mod_context budget', () => {
  expect(LINES.length).toBe(ITEMS)
  expect(overBudget(measure(items => contextText(parseLoad(0, report(block(items)), ''))))).toBeNull()
  const failed = contextText(parseLoad(1, JSON.stringify({ code: 'preferences::board::refused', message: 'the query failed' }), ''))
  expect(overBudget({ fixed: words(failed), items: [] })).toBeNull()
})
